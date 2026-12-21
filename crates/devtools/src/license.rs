//! Issues keys with the release key and keeps a list of them with the author's notes.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use ed25519_dalek::{Signer, SigningKey, pkcs8::DecodePrivateKey};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use update::License;

use crate::{Result, invalid};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    #[serde(flatten)]
    pub license: License,
    /// For the author only; it is not part of the key.
    pub note: String,
    pub revoked: bool,
}

pub struct KeyStore {
    /// Holds `keys.json` and one folder per key under `keys`.
    pub dir: PathBuf,
    pub signing_key: PathBuf,
    /// Receives the ids of the revoked keys, one per line.
    pub revoked_list: PathBuf,
}

impl KeyStore {
    fn index(&self) -> PathBuf {
        self.dir.join("keys.json")
    }

    pub fn list(&self) -> Result<Vec<Key>> {
        match fs::read(self.index()) {
            Ok(raw) => Ok(serde_json::from_slice(&raw)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn create(&self, note: &str) -> Result<Vec<Key>> {
        let mut keys = self.list()?;
        let used: HashSet<_> = keys.iter().map(|key| key.license.id.clone()).collect();
        let id = loop {
            let id = format!("{:08X}", getrandom::u32().map_err(io::Error::other)?);
            if !used.contains(&id) {
                break id;
            }
        };
        let date = OffsetDateTime::now_utc().date().to_string();
        let license = License { id, date };
        self.write(&license)?;
        keys.push(Key {
            license,
            note: note.trim().into(),
            revoked: false,
        });
        self.save(keys)
    }

    pub fn set_note(&self, id: &str, note: &str) -> Result<Vec<Key>> {
        self.change(id, |key| key.note = note.trim().into())
    }

    pub fn set_revoked(&self, id: &str, revoked: bool) -> Result<Vec<Key>> {
        let keys = self.change(id, |key| key.revoked = revoked)?;
        let ids: String = keys
            .iter()
            .filter(|key| key.revoked)
            .map(|key| format!("{}\n", key.license.id))
            .collect();
        fs::write(&self.revoked_list, ids)?;
        Ok(keys)
    }

    /// Writes the key file again, in case it was moved away, and returns its folder.
    pub fn write_file(&self, id: &str) -> Result<PathBuf> {
        let keys = self.list()?;
        let key = keys.iter().find(|key| key.license.id == id);
        self.write(&key.ok_or_else(|| missing(id))?.license)
    }

    fn change(&self, id: &str, edit: impl FnOnce(&mut Key)) -> Result<Vec<Key>> {
        let mut keys = self.list()?;
        let key = keys.iter_mut().find(|key| key.license.id == id);
        edit(key.ok_or_else(|| missing(id))?);
        self.save(keys)
    }

    fn save(&self, keys: Vec<Key>) -> Result<Vec<Key>> {
        install::write_json_durably(&self.index(), &keys, true)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(keys)
    }

    fn write(&self, license: &License) -> Result<PathBuf> {
        let token = sign(license, &self.signing_key)?;
        let folder = self.dir.join("keys").join(&license.id);
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(install::LICENSE_FILE), token)?;
        Ok(folder)
    }
}

fn missing(id: &str) -> crate::Error {
    invalid(format!("没有编号为 {id} 的 key"))
}

fn sign(license: &License, key: &Path) -> Result<String> {
    let key = SigningKey::read_pkcs8_pem_file(key)
        .map_err(|err| invalid(format!("读取签名私钥失败：{err}")))?;
    Ok(license.issue(|bytes| key.sign(bytes).to_bytes())?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, spki::der::pem::LineEnding};

    #[test]
    fn keys_are_issued_noted_and_revoked() {
        let temp = tempfile::tempdir().unwrap();
        let key = SigningKey::from_bytes(&[3; 32]);
        let pem = temp.path().join("key.pem");
        key.write_pkcs8_pem_file(&pem, LineEnding::LF).unwrap();
        let store = KeyStore {
            dir: temp.path().join("store"),
            signing_key: pem,
            revoked_list: temp.path().join("revoked.txt"),
        };
        assert!(store.list().unwrap().is_empty());
        store.create(" 甲 ").unwrap();
        let keys = store.create("").unwrap();
        let (first, second) = (&keys[0].license, &keys[1].license);
        assert_eq!(keys[0].note, "甲");
        assert_ne!(first.id, second.id);

        let folder = store.write_file(&first.id).unwrap();
        let token = fs::read_to_string(folder.join(install::LICENSE_FILE)).unwrap();
        let public = update::encode_spki_public_key(key.verifying_key().as_bytes());
        assert_eq!(&License::read(&token, &public).unwrap(), first);
        assert!(!token.contains('甲'));

        store.set_note(&second.id, "乙").unwrap();
        store.set_revoked(&second.id, true).unwrap();
        let keys = store.list().unwrap();
        assert_eq!((keys[1].note.as_str(), keys[1].revoked), ("乙", true));
        let revoked = || fs::read_to_string(&store.revoked_list).unwrap();
        assert_eq!(revoked(), format!("{}\n", second.id));
        store.set_revoked(&second.id, false).unwrap();
        assert_eq!(revoked(), "");
        assert!(store.set_note("nope", "").is_err());
    }
}
