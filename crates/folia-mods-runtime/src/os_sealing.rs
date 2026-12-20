//! OS credential sealing for the production main-entry host, the host-injected primitive upstream
//! takes from Electron's safeStorage. The platform binding lives in `folia-os-seal` (DPAPI user
//! scope on Windows — safeStorage's exact backing there); this module adapts it to the two sealer
//! traits of the semantics layer. Non-Windows platforms report unavailable, which the semantics
//! modules translate into upstream's memory-only behavior (Linux `basic_text` is refused upstream).

use folia_os_seal::OsSeal;

use crate::main_host::SealCrypto;
use crate::secrets_grants::SecretSealer;

/// `Clone`/`Copy` free: the sealing state lives in the OS, not the process.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsSealer;

impl SealCrypto for OsSealer {
    fn encryption_available(&self) -> bool {
        OsSeal.available()
    }

    fn encrypt_string(&self, plain: &str) -> Result<Vec<u8>, String> {
        OsSeal.seal(plain.as_bytes())
    }

    fn decrypt_string(&self, sealed: &[u8]) -> Result<String, String> {
        let bytes = OsSeal.open(sealed)?;
        String::from_utf8(bytes).map_err(|_| "dpapi-unprotect-failed".to_owned())
    }
}

impl SecretSealer for OsSealer {
    fn available(&self) -> bool {
        OsSeal.available()
    }

    fn seal(&self, value: &str) -> Result<Vec<u8>, String> {
        OsSeal.seal(value.as_bytes())
    }

    fn open(&self, sealed: &[u8]) -> Result<String, String> {
        let bytes = OsSeal.open(sealed)?;
        String::from_utf8(bytes).map_err(|_| "dpapi-unprotect-failed".to_owned())
    }
}
