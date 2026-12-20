//! OS credential sealing, the host-injected primitive upstream takes from Electron's safeStorage.
//! On Windows safeStorage is DPAPI in user scope, so the verbatim equivalent is
//! CryptProtectData/CryptUnprotectData with no entropy modifier and no machine flag: a ciphertext
//! opens only for the same OS user on the same machine, exactly as a safeStorage ciphertext.
//! Non-Windows platforms report unavailable; the secrets semantics layer translates that into
//! upstream's memory-only behavior (Linux `basic_text` is refused upstream rather than emulated).

/// User-scope sealing round trips, or why not.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsSeal;

impl OsSeal {
    /// Upstream asks `isEncryptionAvailable()` at every use. On Windows DPAPI is always available to
    /// a user process; elsewhere the honest answer is false until a keychain/libsecret backend lands.
    pub fn available(&self) -> bool {
        cfg!(windows)
    }

    /// `safeStorage.encryptString`: plaintext bytes to user-scoped ciphertext.
    pub fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        #[cfg(windows)]
        {
            imp::protect(plain)
        }
        #[cfg(not(windows))]
        {
            let _ = plain;
            Err("encryption-unavailable".to_owned())
        }
    }

    /// `safeStorage.decryptString`: ciphertext back to plaintext bytes (UTF-8 validity is the caller's).
    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        #[cfg(windows)]
        {
            imp::unprotect(sealed)
        }
        #[cfg(not(windows))]
        {
            let _ = sealed;
            Err("encryption-unavailable".to_owned())
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::core::PCWSTR;

    struct BlobFree(*mut u8);

    impl Drop for BlobFree {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the pointer came from a successful CryptProtectData/CryptUnprotectData
                // output blob, which the contract requires freeing with LocalFree exactly once.
                unsafe {
                    let _ = LocalFree(Some(HLOCAL(self.0 as *mut std::ffi::c_void)));
                }
            }
        }
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` points at `data`, alive for the call; `output` is valid writable memory the
        // API fills. Null description/entropy/prompt, flags 0 = user scope, matching safeStorage.
        let result = unsafe { CryptProtectData(&input, PCWSTR::null(), None, None, None, 0, &mut output) };
        if result.is_err() {
            return Err("dpapi-protect-failed".to_owned());
        }
        let guard = BlobFree(output.pbData);
        // SAFETY: a successful protect guarantees pbData valid for cbData bytes.
        let bytes = unsafe { std::slice::from_raw_parts(guard.0, output.cbData as usize) }.to_vec();
        Ok(bytes)
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: same contract as protect.
        let result = unsafe { CryptUnprotectData(&input, None, None, None, None, 0, &mut output) };
        if result.is_err() {
            return Err("dpapi-unprotect-failed".to_owned());
        }
        let guard = BlobFree(output.pbData);
        // SAFETY: a successful unprotect guarantees pbData valid for cbData bytes.
        let bytes = unsafe { std::slice::from_raw_parts(guard.0, output.cbData as usize) }.to_vec();
        Ok(bytes)
    }
}
