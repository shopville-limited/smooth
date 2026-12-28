//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::looks::Looks;
use smooth_core::toast::{face, lines, link, silent, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

/// Seconds between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01).
const WINDOWS_EPOCH: i64 = 11_644_473_600;
/// Retries on `wpndatabase.db` before falling back to WinRT (covers brief SQLite busy locks).
const DB_RETRIES: u32 = 3;
/// Minimum interval between WinRT fallback queries, since `GetNotificationsAsync` rewrites `wpndatabase.db`.
const FALLBACK_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
    /// Comes without a sound.
    pub silent: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}

/// File holding the Windows Do Not Disturb profile from before Smooth suppressed native banners.
fn banners_note() -> PathBuf {
    crate::util::data_dir().join("banners.txt")
}

/// Windows Shell's internal Quiet Hours / Do Not Disturb COM object.
/// With `PriorityOnly` it shows no banners but those the user lets through, such as calls, while
/// Windows continues writing notifications to `wpndatabase.db` and `UserNotificationListener`.
const CLSID_QUIET_HOURS_SETTINGS: GUID = GUID::from_u128(0xF53321FA_34F8_4B7F_B9A3_361877CB94CF);
const IID_QUIET_HOURS_SETTINGS: GUID = GUID::from_u128(0x6BFF4732_81EC_4FFB_AE67_B6C1BC29631F);
const PROFILE_UNRESTRICTED: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const PROFILE_PRIORITY_ONLY: &str = "Microsoft.QuietHoursProfile.PriorityOnly";

#[repr(C)]
struct QuietHoursVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(this: *mut QuietHoursSettings) -> u32,
    get_user_selected_profile: unsafe extern "system" fn(this: *mut QuietHoursSettings, profile: *mut PWSTR) -> HRESULT,
    put_user_selected_profile: unsafe extern "system" fn(this: *mut QuietHoursSettings, profile: PCWSTR) -> HRESULT,
}

#[repr(C)]
struct QuietHoursSettings {
    vtbl: *const QuietHoursVtbl,
}

struct ComGuard(bool);
impl ComGuard {
    fn enter() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

fn with_quiet_hours<T>(f: impl FnOnce(*mut QuietHoursSettings, &QuietHoursVtbl) -> Option<T>) -> Option<T> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_LOCAL_SERVER};
    let _com = ComGuard::enter();
    unsafe {
        let unk: IUnknown = CoCreateInstance(&CLSID_QUIET_HOURS_SETTINGS, None, CLSCTX_LOCAL_SERVER).ok()?;
        let mut raw: *mut std::ffi::c_void = std::ptr::null_mut();
        unk.query(&IID_QUIET_HOURS_SETTINGS, &mut raw).ok().ok()?;
        let obj = raw.cast::<QuietHoursSettings>();
        if obj.is_null() {
            return None;
        }
        let vtbl = &*(*obj).vtbl;
        let res = f(obj, vtbl);
        (vtbl.release)(obj);
        res
    }
}

fn query_quiet_profile() -> Option<String> {
    with_quiet_hours(|obj, vtbl| unsafe {
        let mut ptr = PWSTR::null();
        (vtbl.get_user_selected_profile)(obj, &mut ptr).ok().ok()?;
        if ptr.is_null() {
            return None;
        }
        let s = ptr.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(ptr.0.cast()));
        s
    })
}

fn set_quiet_profile(profile: &str) -> bool {
    with_quiet_hours(|obj, vtbl| unsafe {
        let wide = HSTRING::from(profile);
        (vtbl.put_user_selected_profile)(obj, PCWSTR(wide.as_ptr())).ok().ok()
    })
    .is_some()
}

/// Only what we switched on is switched off again. Whoever chose something else since then keeps it.
fn still_ours(now: &str) -> bool {
    now.eq_ignore_ascii_case(PROFILE_PRIORITY_ONLY)
}

/// The sound Windows would have made, had it shown the banner.
pub fn sound() {
    use windows::Win32::Media::Audio::*;
    let _ = unsafe { PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM) };
}

