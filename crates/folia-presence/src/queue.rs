// Durable per-account scrobble queues. Writes are small JSON snapshots replaced atomically.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

#[derive(Debug, Deserialize)]
struct Saved<T> {
    version: u32,
    owner: String,
    items: Vec<T>,
}

/// One service's pending-scrobble file.
pub struct QueueFile(pub PathBuf);

impl QueueFile {
    /// Items belonging to `owner`. Another account's or an unreadable queue is treated as absent;
    /// sign-in code removes foreign files explicitly rather than merging them.
    pub fn load<T>(&self, owner: &str) -> anyhow::Result<Vec<T>>
    where
        T: Serialize + DeserializeOwned,
    {
        let bytes = match fs::read(&self.0) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let saved: Saved<T> = serde_json::from_slice(&bytes)?;
        anyhow::ensure!(saved.version == 1, "unsupported presence queue version {}", saved.version);
        Ok(if saved.owner == owner { saved.items } else { Vec::new() })
    }

    pub fn len<T>(&self, owner: &str) -> usize
    where
        T: Serialize + DeserializeOwned,
    {
        self.load::<T>(owner).map_or(0, |items: Vec<T>| items.len())
    }

    /// Append one item, cap the backlog, and persist before any network send is attempted.
    pub fn push<T>(&self, owner: &str, item: T, cap: usize) -> anyhow::Result<usize>
    where
        T: Serialize + DeserializeOwned + Clone,
    {
        let mut items = self.load(owner)?;
        items.push(item);
        if items.len() > cap {
            let extra = items.len() - cap;
            items.drain(..extra);
        }
        let len = items.len();
        self.save(owner, &items)?;
        Ok(len)
    }

    pub fn first<T>(&self, owner: &str, count: usize) -> anyhow::Result<Vec<T>>
    where
        T: Serialize + DeserializeOwned + Clone,
    {
        Ok(self.load(owner)?.into_iter().take(count).collect())
    }

    /// Remove `count` leading items after the service accepted exactly that batch.
    pub fn drain<T>(&self, owner: &str, count: usize) -> anyhow::Result<usize>
    where
        T: Serialize + DeserializeOwned + Clone,
    {
        let mut items: Vec<T> = self.load(owner)?;
        let count = count.min(items.len());
        items.drain(..count);
        let len = items.len();
        self.save(owner, &items)?;
        Ok(len)
    }

    pub fn save<T>(&self, owner: &str, items: &[T]) -> anyhow::Result<()>
    where
        T: Serialize,
    {
        if items.is_empty() {
            return self.clear();
        }
        if let Some(parent) = self.0.parent() {
            fs::create_dir_all(parent)?;
        }
        #[derive(Serialize)]
        struct SavedRef<'a, T> {
            version: u32,
            owner: &'a str,
            items: &'a [T],
        }
        let saved = SavedRef { version: 1, owner, items };
        let bytes = serde_json::to_vec(&saved)?;
        let temp = self.temp_path();
        let write = (|| {
            let mut file = fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()
        })();
        if write.is_err() {
            let _ = fs::remove_file(&temp);
        }
        write?;
        fs::rename(&temp, &self.0).inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })?;
        Ok(())
    }

    pub fn clear(&self) -> anyhow::Result<()> {
        match fs::remove_file(&self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn temp_path(&self) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        self.0.with_file_name(format!("presence-queue-{}-{nanos}-{serial}.tmp", std::process::id()))
    }
}

pub fn queue_len<T>(path: PathBuf, owner: String) -> usize
where
    T: Serialize + DeserializeOwned,
{
    QueueFile(path).len::<T>(&owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> PathBuf {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let dir = std::env::temp_dir().join(format!("folia-presence-test-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("tempdir");
        dir
    }

    #[test]
    fn queue_is_owner_scoped_and_drained_in_order() {
        let dir = tempdir("owner");
        let file = QueueFile(dir.join("queue.json"));
        file.push("alice", 1_u32, 10).expect("push");
        file.push("alice", 2_u32, 10).expect("push");
        assert_eq!(file.first::<u32>("alice", 1).expect("first"), vec![1]);
        assert_eq!(file.len::<u32>("mallory"), 0);
        assert_eq!(file.drain::<u32>("alice", 1).expect("drain"), 1);
        assert_eq!(file.first::<u32>("alice", 10).expect("first"), vec![2]);
        assert_eq!(file.drain::<u32>("alice", 10).expect("drain"), 0);
        assert!(!file.0.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn queue_caps_oldest_items() {
        let dir = tempdir("cap");
        let file = QueueFile(dir.join("queue.json"));
        for item in 0..5 {
            file.push("alice", item, 3).expect("push");
        }
        assert_eq!(file.first::<u32>("alice", 10).expect("first"), vec![2, 3, 4]);
        let _ = fs::remove_dir_all(dir);
    }
}
