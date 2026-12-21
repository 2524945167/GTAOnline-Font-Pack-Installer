use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::UpdateError;

/// Default product version matching Node `RECODE191.version`.
pub const DEFAULT_VERSION: &str = "1.5.0";

/// Default GitHub repository matching Node `RECODE191.repo`.
pub const DEFAULT_REPO: &str = "2524945167/RECODE";

/// Default Ed25519 public key (Base64 DER SPKI) matching Node `RECODE191.key`.
pub const DEFAULT_PUBLIC_KEY_B64: &str =
    "MCowBQYDK2VwAyEAV/M5YYJudfCrHz9RA4S76R9ijajQS87/8JdVscSZI8o=";

/// ASN.1 DER SubjectPublicKeyInfo prefix for an Ed25519 public key (RFC 8410).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Release manifest (`update.json`) produced by `release/publish.cjs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub app: String,
    pub version: String,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    /// Installs without asking when true; otherwise the user may put the update off.
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub notes: BTreeMap<String, Vec<String>>,
    pub files: Vec<ManifestFile>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// Single file entry in `update.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    #[serde(default)]
    pub role: Option<String>,
}

impl ManifestFile {
    pub fn is_exe(&self) -> bool {
        self.role.as_deref() == Some("exe")
    }
}

/// Decodes a Base64 DER SPKI Ed25519 public key into a `VerifyingKey`.
pub fn decode_spki_public_key(public_key_b64: &str) -> Result<VerifyingKey, UpdateError> {
    let der = B64
        .decode(public_key_b64.trim())
        .map_err(|_| UpdateError::InvalidPublicKey)?;
    if der.len() != 44 || der[..12] != ED25519_SPKI_PREFIX {
        return Err(UpdateError::InvalidPublicKey);
    }
    let raw: [u8; 32] = der[12..44]
        .try_into()
        .map_err(|_| UpdateError::InvalidPublicKey)?;
    VerifyingKey::from_bytes(&raw).map_err(|_| UpdateError::InvalidPublicKey)
}

/// Encodes a 32-byte raw Ed25519 public key into Base64 DER SPKI (useful for tests and tools).
pub fn encode_spki_public_key(raw_key: &[u8; 32]) -> String {
    let mut der = Vec::with_capacity(44);
    der.extend_from_slice(&ED25519_SPKI_PREFIX);
    der.extend_from_slice(raw_key);
    B64.encode(der)
}

/// Verifies `update.sig` (Base64 Ed25519 signature) against the raw UTF-8 bytes of `update.json`.
pub fn verify_manifest_signature(
    manifest_bytes: &[u8],
    sig_b64: &str,
    public_key_b64: &str,
) -> Result<(), UpdateError> {
    let key = decode_spki_public_key(public_key_b64)?;
    let sig_bytes = B64
        .decode(sig_b64.trim())
        .map_err(|_| UpdateError::InvalidSignature)?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidSignature)?;
    let signature = Signature::from_bytes(&sig_arr);
    key.verify_strict(manifest_bytes, &signature)
        .map_err(|_| UpdateError::InvalidSignature)
}

/// Parses and validates `update.json` bytes matching `update-1914.js` rules.
pub fn parse_and_validate_manifest(
    bytes: &[u8],
    allow_http: bool,
) -> Result<Manifest, UpdateError> {
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| UpdateError::InvalidManifestFormat)?;
    if manifest.app != "RECODE" || !is_valid_version(&manifest.version) {
        return Err(UpdateError::InvalidManifestFormat);
    }
    for file in &manifest.files {
        let url_ok =
            file.url.starts_with("https://") || (allow_http && file.url.starts_with("http://"));
        if !is_safe_rel_path(&file.path) || !is_valid_sha256(&file.sha256) || !url_ok {
            return Err(UpdateError::InvalidManifestFile(file.path.clone()));
        }
    }
    for path in &manifest.remove {
        if !is_safe_rel_path(path) {
            return Err(UpdateError::InvalidManifestPath(path.clone()));
        }
    }
    Ok(manifest)
}

/// Checks `^\d+(\.\d+){1,3}$` (2 to 4 numeric dot-separated segments).
pub fn is_valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
}

/// Compares dot-separated numeric version strings segment by segment (`cmp` in Node).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let left: Vec<u64> = a
        .split('.')
        .map(|s| s.parse::<u64>().unwrap_or(0))
        .collect();
    let right: Vec<u64> = b
        .split('.')
        .map(|s| s.parse::<u64>().unwrap_or(0))
        .collect();
    let len = left.len().max(right.len());
    for i in 0..len {
        let lv = left.get(i).copied().unwrap_or(0);
        let rv = right.get(i).copied().unwrap_or(0);
        match lv.cmp(&rv) {
            Ordering::Equal => {}
            ord => return ord,
        }
    }
    Ordering::Equal
}

/// Validates a manifest relative path (`safe` in Node): rejects empty segments, `.`, `..`,
/// Windows reserved characters, control characters, and paths >= 400 bytes.
pub fn is_safe_rel_path(rel: &str) -> bool {
    if rel.is_empty() || rel.len() >= 400 {
        return false;
    }
    !rel.split('/').any(|seg| {
        seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.bytes().any(|b| {
                b <= 0x1f || matches!(b, b'<' | b'>' | b':' | b'"' | b'\\' | b'|' | b'?' | b'*')
            })
    })
}

/// Checks lowercase 64-character hexadecimal SHA-256 string.
pub fn is_valid_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Resolves a validated relative path inside `home`, rejecting any escape attempt.
pub fn resolve_home_path(home: &Path, rel: &str) -> Result<PathBuf, UpdateError> {
    if !is_safe_rel_path(rel) {
        return Err(UpdateError::InvalidManifestPath(rel.to_string()));
    }
    let mut out = home.to_path_buf();
    for seg in rel.split('/') {
        out.push(seg);
    }
    if !out.starts_with(home) {
        return Err(UpdateError::InvalidManifestPath(rel.to_string()));
    }
    Ok(out)
}

/// Resolves the target path for a manifest file (`role:"exe"` maps to `gui_exe`).
pub fn resolve_target_path(
    home: &Path,
    gui_exe: Option<&Path>,
    file: &ManifestFile,
) -> Result<Option<PathBuf>, UpdateError> {
    if file.is_exe() {
        return Ok(gui_exe.map(Path::to_path_buf));
    }
    resolve_home_path(home, &file.path).map(Some)
}

/// Streams a file and returns its lowercase hex SHA-256 digest.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(bytes_to_lower_hex(&hasher.finalize()))
}

/// Computes lowercase hex SHA-256 of an in-memory byte slice.
pub fn sha256_bytes(data: &[u8]) -> String {
    bytes_to_lower_hex(&Sha256::digest(data))
}

fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
