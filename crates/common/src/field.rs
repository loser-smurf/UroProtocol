//! Canonical encoding of BLS12-381 scalar field elements.
//!
//! Every field element crossing a boundary (JSON vectors, binary fixtures, contract
//! messages) is a 32-byte big-endian integer in `[0, r)`. Decoding rejects values
//! `>= r` instead of reducing them, so each element has exactly one encoding.

use ark_bls12_381::Fr;
use ark_ff::{BigInt, BigInteger, PrimeField};

/// Error for a malformed or non-canonical field element encoding.
/// Carries no input data, so it is safe to show even when the input was secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldError {
    /// Wrong length, missing `0x`, or a character outside `[0-9a-f]`.
    Malformed,
    /// The integer is `>= r`.
    NotCanonical,
}

impl core::fmt::Display for FieldError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed field element encoding"),
            Self::NotCanonical => f.write_str("field element is not reduced (>= r)"),
        }
    }
}

impl std::error::Error for FieldError {}

/// 32-byte big-endian encoding.
pub fn to_be_bytes(x: &Fr) -> [u8; 32] {
    let bytes = x.into_bigint().to_bytes_be();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    out
}

/// Decodes a 32-byte big-endian integer; rejects values `>= r`.
pub fn from_be_bytes(bytes: &[u8; 32]) -> Result<Fr, FieldError> {
    let mut limbs = [0u64; 4];
    for (i, limb) in limbs.iter_mut().enumerate() {
        let start = 32 - 8 * (i + 1);
        let mut chunk = [0u8; 8];
        chunk.copy_from_slice(&bytes[start..start + 8]);
        *limb = u64::from_be_bytes(chunk);
    }
    Fr::from_bigint(BigInt::new(limbs)).ok_or(FieldError::NotCanonical)
}

/// `0x` followed by exactly 64 lowercase hex digits.
pub fn to_hex(x: &Fr) -> String {
    let mut s = String::with_capacity(66);
    s.push_str("0x");
    push_hex(&mut s, &to_be_bytes(x));
    s
}

/// Strict inverse of [`to_hex`]: `0x` + 64 lowercase hex digits, value `< r`.
pub fn from_hex(s: &str) -> Result<Fr, FieldError> {
    let digits = s.strip_prefix("0x").ok_or(FieldError::Malformed)?;
    let mut bytes = [0u8; 32];
    decode_hex(digits, &mut bytes).map_err(|()| FieldError::Malformed)?;
    from_be_bytes(&bytes)
}

/// Appends lowercase hex of `bytes` to `out`.
pub(crate) fn push_hex(out: &mut String, bytes: &[u8]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 0x0f)] as char);
    }
}

/// Decodes exactly `out.len()` bytes of lowercase hex. Uppercase is rejected so that
/// every value has a single textual form.
pub(crate) fn decode_hex(s: &str, out: &mut [u8]) -> Result<(), ()> {
    let s = s.as_bytes();
    if s.len() != out.len() * 2 {
        return Err(());
    }
    fn nibble(c: u8) -> Result<u8, ()> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            _ => Err(()),
        }
    }
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = (nibble(s[2 * i])? << 4) | nibble(s[2 * i + 1])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// r for BLS12-381, as published by the Poseidon reference implementation.
    const R_HEX: &str = "0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";

    fn r_bytes() -> [u8; 32] {
        let mut b = [0u8; 32];
        decode_hex(&R_HEX[2..], &mut b).unwrap();
        b
    }

    #[test]
    fn modulus_matches_reference() {
        assert_eq!(
            Fr::MODULUS.to_bytes_be(),
            r_bytes().to_vec(),
            "arkworks Fr modulus differs from the reference prime"
        );
    }

    #[test]
    fn boundaries() {
        let r = r_bytes();
        assert_eq!(from_be_bytes(&r), Err(FieldError::NotCanonical));
        assert_eq!(from_hex(R_HEX), Err(FieldError::NotCanonical));

        let mut r_minus_1 = r;
        r_minus_1[31] -= 1; // r ends in 0x01
        assert_eq!(from_be_bytes(&r_minus_1).unwrap(), -Fr::from(1u64));

        let mut r_plus_1 = r;
        r_plus_1[31] += 1;
        assert_eq!(from_be_bytes(&r_plus_1), Err(FieldError::NotCanonical));

        assert_eq!(from_be_bytes(&[0xff; 32]), Err(FieldError::NotCanonical));
        assert_eq!(from_be_bytes(&[0; 32]).unwrap(), Fr::from(0u64));
    }

    #[test]
    fn hex_rejects_malformed() {
        let ok = to_hex(&Fr::from(5u64));
        assert_eq!(from_hex(&ok).unwrap(), Fr::from(5u64));
        for bad in [
            "",
            "0x",
            &ok[2..],                  // no prefix
            &ok[..65],                 // too short
            &format!("{ok}0"),         // too long
            &ok.replace("0x", "0X"),   // wrong prefix
            &ok.replacen('0', "A", 3), // uppercase digit
            &ok.replacen('0', "g", 3), // not hex
            &format!(" {}", &ok[1..]), // whitespace
        ] {
            assert_eq!(from_hex(bad), Err(FieldError::Malformed), "{bad:?}");
        }
    }

    proptest! {
        #[test]
        fn roundtrip(bytes in any::<[u8; 32]>()) {
            let x = Fr::from_be_bytes_mod_order(&bytes);
            prop_assert_eq!(from_be_bytes(&to_be_bytes(&x)).unwrap(), x);
            prop_assert_eq!(from_hex(&to_hex(&x)).unwrap(), x);
        }

        /// Decoding is the identity on canonical inputs and rejects everything else,
        /// i.e. it never silently reduces mod r.
        #[test]
        fn decode_is_injective(bytes in any::<[u8; 32]>()) {
            match from_be_bytes(&bytes) {
                Ok(x) => prop_assert_eq!(to_be_bytes(&x), bytes),
                Err(e) => {
                    prop_assert_eq!(e, FieldError::NotCanonical);
                    prop_assert!(bytes >= r_bytes());
                }
            }
        }
    }
}
