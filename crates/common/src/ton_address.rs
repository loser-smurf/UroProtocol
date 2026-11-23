//! TON address text forms and base64 (TEP-0002, docs.ton.org "Address formats").
//!
//! - raw: `<workchain>:<64 hex>`;
//! - user-friendly: 36 bytes `flags | workchain:int8 | hash:32 | crc16` in base64url (48
//!   characters); flags `0x11` bounceable, `0x51` non-bounceable, `+0x80` testnet only;
//!   CRC16-CCITT (polynomial 0x1021, initial value 0, no reflection) over the first 34 bytes.
//!   Standard base64 is accepted on input, as the docs require.
//!
//! Parsing is strict: wrong length, unknown flags, a bad checksum or a non-canonical raw form
//! are errors.

use crate::field::{decode_hex, push_hex};
use crate::note::TonAddress;

/// Address parse errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// Not a raw or user-friendly address.
    Malformed,
    /// The user-friendly checksum does not match.
    BadChecksum,
    /// Workchain other than 0 or -1.
    UnsupportedWorkchain,
}

impl core::fmt::Display for AddressError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Malformed => "malformed address",
            Self::BadChecksum => "address checksum mismatch",
            Self::UnsupportedWorkchain => "workchain must be 0 or -1",
        })
    }
}

impl std::error::Error for AddressError {}

/// An address read from text, with the flags of its user-friendly form (if it had one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedAddress {
    /// The address.
    pub address: TonAddress,
    /// `Some(bounceable)` for a user-friendly form, `None` for raw.
    pub bounceable: Option<bool>,
    /// `Some(testnet_only)` for a user-friendly form, `None` for raw.
    pub testnet_only: Option<bool>,
}

/// CRC16-CCITT as used by TON addresses (poly 0x1021, init 0, no reflection, no final xor).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// Raw form `<workchain>:<64 lowercase hex>`.
pub fn to_raw(a: &TonAddress) -> String {
    let mut s = format!("{}:", a.workchain);
    push_hex(&mut s, &a.hash);
    s
}

/// User-friendly base64url form.
pub fn to_friendly(a: &TonAddress, bounceable: bool, testnet_only: bool) -> String {
    let mut b = [0u8; 36];
    b[0] = if bounceable { 0x11 } else { 0x51 } | if testnet_only { 0x80 } else { 0 };
    b[1] = a.workchain as u8;
    b[2..34].copy_from_slice(&a.hash);
    let crc = crc16(&b[..34]);
    b[34..].copy_from_slice(&crc.to_be_bytes());
    base64_encode(&b, true)
}

/// Parses a raw or user-friendly address. Workchain must be 0 or -1.
pub fn parse_address(s: &str) -> Result<ParsedAddress, AddressError> {
    if let Some((wc, hex)) = s.split_once(':') {
        let workchain = match wc {
            "0" => 0,
            "-1" => -1,
            _ => return Err(AddressError::UnsupportedWorkchain),
        };
        let mut hash = [0u8; 32];
        decode_hex(hex, &mut hash).map_err(|()| AddressError::Malformed)?;
        return Ok(ParsedAddress { address: TonAddress { workchain, hash }, bounceable: None, testnet_only: None });
    }
    if s.len() != 48 {
        return Err(AddressError::Malformed);
    }
    let b = base64_decode(s).ok_or(AddressError::Malformed)?;
    if b.len() != 36 {
        return Err(AddressError::Malformed);
    }
    if crc16(&b[..34]).to_be_bytes() != b[34..] {
        return Err(AddressError::BadChecksum);
    }
    let (bounceable, testnet_only) = match b[0] {
        0x11 => (true, false),
        0x51 => (false, false),
        0x91 => (true, true),
        0xd1 => (false, true),
        _ => return Err(AddressError::Malformed),
    };
    let workchain = match b[1] {
        0x00 => 0,
        0xff => -1,
        _ => return Err(AddressError::UnsupportedWorkchain),
    };
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&b[2..34]);
    Ok(ParsedAddress {
        address: TonAddress { workchain, hash },
        bounceable: Some(bounceable),
        testnet_only: Some(testnet_only),
    })
}

