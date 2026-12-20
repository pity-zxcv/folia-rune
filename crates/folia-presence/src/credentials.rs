// Operating-system keyring access for service tokens. Every operation can block on a system prompt,
// so callers invoke it from a worker thread.

pub const LASTFM_ACCOUNT: &str = "presence-lastfm-session";
pub const LISTENBRAINZ_ACCOUNT: &str = "presence-listenbrainz-token";

pub trait CredentialStore: Send + Sync {
    fn get(&self, account: &str) -> anyhow::Result<Option<String>>;
    fn set(&self, account: &str, secret: &str) -> anyhow::Result<()>;
    fn delete(&self, account: &str) -> anyhow::Result<()>;
}

#[derive(Debug, Clone)]
pub struct KeyringCredentials {
    service: String,
}

impl KeyringCredentials {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, keyring::Error> {
        keyring::Entry::new(&self.service, account)
    }
}

impl CredentialStore for KeyringCredentials {
    fn get(&self, account: &str) -> anyhow::Result<Option<String>> {
        match self.entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn set(&self, account: &str, secret: &str) -> anyhow::Result<()> {
        self.entry(account)?.set_password(secret)?;
        Ok(())
    }

    fn delete(&self, account: &str) -> anyhow::Result<()> {
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}
