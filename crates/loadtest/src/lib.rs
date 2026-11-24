//! Testnet mass test (owner's request, 2026-11-24): many W5 wallets each deposit into a pool and
//! withdraw through a relayer to one recipient, with timings per step. **TESTNET ONLY.** It
//! links every deposit to its withdrawal on purpose (one recipient, one run): never use it to
//! move real value or for anything private.

#![forbid(unsafe_code)]

pub mod w5;

use ed25519_dalek::SigningKey;
use zeroize::Zeroize;

/// Why a keys file was refused. Names a line, never its content.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyError(pub String);

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Parses a keys file: one ed25519 private key per line in hex, either the 32-byte seed (64
/// hex digits) or seed + public key (128 hex digits; the public key must match the seed).
/// Blank lines and lines starting with `#` are skipped. A key listed twice is refused.
pub fn parse_keys(text: &str) -> Result<Vec<SigningKey>, KeyError> {
    let mut keys: Vec<SigningKey> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |what: &str| KeyError(format!("keys file, line {}: {what}", i + 1));
        let hex = line.strip_prefix("0x").unwrap_or(line);
        if hex.len() != 64 && hex.len() != 128 {
            return Err(bad("expected 64 or 128 hex digits"));
        }
        let mut bytes = decode_hex(hex).ok_or_else(|| bad("not hex"))?;
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&bytes[..32]);
        let key = SigningKey::from_bytes(&seed);
        seed.zeroize();
        let mismatch = bytes.len() == 64 && bytes[32..] != key.verifying_key().to_bytes();
        bytes.zeroize();
        if mismatch {
            return Err(bad("the second half is not the public key of the first"));
        }
        if keys.iter().any(|k| k.verifying_key() == key.verifying_key()) {
            return Err(bad("this key is listed twice"));
        }
        keys.push(key);
    }
    if keys.is_empty() {
        return Err(KeyError("keys file: no keys".into()));
    }
    Ok(keys)
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    // Only hex digits: `from_str_radix` alone would also take a sign ("+1").
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) || s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}