const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 with padding; `url_safe` uses `-` and `_` instead of `+` and `/`.
pub fn base64_encode(data: &[u8], url_safe: bool) -> String {
    let table = if url_safe { URL } else { STD };
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(table[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes standard or url-safe base64 (padding optional, both alphabets not mixed in one
/// input). Returns `None` on any invalid character, length or non-zero padding bits.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let trimmed = s.trim_end_matches('=');
    if s.len() - trimmed.len() > 2 || trimmed.len() % 4 == 1 {
        return None;
    }
    let url = trimmed.contains(['-', '_']);
    if url && trimmed.contains(['+', '/']) {
        return None;
    }
    let table = if url { URL } else { STD };
    let mut out = Vec::with_capacity(trimmed.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in trimmed.bytes() {
        let v = table.iter().position(|&t| t == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if acc != 0 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docs_example_addresses() {
        // docs.ton.org "Address formats": the same account in raw and user-friendly forms.
        let raw = "0:ca6e321c7cce9ecedf0a8ca2492ec8592494aa5fb5ce0387dff96ef6af982a3e";
        let a = parse_address(raw).unwrap().address;
        assert_eq!(to_raw(&a), raw);
        assert_eq!(to_friendly(&a, true, false), "EQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPrHF");
        assert_eq!(to_friendly(&a, false, false), "UQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPuwA");
        let p = parse_address("EQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPrHF").unwrap();
        assert_eq!(p.address, a);
        assert_eq!((p.bounceable, p.testnet_only), (Some(true), Some(false)));
        // Testnet forms start with k (bounceable) and 0 (non-bounceable).
        assert!(to_friendly(&a, true, true).starts_with("kQ"));
        assert!(to_friendly(&a, false, true).starts_with("0Q"));
        let t = parse_address(&to_friendly(&a, true, true)).unwrap();
        assert_eq!((t.address, t.testnet_only), (a, Some(true)));
    }

    #[test]
    fn tep2_masterchain_example() {
        // TEP-0002: a masterchain address in bounceable and non-bounceable forms.
        let b = parse_address("Ef_lZ1T4NCb2mwkme9h2rJfESCE0W34ma9lWp7-_uY3zXDvq").unwrap();
        let n = parse_address("Uf_lZ1T4NCb2mwkme9h2rJfESCE0W34ma9lWp7-_uY3zXGYv").unwrap();
        assert_eq!(b.address, n.address);
        assert_eq!(b.address.workchain, -1);
        assert_eq!(to_friendly(&b.address, true, false), "Ef_lZ1T4NCb2mwkme9h2rJfESCE0W34ma9lWp7-_uY3zXDvq");
    }

    #[test]
    fn rejects_bad_addresses() {
        let good = "EQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPrHF";
        // Flags are covered by the checksum.
        assert_eq!(parse_address(&good.replacen('E', "F", 1)).unwrap_err(), AddressError::BadChecksum);
        // Unknown flags with a valid checksum.
        let mut b = base64_decode(good).unwrap();
        b[0] = 0x12;
        let crc = crc16(&b[..34]).to_be_bytes();
        b[34..].copy_from_slice(&crc);
        assert_eq!(parse_address(&base64_encode(&b, true)).unwrap_err(), AddressError::Malformed);
        let mut typo = good.to_string();
        typo.replace_range(10..11, "x");
        assert_eq!(parse_address(&typo).unwrap_err(), AddressError::BadChecksum);
        assert_eq!(parse_address(&good[..47]).unwrap_err(), AddressError::Malformed);
        assert_eq!(parse_address("1:00").unwrap_err(), AddressError::UnsupportedWorkchain);
        assert_eq!(parse_address(&format!("0:{}", "AB".repeat(32))).unwrap_err(), AddressError::Malformed);
        assert_eq!(parse_address(&format!("0:{}", "ab".repeat(31))).unwrap_err(), AddressError::Malformed);
        assert_eq!(parse_address("").unwrap_err(), AddressError::Malformed);
    }

    #[test]
    fn base64_roundtrip_and_strictness() {
        for len in 0..40 {
            let data: Vec<u8> = (0..len as u8).map(|i| i.wrapping_mul(37).wrapping_add(250)).collect();
            for url in [false, true] {
                let e = base64_encode(&data, url);
                assert_eq!(base64_decode(&e).unwrap(), data);
            }
        }
        assert_eq!(base64_encode(b"Man", false), "TWFu");
        assert_eq!(base64_encode(b"Ma", false), "TWE=");
        assert_eq!(base64_encode(&[0xfb, 0xff], false), "+/8=");
        assert_eq!(base64_encode(&[0xfb, 0xff], true), "-_8=");
        assert_eq!(base64_decode("TWE").unwrap(), b"Ma"); // unpadded
        assert!(base64_decode("T").is_none());
        assert!(base64_decode("TWE*").is_none());
        assert!(base64_decode("+_8=").is_none()); // mixed alphabets
        assert!(base64_decode("TWF=").is_none()); // non-zero padding bits
    }
}
