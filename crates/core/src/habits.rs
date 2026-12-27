//! What Claude Code has used on this PC, at the prices of the API and by project, and at what hours the session limit fills up.
use crate::date::{Date, DAY};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Logs older than this are not read, and what was read is remembered for as long.
const LOGS: i64 = 60;
const KEPT: i64 = 400;

/// Dollars for a million tokens of input, and the share of it that reading from the cache costs. A model that came out later is
/// taken for the newest known one of its family. As of December 2026.
fn price(model: &str) -> Option<(f64, f64)> {
    let family = ["fable", "mythos", "opus", "sonnet", "haiku"].into_iter().find(|f| model.contains(f))?;
    let n: Vec<u32> = model.split('-').filter(|p| p.len() < 6).filter_map(|p| p.parse().ok()).collect();
    let version = (n.first().copied().unwrap_or(u32::MAX), n.get(1).copied().unwrap_or(0));
    Some(match family {
        "opus" if version >= (5, 5) => (4.0, 0.05),
        "opus" if version >= (4, 5) => (5.0, 0.1),
        "opus" => (15.0, 0.1),
        "sonnet" if version >= (5, 5) => (2.0, 0.05),
        "sonnet" if version >= (5, 0) => (2.0, 0.1),
        "sonnet" => (3.0, 0.1),
        "haiku" if version >= (5, 5) => (0.1, 0.1),
        "haiku" => (1.0, 0.1),
        _ if version >= (5, 2) => (8.0, 0.025),
        _ if version >= (5, 1) => (10.0, 0.025),
        _ => (10.0, 0.1),
    })
}

/// What an answer would have cost.
fn cost(model: &str, usage: &Value) -> f64 {
    let Some((input, read_share)) = price(model) else { return 0.0 };
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let (fresh, read, written) = (n(&usage["input_tokens"]), n(&usage["cache_read_input_tokens"]), n(&usage["cache_creation_input_tokens"]));
    let for_an_hour = n(&usage["cache_creation"]["ephemeral_1h_input_tokens"]).min(written);
    // Output costs five times the input with every model.
    let tokens = fresh + read * read_share + (written - for_an_hour) * 1.25 + for_an_hour * 2.0 + n(&usage["output_tokens"]) * 5.0;
    let long = if input < 0.5 && fresh + read + written > 100_000.0 { 5.0 } else { 1.0 };
    let fast = if usage["speed"] == "fast" { 2.0 } else { 1.0 };
    tokens * input * long * fast / 1e6
}

/// The folder a session was started in. A copy of a project that Claude made for itself belongs to that project.
pub fn project(folder: &str) -> String {
    let parts: Vec<&str> = folder.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let copy = parts.windows(2).position(|w| w == [".claude", "worktrees"]).filter(|i| *i > 0);
    copy.map(|i| parts[i - 1]).or(parts.last().copied()).unwrap_or("").to_string()
}

#[derive(Clone, Debug, PartialEq)]
struct Answer {
    key: u64,
    /// UTC.
    at: i64,
    usd: f64,
}

/// `2026-12-27T15:05:34.122Z`.
fn time(s: &str) -> Option<i64> {
    let n = |a: usize| s.get(a..a + 2)?.parse::<i64>().ok();
    Some(Date::parse(s.get(..10)?)?.days() * DAY + n(11)? * 3600 + n(14)? * 60 + n(17)?)
}

