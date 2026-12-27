//! The admin key for the costs, kept by Windows itself. It is never written to a file of ours, and never logged.
use windows::core::*;
use windows::Win32::Security::Credentials::*;

const OURS: PCWSTR = w!("Smooth/AnthropicAdminKey");
/// Whoever has used this program before need not look for the key again.
const BEFORE: PCWSTR = w!("ClaudeMonitor/AdminApiKey");

/// Whether it can be sent as a header at all.
pub fn plausible(key: &str) -> bool {
    key.starts_with("sk-ant-") && key.len() < 512 && key.bytes().all(|b| b.is_ascii_graphic())
}

pub fn admin_key() -> Option<String> {
    read(OURS).or_else(|| read(BEFORE)).filter(|k| plausible(k))
}

fn read(name: PCWSTR) -> Option<String> {
    unsafe {
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(name, CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let blob = if c.CredentialBlob.is_null() { vec![] } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
        CredFree(p as _);
        text(&blob)
    }
}
/// Windows keeps bytes. By custom they are UTF-16.
fn text(blob: &[u8]) -> Option<String> {
    let wide: Vec<u16> = blob.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    String::from_utf16(&wide).ok().map(|s| s.trim_end_matches('\0').trim().to_string()).filter(|s| !s.is_empty())
}

pub fn keep_admin_key(key: &str) -> bool {
    let mut blob: Vec<u8> = key.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut user: Vec<u16> = "admin\0".encode_utf16().collect();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(OURS.as_ptr() as _),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_is_read_as_it_was_kept() {
        let blob: Vec<u8> = "sk-ant-example".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(text(&blob).as_deref(), Some("sk-ant-example"));
        assert_eq!(text(&[]), None);
    }
    #[test]
    fn nothing_else_gets_into_the_headers() {
        assert!(plausible("sk-ant-example"));
        assert!(!plausible("sk-ant-a\r\nhost: b"));
        assert!(!plausible("password"));
    }
}