/// Suppress Windows 11 native toast banners by switching on its Do Not Disturb.
/// Leaves a note on disk first so exit, crash, or `--restore` puts it back.
/// If the user already has it on, in any form, nothing is recorded or changed.
pub fn suppress_banners() {
    let note = banners_note();
    if note.exists() {
        return;
    }
    let Some(prev) = query_quiet_profile() else { return };
    if !prev.eq_ignore_ascii_case(PROFILE_UNRESTRICTED) {
        return;
    }
    if smooth_core::store::write_atomic(&note, prev.as_bytes()).is_err() {
        return;
    }
    if !set_quiet_profile(PROFILE_PRIORITY_ONLY) {
        let _ = std::fs::remove_file(note);
    }
}

/// Take back what `suppress_banners` did.
/// Safe to call at any time and from any process (including the guard).
pub fn restore_banners() {
    let note = banners_note();
    if !note.exists() {
        return;
    }
    // Windows may not answer now. The note stays, and the next start tries again.
    let Some(now) = query_quiet_profile() else { return };
    if !still_ours(&now) || set_quiet_profile(PROFILE_UNRESTRICTED) {
        let _ = std::fs::remove_file(note);
    }
}

/// The list that Windows itself keeps.
fn database() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
type Stamp = (u64, SystemTime);
/// Changes whenever a notification comes or goes, and costs next to nothing to ask for. The time in the
/// folder lags behind, only an open file tells the real one.
fn stamp() -> Option<(Stamp, Option<Stamp>)> {
    let of = |p: PathBuf| {
        let m = File::open(p).ok()?.metadata().ok()?;
        Some((m.len(), m.modified().ok()?))
    };
    let db = database()?;
    // New entries go to a second file first, which is not always there.
    Some((of(db.clone())?, of(db.with_extension("db-wal"))))
}
fn filetime_now() -> i64 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    (secs + WINDOWS_EPOCH) * 10_000_000
}

/// Read all active toast notifications straight from `wpndatabase.db` without calling WinRT's
/// `GetNotificationsAsync` (which makes `WpnUserService` rewrite `wpndatabase.db` on every call,
/// causing continuous disk churn and missing pictures). `None` when the database cannot be read or
/// its schema differs from expected. `known` are the notes from the previous read.
fn read_all(known: &[Note]) -> Option<Vec<Note>> {
    let db = Db::open(&database()?)?;
    read_from(&db, known, filetime_now(), crate::apps::sender_name)
}

fn read_from(db: &Db, known: &[Note], now_ft: i64, sender_name: impl Fn(&str) -> String) -> Option<Vec<Note>> {
    const ALL: &CStr = c"SELECT n.Id, n.Payload, h.PrimaryId, n.ArrivalTime \
        FROM Notification n \
        JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
        WHERE n.Type = 'toast' \
          AND (n.ExpiryTime IS NULL OR n.ExpiryTime = 0 OR n.ExpiryTime > ?1) \
        ORDER BY n.ArrivalTime DESC, n.Id DESC";
    let rows = db.rows(ALL, now_ft)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok([id, xml, sender, at]) = <[String; 4]>::try_from(row) else { continue };
        let Ok(id) = id.parse::<u32>() else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - WINDOWS_EPOCH,
            face: face(&xml),
            link: link(&xml),
            silent: silent(&xml),
        });
    }
    Some(out)
}
/// The official way, used only as a throttled fallback if `wpndatabase.db` cannot be read.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - WINDOWS_EPOCH,
        face: None,
        link: None,
        silent: false,
    })
}

