//! What the use of an API has cost, from the cost report of Anthropic. Its days are those of UTC.
use crate::date::Date;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub day: Date,
    /// Empty for what is not a model, such as searching the web.
    pub model: String,
    pub usd: f64,
}

/// How the last question went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    Waiting,
    NoKey,
    Refused,
    Silent,
    Fine,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spend {
    /// Of this month.
    pub costs: Vec<Cost>,
    pub reach: Reach,
}

/// Where the costs since that day are, or their next page.
pub fn address(from: Date, page: Option<&str>) -> String {
    let mut url = format!("https://api.anthropic.com/v1/organizations/cost_report?starting_at={:04}-{:02}-{:02}T00:00:00Z&bucket_width=1d&limit=31&group_by%5B%5D=description", from.y, from.m, from.d);
    if let Some(p) = page {
        url.push_str("&page=");
        for b in p.bytes() {
            match b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                true => url.push(b as char),
                false => url.push_str(&format!("%{b:02X}")),
            }
        }
    }
    url
}

/// One page of the report, and the mark of the next one. `None` when it looks different than expected.
pub fn page(json: &str) -> Option<(Vec<Cost>, Option<String>)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut out = vec![];
    for bucket in v["data"].as_array()? {
        let Some(day) = bucket["starting_at"].as_str().and_then(|s| Date::parse(s.get(..10)?)) else { continue };
        for r in bucket["results"].as_array().into_iter().flatten() {
            // In cents, as text.
            let Some(cents) = r["amount"].as_str().and_then(|s| s.parse::<f64>().ok()).or(r["amount"].as_f64()) else { continue };
            out.push(Cost { day, model: r["model"].as_str().unwrap_or("").into(), usd: cents / 100.0 });
        }
    }
    let more = v["has_more"].as_bool() == Some(true);
    Some((out, v["next_page"].as_str().filter(|_| more).map(String::from)))
}

/// The sum of nothing is -0.0, which would be written with its sign.
fn total<'a>(costs: impl Iterator<Item = &'a Cost>) -> f64 {
    costs.fold(0.0, |sum, c| sum + c.usd)
}

impl Spend {
    pub fn day(&self, day: Date) -> f64 {
        total(self.costs.iter().filter(|c| c.day == day))
    }
    pub fn month(&self, day: Date) -> f64 {
        total(self.costs.iter().filter(|c| (c.day.y, c.day.m) == (day.y, day.m)))
    }
    /// What the whole month will cost, if it goes on like this.
    pub fn ahead(&self, day: Date) -> f64 {
        self.month(day) / day.d.max(1) as f64 * day.month_len() as f64
    }
    /// The models of that month, the dearest first.
    pub fn models(&self, day: Date) -> Vec<(String, f64)> {
        let mut by: BTreeMap<String, f64> = BTreeMap::new();
        for c in self.costs.iter().filter(|c| (c.day.y, c.day.m) == (day.y, day.m)) {
            *by.entry(model_name(&c.model)).or_default() += c.usd;
        }
        let mut all: Vec<_> = by.into_iter().filter(|m| m.1 > 0.0).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all
    }
}

/// `claude-opus-4-1-20250805` is called Opus 4.1.
pub fn model_name(id: &str) -> String {
    let mut out = String::new();
    let mut digits = false;
    for part in id.split('-').filter(|p| !p.is_empty() && *p != "claude") {
        let number = part.bytes().all(|b| b.is_ascii_digit());
        // The day it came out.
        if number && part.len() >= 6 {
            continue;
        }
        if !out.is_empty() {
            out.push(if digits && number { '.' } else { ' ' });
        }
        out.push_str(&crate::i18n::capital(part));
        digits = number;
    }
    out
}

fn dollars(s: String) -> String {
    if crate::i18n::decimal_comma() {
        format!("{} $", s.replace('.', ","))
    } else {
        format!("${s}")
    }
}
pub fn money(v: f64) -> String {
    dollars(if v >= 1000.0 { format!("{v:.0}") } else { format!("{v:.2}") })
}
/// For the bar, where there is little room.
pub fn short(v: f64) -> String {
    dollars(match v {
        _ if v >= 99.95 => format!("{v:.0}"),
        _ if v >= 9.995 => format!("{v:.1}"),
        _ => format!("{v:.2}"),
    })
}
pub fn whole(v: u32) -> String {
    dollars(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAGE: &str = r#"{"data":[
        {"starting_at":"2026-03-09T00:00:00Z","results":[{"amount":"123.45","model":"claude-opus-4-1-20250805"},{"amount":"76.55","model":null}]},
        {"starting_at":"2026-03-10T00:00:00Z","results":[{"amount":"300","model":"claude-opus-4-1-20250805"},{"amount":"what"},{}]},
        {"starting_at":"nonsense","results":[{"amount":"1"}]},
        {"starting_at":"2026-02-28T00:00:00Z","results":[{"amount":"5000","model":"claude-haiku-4-5"}]}
    ],"has_more":true,"next_page":"page/2="}"#;

    fn example() -> Spend {
        Spend { costs: page(PAGE).unwrap().0, reach: Reach::Fine }
    }
    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.0001
    }

    #[test]
    fn cents_become_dollars_of_a_day_and_a_month() {
        let (s, day) = (example(), Date::new(2026, 3, 10));
        assert_eq!(s.costs.len(), 4);
        assert!(near(s.day(day), 3.0));
        assert!(near(s.day(Date::new(2026, 3, 11)), 0.0));
        assert!(near(s.month(day), 5.0), "February is not counted");
        assert!(near(s.ahead(day), 15.5));
        let m = s.models(day);
        assert_eq!(m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["Opus 4.1", ""]);
        assert!(near(m[0].1, 4.2345));
    }
    #[test]
    fn nothing_spent_has_no_sign() {
        let (s, day) = (Spend::default(), Date::new(2026, 3, 10));
        for v in [s.day(day), s.month(day), s.ahead(day), example().day(Date::new(2026, 3, 11))] {
            assert!(!money(v).contains('-') && !short(v).contains('-'));
        }
    }
    #[test]
    fn the_next_page_is_asked_for() {
        let next = page(PAGE).unwrap().1.unwrap();
        assert!(address(Date::new(2026, 3, 1), Some(&next)).ends_with("starting_at=2026-03-01T00:00:00Z&bucket_width=1d&limit=31&group_by%5B%5D=description&page=page%2F2%3D"));
        assert_eq!(page(r#"{"data":[],"has_more":false,"next_page":"x"}"#), Some((vec![], None)));
    }
    #[test]
    fn something_else_is_not_a_report() {
        for s in ["", "[]", r#"{"error":"no"}"#, r#"{"data":3}"#] {
            assert_eq!(page(s), None, "{s}");
        }
    }
    #[test]
    fn models_have_short_names() {
        assert_eq!(model_name("claude-3-5-sonnet-20241022"), "3.5 Sonnet");
        assert_eq!(model_name("claude-sonnet-5"), "Sonnet 5");
        assert_eq!(model_name(""), "");
    }
}
