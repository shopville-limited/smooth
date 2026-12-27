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
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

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

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&database()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
            silent: silent(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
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
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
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
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        // Still to be done, if the look right after it fails.
        let (mut cleared, mut forced) = (false, false);
        let mut looks = Looks::default();
        loop {
            // The change event only works for packaged apps, so look every now and then. Every notification
            // there is costs several calls into another process, so ask first whether anything was written.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    (cleared, forced) = (true, true);
                    looks.again();
                }
                Ok(Cmd::Look) => looks.again(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Before the look: what is written during it counts for the next one.
            if !looks.due(stamp()) {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                looks.again();
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                looks.again();
                continue;
            };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            still_gone(&mut gone, &ids, cleared);
            cleared = false;
            if !forced && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    looks.again();
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 {
                ids
            } else {
                looks.again();
                vec![]
            };
            forced = false;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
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
}
