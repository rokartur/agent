//! What the administrator's managed policy, the one ADE reads (`ade/core/src/policy.rs`), says about the MCP gateway.

use std::path::{Path, PathBuf};

use serde_json::Value;

mod remote;

/// Whether the policy turns the gateway off. A policy that cannot be read does too: it may hold that very limit.
pub(super) fn denies_gateway() -> bool {
    denied(from_file(&file()), native(), remote::saved().as_deref())
}

type Source = Result<Option<Value>, ()>;

fn denied(file: Source, native: Source, copy: Option<&Path>) -> bool {
    let installed = match (file, native) {
        (Ok(None), policy) | (policy, Ok(None)) => policy,
        // ADE refuses two policies at once too.
        _ => Err(()),
    };
    match installed.and_then(|policy| policy.map_or(Ok(None), |policy| remote::follow(policy, copy))) {
        Ok(None) => false,
        Ok(Some(policy)) => {
            let allows = |limit: &Value| limit.is_null() || limit == true;
            !policy.is_object() || !allows(&policy["mcpGateway"]) || !allows(&policy["limits"]["mcpGateway"])
        }
        Err(()) => true,
    }
}

fn file() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("ADE_POLICY_FILE") {
        return path.into();
    }
    #[cfg(target_os = "macos")]
    const PATH: &str = "/Library/Application Support/Agent/policy.json";
    // Not `%ProgramData%`: the user sets that variable, and could point it at a policy of their own.
    #[cfg(windows)]
    const PATH: &str = r"C:\ProgramData\Agent\policy.json";
    #[cfg(not(any(target_os = "macos", windows)))]
    const PATH: &str = "/etc/agent/policy.json";
    PATH.into()
}

fn from_file(path: &Path) -> Source {
    match std::fs::read(path) {
        Ok(bytes) => parse(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(_) => Err(()),
    }
}

fn parse(bytes: &[u8]) -> Source {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map(Some).map_err(|_| ())
}

#[cfg(target_os = "macos")]
fn native() -> Source {
    const PLIST: &str = "/Library/Managed Preferences/com.rokartur.agent.plist";
    if std::fs::symlink_metadata(PLIST).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    let plutil = |args: &[&str]| {
        let out = crate::process::command("/usr/bin/plutil").args(args).args(["-o", "-", PLIST]).stdin(std::process::Stdio::null()).output().map_err(|_| ())?;
        out.status.success().then_some(out.stdout).ok_or(())
    };
    if let Ok(policy) = plutil(&["-extract", "Policy", "raw"]) {
        return parse(&policy);
    }
    // plutil fails alike for a missing key and a broken file, so look for the key itself.
    let whole = String::from_utf8(plutil(&["-convert", "xml1"])?).map_err(|_| ())?;
    if whole.contains("<key>Policy</key>") { Err(()) } else { Ok(None) }
}

#[cfg(windows)]
fn native() -> Source {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: isize, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u16, size: *mut u32) -> i32;
    }
    const LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
    const STRING_ONLY: u32 = 2;
    const NOT_FOUND: i32 = 2;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (path, name) = (wide(r"SOFTWARE\Policies\Rokartur\Agent"), wide("Policy"));
    let mut size = 0;
    // SAFETY: both strings end in NUL; a null data pointer asks only for the size in bytes.
    let found = unsafe { RegGetValueW(LOCAL_MACHINE, path.as_ptr(), name.as_ptr(), STRING_ONLY, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
    if found == NOT_FOUND {
        return Ok(None);
    }
    if found != 0 {
        return Err(());
    }
    let mut data = vec![0u16; size as usize / 2 + 1];
    size = data.len() as u32 * 2;
    // SAFETY: `data` holds the `size` bytes the call may write, and both strings end in NUL.
    if unsafe { RegGetValueW(LOCAL_MACHINE, path.as_ptr(), name.as_ptr(), STRING_ONLY, std::ptr::null_mut(), data.as_mut_ptr(), &mut size) } != 0 {
        return Err(());
    }
    let end = data.iter().position(|unit| *unit == 0).unwrap_or(data.len());
    parse(String::from_utf16(&data[..end]).map_err(|_| ())?.as_bytes())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn native() -> Source {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_readable_policy_without_the_limit_leaves_the_gateway_on() {
        assert!(!denied(Ok(None), Ok(None), None));
        for free in [json!({}), json!({"max_mode": "ask"}), json!({"schemaVersion": 1, "limits": {"mcpGateway": true, "telemetry": false}})] {
            assert!(!denied(Ok(Some(free.clone())), Ok(None), None), "{free}");
        }
        for off in [json!({"mcpGateway": false}), json!({"schemaVersion": 1, "limits": {"mcpGateway": false}}), json!({"limits": {"mcpGateway": "off"}}), json!([])] {
            assert!(denied(Ok(Some(off.clone())), Ok(None), None), "{off}");
            assert!(denied(Ok(None), Ok(Some(off.clone())), None), "{off}");
        }
        assert!(denied(Err(()), Ok(None), None));
        assert!(denied(Ok(None), Err(()), None));
        assert!(denied(Ok(Some(json!({}))), Ok(Some(json!({}))), None));
    }
}