fn answer(v: &Value) -> Option<Answer> {
    let (m, usage) = (&v["message"], &v["message"]["usage"]);
    if v["type"] != "assistant" || !usage.is_object() {
        return None;
    }
    let id = m["id"].as_str().or(v["uuid"].as_str())?;
    // FNV-1a: the same after every start of the program.
    let bytes = id.bytes().chain([b':']).chain(v["requestId"].as_str().unwrap_or("").bytes());
    let key = bytes.fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    Some(Answer { key, at: time(v["timestamp"].as_str()?)?, usd: cost(m["model"].as_str().unwrap_or(""), usage) })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    /// Bytes read so far.
    pub read: u64,
    pub project: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Worth {
    /// What the logs say about earlier days is known already.
    pub since: String,
    /// Day → project → dollars.
    pub days: BTreeMap<String, BTreeMap<String, f64>>,
    /// Logs repeat an answer for each of its parts, and a session that goes on elsewhere takes them along.
    pub seen: BTreeMap<String, BTreeSet<u64>>,
    pub logs: BTreeMap<String, Log>,
}

impl Worth {
    /// One line of a log. `offset` is what the clock here is ahead of UTC.
    pub fn line(&mut self, log: &mut Log, line: &str, offset: i64, today: Date) {
        let used = line.contains("\"usage\"");
        if !used && !(log.project.is_empty() && line.contains("\"cwd\"")) {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        if log.project.is_empty() {
            log.project = v["cwd"].as_str().map(project).unwrap_or_default();
        }
        let Some(a) = answer(&v) else { return };
        let day = Date::of(a.at + offset).key();
        if day < self.since || day < today.add(-LOGS).key() || !self.seen.entry(day.clone()).or_default().insert(a.key) || a.usd <= 0.0 {
            return;
        }
        *self.days.entry(day).or_default().entry(log.project.clone()).or_default() += a.usd;
    }
    pub fn tidy(&mut self, today: Date) {
        let (logs, kept) = (today.add(-LOGS).key(), today.add(-KEPT).key());
        self.seen.retain(|d, _| *d >= logs);
        self.days.retain(|d, _| *d >= kept);
    }
    /// The projects of the last days, the dearest first.
    pub fn projects(&self, today: Date, days: i64) -> Vec<(String, f64)> {
        let mut by: BTreeMap<&str, f64> = BTreeMap::new();
        for (name, usd) in self.days.range(today.add(1 - days).key()..=today.key()).flat_map(|d| d.1) {
            *by.entry(name.as_str()).or_default() += usd;
        }
        let mut all: Vec<_> = by.into_iter().map(|(n, v)| (n.to_string(), v)).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all
    }
    /// How many of the last days are known about.
    pub fn known(&self, today: Date, days: i64) -> i64 {
        let first = self.days.keys().next().and_then(|d| Date::parse(d));
        first.map_or(0, |f| (today.days() - f.days() + 1).clamp(0, days))
    }
}

/// How full the session limit was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub at: i64,
    pub used: f32,
    pub resets_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heat {
    /// Day → percent of the session limit used up in each hour.
    pub days: BTreeMap<String, [f32; 24]>,
}

impl Heat {
    /// `false` if that tells nothing new. After a long silence nobody knows when it was used.
    pub fn add(&mut self, was: Level, is: Level, offset: i64) -> bool {
        // Resets are not known to the second.
        let same = (was.resets_at - is.resets_at).abs() < 3600;
        let more = if same { is.used - was.used } else { is.used };
        if more <= 0.0 || !(1..=3600).contains(&(is.at - was.at)) {
            return false;
        }
        let local = is.at + offset;
        let day = Date::of(local);
        self.days.entry(day.key()).or_default()[(local.rem_euclid(DAY) / 3600) as usize] += more;
        self.days.retain(|d, _| *d >= day.add(-KEPT).key());
        true
    }
    /// The hours of a week, from Monday.
    pub fn week(&self, today: Date, days: i64) -> [[f32; 24]; 7] {
        let mut out = [[0.0; 24]; 7];
        for (d, hours) in self.days.range(today.add(1 - days).key()..=today.key()) {
            let Some(d) = Date::parse(d) else { continue };
            out[d.weekday()].iter_mut().zip(hours).for_each(|(sum, v)| *sum += v);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TODAY: Date = Date { y: 2026, m: 12, d: 20 };

    fn line(id: &str, time: &str, model: &str, usage: &str) -> String {
        format!(r#"{{"type":"assistant","cwd":"C:\\work\\shop","requestId":"r","timestamp":"{time}","message":{{"id":"{id}","model":"{model}","usage":{usage}}}}}"#)
    }
    fn usd(model: &str, usage: &str) -> f64 {
        cost(model, &serde_json::from_str(usage).unwrap())
    }
    #[test]
    fn prices_by_version() {
        let million = r#"{"input_tokens":1000000}"#;
        let known = [
            ("claude-opus-5-6", 4.0),
            ("claude-opus-5", 5.0),
            ("claude-opus-4-1-20250805", 15.0),
            ("claude-3-5-sonnet-20241022", 3.0),
            ("claude-sonnet-7", 2.0),
            ("claude-fable-5-2", 8.0),
            ("claude-haiku-4-5-20251001", 1.0),
            ("<synthetic>", 0.0),
        ];
        for (m, v) in known {
            assert_eq!(usd(m, million), v, "{m}");
        }
        assert!((usd("claude-opus-5-6", r#"{"cache_read_input_tokens":1000000}"#) - 0.2).abs() < 1e-9);
        assert!((usd("claude-opus-5", r#"{"cache_read_input_tokens":1000000}"#) - 0.5).abs() < 1e-9);
        assert_eq!(usd("claude-opus-5-6", r#"{"output_tokens":1000000,"speed":"fast"}"#), 40.0);
        let cache = r#"{"cache_creation_input_tokens":2000000,"cache_creation":{"ephemeral_1h_input_tokens":1000000}}"#;
        assert_eq!(usd("claude-opus-5-6", cache), 13.0);
        assert!((usd("claude-haiku-5-5", r#"{"input_tokens":100000}"#) - 0.01).abs() < 1e-9);
        assert!((usd("claude-haiku-5-5", r#"{"input_tokens":200000}"#) - 0.1).abs() < 1e-9);
    }
    #[test]
    fn names_projects() {
        assert_eq!(project(r"C:\work\shop\"), "shop");
        assert_eq!(project("/home/a/shop/.claude/worktrees/brave-fox"), "shop");
        assert_eq!(project(""), "");
    }
    #[test]
    fn counts_an_answer_once() {
        let (mut w, mut log) = (Worth { since: "2026-12-10".into(), ..Default::default() }, Log::default());
        let million = r#"{"input_tokens":1000000}"#;
        for (id, time) in [("a", "2026-12-19T23:30:00.1Z"), ("a", "2026-12-19T23:30:00.1Z"), ("b", "2026-12-12T10:00:00Z"), ("c", "2026-12-09T10:00:00Z")] {
            w.line(&mut log, &line(id, time, "claude-opus-5-6", million), 3600, TODAY);
        }
        w.line(&mut log, r#"{"type":"user","text":"\"usage\""}"#, 3600, TODAY);
        w.line(&mut log, "{ \"usage\"", 3600, TODAY);
        assert_eq!(log.project, "shop");
        // Half past midnight here.
        assert_eq!(w.days.keys().collect::<Vec<_>>(), ["2026-12-12", "2026-12-20"]);
        assert_eq!(w.projects(TODAY, 30), [("shop".to_string(), 8.0)]);
        assert_eq!(w.projects(TODAY, 1), [("shop".to_string(), 4.0)]);
        assert_eq!((w.known(TODAY, 30), w.known(TODAY, 5), Worth::default().known(TODAY, 30)), (9, 5, 0));
    }
    #[test]
    fn heats_up() {
        let at = TODAY.days() * DAY + 9 * 3600;
        let l = |m: i64, used, resets: i64| Level { at: at + m * 60, used, resets_at: at + resets };
        let mut h = Heat::default();
        assert!(h.add(l(0, 10.0, 9000), l(5, 13.0, 9001), 0));
        assert!(!h.add(l(5, 13.0, 9000), l(6, 13.0, 9000), 0), "nothing used");
        assert!(!h.add(l(0, 13.0, 9000), l(90, 20.0, 9000), 0), "too long ago");
        assert!(!h.add(l(0, 13.0, 9000), l(0, 20.0, 9000), 0), "the same moment");
        assert!(h.add(l(6, 80.0, 9000), l(10, 2.0, 27000), 0), "started over");
        // A Sunday.
        assert_eq!(h.week(TODAY, 30)[6][9], 5.0);
        assert_eq!(h.week(TODAY.add(40), 30), [[0.0; 24]; 7]);
    }
}
