//! Authorization tokens for the features that change the game balance. They are signed with the
//! release key, so anyone can check one but only the author can issue one.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::Signature;
use serde::{Deserialize, Serialize};

use crate::{error::UpdateError, manifest::decode_spki_public_key};

/// Keeps a token signature from ever passing as a manifest signature, and the other way round.
const CONTEXT: &[u8] = b"rust-license\n";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct License {
    pub id: String,
    pub date: String,
}

impl License {
    /// Builds the token text; `sign` signs the given bytes with the release key.
    pub fn issue(&self, sign: impl FnOnce(&[u8]) -> [u8; 64]) -> Result<String, UpdateError> {
        let payload = serde_json::to_vec(self).map_err(|_| UpdateError::InvalidLicense)?;
        let signature = sign(&signed_bytes(&payload));
        Ok(format!("{}.{}", B64.encode(payload), B64.encode(signature)))
    }

    /// Reads a token, rejecting any that the release key did not sign.
    pub fn read(token: &str, public_key_b64: &str) -> Result<Self, UpdateError> {
        let invalid = |_| UpdateError::InvalidLicense;
        let (payload, signature) = token
            .trim()
            .split_once('.')
            .ok_or(UpdateError::InvalidLicense)?;
        let payload = B64.decode(payload).map_err(invalid)?;
        let signature = B64.decode(signature).map_err(invalid)?;
        let signature =
            Signature::from_slice(&signature).map_err(|_| UpdateError::InvalidLicense)?;
        decode_spki_public_key(public_key_b64)?
            .verify_strict(&signed_bytes(&payload), &signature)
            .map_err(|_| UpdateError::InvalidLicense)?;
        serde_json::from_slice(&payload).map_err(|_| UpdateError::InvalidLicense)
    }
}

fn signed_bytes(payload: &[u8]) -> Vec<u8> {
    [CONTEXT, payload].concat()
}