/// Removing or clearing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now; `cleared` means the user just
/// cleared everything.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32], cleared: bool) {
    if cleared {
        gone.extend(present.iter().copied());
    }
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        // Still to be done, if the look right after it fails.
        let (mut cleared, mut forced) = (false, false);
        // Consecutive database read failures and last WinRT fallback time.
        let (mut db_miss, mut last_fallback): (u32, Option<Instant>) = (0, None);
        let mut looks = Looks::default();
        loop {
            // The change event only works for packaged apps, so watch `wpndatabase.db` for changes
            // and read it read-only. Never poll `GetNotificationsAsync` in a loop: it makes
            // `WpnUserService` rewrite the database, which would re-trigger the stamp check.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    gone.extend(last.iter().map(|n| n.id));
                    (cleared, forced) = (true, true);
                    looks.again();
                }
                Ok(Cmd::Look) => looks.again(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            if !looks.due(stamp()) {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                looks.again();
                continue;
            }
            let (present, mut now) = match read_all(&last) {
                Some(v) => {
                    db_miss = 0;
                    last_fallback = None;
                    let ids: Vec<u32> = v.iter().map(|n| n.id).collect();
                    (ids, v)
                }
                None if db_miss < DB_RETRIES => {
                    db_miss += 1;
                    looks.again();
                    continue;
                }
                None => {
                    if !forced && last_fallback.is_some_and(|t| t.elapsed() < FALLBACK_COOLDOWN) {
                        continue;
                    }
                    last_fallback = Some(Instant::now());
                    let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                        continue;
                    };
                    // `GetNotificationsAsync` itself touches `wpndatabase.db`; settle the stamp so it
                    // does not re-trigger another look on the next turn.
                    looks.settle(stamp());
                    let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
                    let notes = list.into_iter().filter_map(|n| ask(&n).ok()).collect();
                    (ids, notes)
                }
            };
            still_gone(&mut gone, &present, cleared);
            cleared = false;
            forced = false;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse((n.at, n.id)));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        still_gone(&mut gone, &[1, 2, 3], true);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1], false);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3], false);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4], false);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[], false);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8], false);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8], false);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }

    #[test]
    fn a_choice_made_in_the_meantime_stays() {
        assert!(still_ours(PROFILE_PRIORITY_ONLY));
        assert!(!still_ours(PROFILE_UNRESTRICTED));
        assert!(!still_ours("Microsoft.QuietHoursProfile.AlarmsOnly"));
    }

    #[test]
    fn queries_windows_quiet_profile() {
        let p = query_quiet_profile();
        assert!(p.as_deref().is_some_and(|s| s.starts_with("Microsoft.QuietHoursProfile.")), "unexpected quiet profile: {p:?}");
    }

    #[test]
    fn read_from_filters_toasts_expiry_and_orders_newest_first() {
        // Windows FILETIME for 2026-01-01 00:00:00 UTC (unix 1767225600).
        const BASE_UNIX: i64 = 1_767_225_600;
        const NOW_FT: i64 = (BASE_UNIX + WINDOWS_EPOCH) * 10_000_000;
        let db = Db::memory(c"
            CREATE TABLE NotificationHandler (RecordId INTEGER PRIMARY KEY, PrimaryId TEXT NOT NULL);
            CREATE TABLE Notification (
                Id INTEGER NOT NULL,
                HandlerId INTEGER NOT NULL,
                Type TEXT NOT NULL,
                Payload BLOB,
                ExpiryTime INT64,
                ArrivalTime INT64
            );
            INSERT INTO NotificationHandler VALUES (1, 'App.One'), (2, 'App.Two');
            -- Active toast with no expiry (ExpiryTime = 0).
            INSERT INTO Notification VALUES (10, 1, 'toast', '<toast><visual><binding><text>Hello</text><text>World</text></binding></visual></toast>', 0, 134117000000000000);
            -- Active toast with future expiry and newer arrival.
            INSERT INTO Notification VALUES (11, 2, 'toast', '<toast activationType=\"protocol\" launch=\"https://example.com\"><visual><binding><text>Newer</text></binding></visual></toast>', 135000000000000000, 134117010000000000);
            -- Active toast with NULL expiry.
            INSERT INTO Notification VALUES (12, 1, 'toast', '<toast><visual><binding><text>NullExp</text></binding></visual></toast>', NULL, 134116990000000000);
            -- Expired toast (ExpiryTime <= NOW_FT): must be excluded.
            INSERT INTO Notification VALUES (13, 1, 'toast', '<toast><visual><binding><text>Old</text></binding></visual></toast>', 134116900000000000, 134116800000000000);
            -- Non-toast badge row: must be excluded.
            INSERT INTO Notification VALUES (14, 1, 'badge', '<badge value=\"3\"/>', 0, 134117020000000000);
        ");
        let known = vec![Note { id: 99, app: "Cached One".into(), aumid: "App.One".into(), title: String::new(), body: String::new(), at: 0, face: None, link: None, silent: false }];
        let notes = read_from(&db, &known, NOW_FT, |id| format!("Resolved:{id}")).unwrap();
        let ids: Vec<u32> = notes.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![11, 10, 12]);
        assert_eq!(notes[0].app, "Resolved:App.Two");
        assert_eq!(notes[0].title, "Newer");
        assert_eq!(notes[0].link.as_deref(), Some("https://example.com"));
        assert_eq!(notes[1].app, "Cached One");
        assert_eq!(notes[1].title, "Hello");
        assert_eq!(notes[1].body, "World");
        assert_eq!(notes[2].title, "NullExp");
    }
}
