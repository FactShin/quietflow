//! Encrypting the data file at rest (Windows): the system's data protection ties it to this
//! Windows account; an optional password is mixed in, so the file opens only with it.
//! Not available on macOS and Linux (their disks are usually encrypted as a whole).

pub fn available() -> bool {
    cfg!(windows)
}

#[cfg(windows)]
pub fn protect(data: &[u8], password: Option<&str>) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let pw: Vec<u8> = password.map(|p| p.as_bytes().to_vec()).unwrap_or_default();
    let entropy = CRYPT_INTEGER_BLOB { cbData: pw.len() as u32, pbData: pw.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    unsafe {
        let ok = CryptProtectData(
            &input,
            std::ptr::null(),
            if password.is_some() { &entropy } else { std::ptr::null() },
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        );
        if ok == 0 || out.pbData.is_null() {
            return Err("Windows couldn't encrypt the data.".into());
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

#[cfg(windows)]
pub fn unprotect(data: &[u8], password: Option<&str>) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let pw: Vec<u8> = password.map(|p| p.as_bytes().to_vec()).unwrap_or_default();
    let entropy = CRYPT_INTEGER_BLOB { cbData: pw.len() as u32, pbData: pw.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    unsafe {
        let ok = CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            if password.is_some() { &entropy } else { std::ptr::null() },
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        );
        if ok == 0 || out.pbData.is_null() {
            return Err("Couldn't decrypt (wrong password or another account).".into());
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

#[cfg(not(windows))]
pub fn protect(_data: &[u8], _password: Option<&str>) -> Result<Vec<u8>, String> {
    Err("Encryption at rest is available on Windows.".into())
}

#[cfg(not(windows))]
pub fn unprotect(_data: &[u8], _password: Option<&str>) -> Result<Vec<u8>, String> {
    Err("Encryption at rest is available on Windows.".into())
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn round_trip_with_and_without_password() {
        let data = b"hello quietflow";
        let a = super::protect(data, None).unwrap();
        assert_eq!(super::unprotect(&a, None).unwrap(), data);
        let b = super::protect(data, Some("pw")).unwrap();
        assert!(super::unprotect(&b, Some("wrong")).is_err());
        assert_eq!(super::unprotect(&b, Some("pw")).unwrap(), data);
    }
}
