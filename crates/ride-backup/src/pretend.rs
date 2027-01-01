//! A cloud in memory, for tests.

use std::sync::Mutex;

use async_trait::async_trait;

use crate::{BackupError, Cloud, Kind, Remote, sha256};

#[derive(Default)]
pub struct PretendCloud {
    files: Mutex<Vec<(Remote, Vec<u8>)>>,
    /// Said to a file of this name when it is sent or fetched.
    pub trouble: Mutex<Option<(String, BackupError)>>,
}

impl PretendCloud {
    pub fn names(&self) -> Vec<String> {
        let files = self.files.lock().unwrap();
        files.iter().map(|(r, _)| r.name.clone()).collect()
    }

    /// Change what a file holds without its checksum following.
    pub fn damage(&self, name: &str) {
        for (r, bytes) in self.files.lock().unwrap().iter_mut() {
            if r.name == name {
                bytes.push(b'!');
            }
        }
    }

    fn check(&self, name: &str) -> Result<(), BackupError> {
        match &*self.trouble.lock().unwrap() {
            Some((bad, e)) if bad == name => Err(e.clone()),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl Cloud for PretendCloud {
    async fn list(&self) -> Result<Vec<Remote>, BackupError> {
        let files = self.files.lock().unwrap();
        Ok(files.iter().map(|(r, _)| r.clone()).collect())
    }

    async fn add(&self, kind: Kind, name: &str, bytes: &[u8]) -> Result<(), BackupError> {
        self.check(name)?;
        let mut files = self.files.lock().unwrap();
        let n = files.len();
        let remote = Remote {
            id: n.to_string(),
            kind,
            name: name.into(),
            sha256: sha256(bytes),
            modified: format!("2027-01-01T00:{n:04}"),
        };
        files.push((remote, bytes.to_vec()));
        Ok(())
    }

    async fn replace(&self, id: &str, bytes: &[u8]) -> Result<(), BackupError> {
        let mut files = self.files.lock().unwrap();
        let (remote, held) = files.iter_mut().find(|(r, _)| r.id == id).unwrap();
        remote.sha256 = sha256(bytes);
        *held = bytes.to_vec();
        Ok(())
    }

    async fn get(&self, id: &str) -> Result<Vec<u8>, BackupError> {
        let files = self.files.lock().unwrap();
        let (remote, bytes) = files.iter().find(|(r, _)| r.id == id).unwrap();
        self.check(&remote.name)?;
        Ok(bytes.clone())
    }
}
