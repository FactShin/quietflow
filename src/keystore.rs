//! API keys in the system's password store: Windows Credential Manager, the macOS Keychain, or the
//! Linux Secret Service (through `secret-tool`, when installed). Each key is stored under
//! "QuietFlow:<slot>", e.g. "QuietFlow:cleanup:openai". Values are cached so the store is asked
//! once per run.

use std::collections::HashMap;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

fn cached(name: &str) -> Option<Option<String>> {
    CACHE.lock().ok()?.as_ref()?.get(name).cloned()
}

fn remember(name: &str, v: Option<String>) {
    if let Ok(mut c) = CACHE.lock() {
        c.get_or_insert_with(HashMap::new).insert(name.to_string(), v);
    }
}

/// Is there a password store on this computer?
pub fn available() -> bool {
    if cfg!(windows) || cfg!(target_os = "macos") {
        return true;
    }
    crate::cli::find_program("secret-tool", "").is_some()
}

pub fn get(name: &str) -> Option<String> {
    if let Some(v) = cached(name) {
        return v;
    }
    let v = imp::get(name).filter(|s| !s.is_empty());
    remember(name, v.clone());
    v
}

/// Save (or replace) a secret. Returns true when it is in the store.
pub fn set(name: &str, secret: &str) -> bool {
    if cached(name).flatten().as_deref() == Some(secret) {
        return true;
    }
    let ok = imp::set(name, secret);
    if ok {
        remember(name, Some(secret.to_string()));
    }
    ok
}

pub fn delete(name: &str) {
    imp::delete(name);
    remember(name, None);
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target(name: &str) -> Vec<u16> {
        wide(&format!("QuietFlow:{name}"))
    }

    pub fn get(name: &str) -> Option<String> {
        let t = target(name);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            if CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 || p.is_null() {
                return None;
            }
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const std::ffi::c_void);
            String::from_utf8(bytes).ok()
        }
    }

    pub fn set(name: &str, secret: &str) -> bool {
        let t = target(name);
        let user = wide("QuietFlow");
        let blob = secret.as_bytes();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: t.as_ptr() as *mut u16,
            Comment: std::ptr::null_mut(),
            LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user.as_ptr() as *mut u16,
        };
        unsafe { CredWriteW(&cred, 0) != 0 }
    }

    pub fn delete(name: &str) {
        let t = target(name);
        unsafe {
            CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0);
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;

    pub fn get(name: &str) -> Option<String> {
        let out = Command::new("security").args(["find-generic-password", "-s", "QuietFlow", "-a", name, "-w"]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn set(name: &str, secret: &str) -> bool {
        Command::new("security")
            .args(["add-generic-password", "-U", "-s", "QuietFlow", "-a", name, "-w", secret])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub fn delete(name: &str) {
        let _ = Command::new("security").args(["delete-generic-password", "-s", "QuietFlow", "-a", name]).output();
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::io::Write;
    use std::process::{Command, Stdio};

    pub fn get(name: &str) -> Option<String> {
        let out = Command::new("secret-tool").args(["lookup", "service", "quietflow", "key", name]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn set(name: &str, secret: &str) -> bool {
        let Ok(mut child) = Command::new("secret-tool")
            .args(["store", "--label", &format!("QuietFlow {name}"), "service", "quietflow", "key", name])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(secret.as_bytes());
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    pub fn delete(name: &str) {
        let _ = Command::new("secret-tool").args(["clear", "service", "quietflow", "key", name]).output();
    }
}
