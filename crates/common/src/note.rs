//! Deposit notes.
//!
//! A note is `(nullifier, secret)`: two independent 31-byte values from the OS CSPRNG.
//! 31 bytes (248 bits) are always `< r`, so `bytes -> Fr` (big-endian) is injective and
//! needs no reduction or rejection sampling.
//!
//! Text form (proposal, pending approval in spec.md):
//!
//! ```text
//! uro:v1:<network>:<workchain>:<pool hash, 64 hex>:<denomination, nanoton>:<nullifier ‖ secret, 124 hex>
//! ```
//!
//! It contains only what a withdrawal needs: version, network, pool, denomination and the
//! secret material. No deposit tx hash, depositor address or timestamp. All hex is
//! lowercase and numbers have no leading zeros, so each note has one canonical string.

use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use zeroize::{Zeroize, Zeroizing};

use crate::field::{decode_hex, push_hex};
use crate::poseidon;

/// Length of `nullifier` and of `secret` in bytes.
pub const SECRET_LEN: usize = 31;

const PREFIX: &str = "uro";
const VERSION: &str = "v1";

/// Largest TON coin amount (`VarUInteger 16` holds up to `2^120 - 1`).
pub const MAX_COINS: u128 = (1u128 << 120) - 1;

/// Note errors. They never contain note contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteError {
    /// The OS random source failed.
    Rng,
    /// The random source returned an all-zero value; treated as a broken RNG.
    DegenerateRandomness,
    /// The note string is malformed (wrong prefix, version, field count or encoding).
    Malformed,
    /// Unknown network name.
    UnknownNetwork,
    /// Workchain is not 0 or -1.
    UnsupportedWorkchain,
    /// Denomination is 0, has leading zeros, or exceeds [`MAX_COINS`].
    InvalidDenomination,
}

impl core::fmt::Display for NoteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Rng => "random number generator failed",
            Self::DegenerateRandomness => "random number generator returned zeros",
            Self::Malformed => "malformed note",
            Self::UnknownNetwork => "unknown network in note",
            Self::UnsupportedWorkchain => "unsupported workchain in note",
            Self::InvalidDenomination => "invalid denomination in note",
        })
    }
}

impl std::error::Error for NoteError {}

/// Secret part of a deposit. Zeroized on drop; `Debug` does not print the contents.
/// Deliberately not `Clone` or `Copy`, to keep the number of copies in memory small.
pub struct Note {
    nullifier: [u8; SECRET_LEN],
    secret: [u8; SECRET_LEN],
}

impl Note {
    /// Fresh note from the OS CSPRNG (`getrandom`; `crypto.getRandomValues` in browsers).
    pub fn generate() -> Result<Self, NoteError> {
        let mut note = Note { nullifier: [0; SECRET_LEN], secret: [0; SECRET_LEN] };
        getrandom::fill(&mut note.nullifier).map_err(|_| NoteError::Rng)?;
        getrandom::fill(&mut note.secret).map_err(|_| NoteError::Rng)?;
        note.check_not_degenerate()?;
        Ok(note)
    }

    /// Builds a note from existing bytes (parsing, tests). Rejects all-zero values.
    pub fn from_bytes(nullifier: [u8; SECRET_LEN], secret: [u8; SECRET_LEN]) -> Result<Self, NoteError> {
        let note = Note { nullifier, secret };
        note.check_not_degenerate()?;
        Ok(note)
    }

    fn check_not_degenerate(&self) -> Result<(), NoteError> {
        // Probability 2^-248 each for a working RNG; a zero value means a broken source.
        if self.nullifier == [0; SECRET_LEN] || self.secret == [0; SECRET_LEN] {
            return Err(NoteError::DegenerateRandomness);
        }
        Ok(())
    }

    /// Nullifier as a field element (big-endian, always `< 2^248 < r`).
    pub fn nullifier(&self) -> Fr {
        Fr::from_be_bytes_mod_order(&self.nullifier)
    }

    /// Secret as a field element (big-endian, always `< 2^248 < r`).
    pub fn secret(&self) -> Fr {
        Fr::from_be_bytes_mod_order(&self.secret)
    }

    /// `commitment = H_1(nullifier, secret)`: the leaf inserted on deposit.
    pub fn commitment(&self) -> Fr {
        poseidon::commitment(self.nullifier(), self.secret())
    }

    /// `nullifierHash = H_2(nullifier, 0)`: published on withdrawal.
    pub fn nullifier_hash(&self) -> Fr {
        poseidon::nullifier_hash(self.nullifier())
    }

    /// Constant-time comparison of secret material (tests and duplicate checks).
    pub fn ct_eq(&self, other: &Note) -> bool {
        let mut diff = 0u8;
        for (a, b) in self.nullifier.iter().zip(&other.nullifier) {
            diff |= a ^ b;
        }
        for (a, b) in self.secret.iter().zip(&other.secret) {
            diff |= a ^ b;
        }
        diff == 0
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        self.nullifier.zeroize();
        self.secret.zeroize();
    }
}

impl core::fmt::Debug for Note {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Note(<redacted>)")
    }
}

/// TON network the pool lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Global id -239.
    Mainnet,
    /// Global id -3.
    Testnet,
}

impl Network {
    fn as_str(self) -> &'static str {
        match self {
            Network::Mainnet => "mainnet",
            Network::Testnet => "testnet",
        }
    }

    fn parse(s: &str) -> Result<Self, NoteError> {
        match s {
            "mainnet" => Ok(Network::Mainnet),
            "testnet" => Ok(Network::Testnet),
            _ => Err(NoteError::UnknownNetwork),
        }
    }

    /// TON global id.
    pub fn global_id(self) -> i32 {
        match self {
            Network::Mainnet => -239,
            Network::Testnet => -3,
        }
    }
}

/// Raw TON address of the pool contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolAddress {
    /// 0 (basechain) or -1 (masterchain).
    pub workchain: i8,
    /// Account id.
    pub hash: [u8; 32],
}

/// A note together with the pool it belongs to: the full content of a note string.
#[derive(Debug)]
pub struct NoteEnvelope {
    /// Network of the pool.
    pub network: Network,
    /// Pool contract address.
    pub pool: PoolAddress,
    /// Pool denomination in nanoton.
    pub denomination: u128,
    /// Secret material.
    pub note: Note,
}

impl NoteEnvelope {
    /// Canonical text form. The returned buffer is zeroized on drop.
    pub fn to_note_string(&self) -> Zeroizing<String> {
        let mut s = Zeroizing::new(String::with_capacity(256));
        s.push_str(PREFIX);
        s.push(':');
        s.push_str(VERSION);
        s.push(':');
        s.push_str(self.network.as_str());
        s.push(':');
        s.push_str(&self.pool.workchain.to_string());
        s.push(':');
        push_hex(&mut s, &self.pool.hash);
        s.push(':');
        s.push_str(&self.denomination.to_string());
        s.push(':');
        push_hex(&mut s, &self.note.nullifier);
        push_hex(&mut s, &self.note.secret);
        s
    }

    /// Strict parser: accepts exactly the strings produced by [`Self::to_note_string`].
    pub fn parse(input: &str) -> Result<Self, NoteError> {
        let mut parts = input.split(':');
        let mut next = || parts.next().ok_or(NoteError::Malformed);
        let (prefix, version, network, workchain, pool, denomination, secrets) =
            (next()?, next()?, next()?, next()?, next()?, next()?, next()?);
        if parts.next().is_some() || prefix != PREFIX || version != VERSION {
            return Err(NoteError::Malformed);
        }

        let network = Network::parse(network)?;
        let workchain = match workchain {
            "0" => 0,
            "-1" => -1,
            _ => return Err(NoteError::UnsupportedWorkchain),
        };
        let mut hash = [0u8; 32];
        decode_hex(pool, &mut hash).map_err(|()| NoteError::Malformed)?;
        let denomination = parse_coins(denomination)?;

        let mut raw = Zeroizing::new([0u8; 2 * SECRET_LEN]);
        decode_hex(secrets, raw.as_mut()).map_err(|()| NoteError::Malformed)?;
        let mut nullifier = [0u8; SECRET_LEN];
        let mut secret = [0u8; SECRET_LEN];
        nullifier.copy_from_slice(&raw[..SECRET_LEN]);
        secret.copy_from_slice(&raw[SECRET_LEN..]);
        let note = Note::from_bytes(nullifier, secret);
        nullifier.zeroize();
        secret.zeroize();

        Ok(NoteEnvelope { network, pool: PoolAddress { workchain, hash }, denomination, note: note? })
    }
}

/// Decimal nanoton amount: digits only, no leading zeros, `1..=MAX_COINS`.
fn parse_coins(s: &str) -> Result<u128, NoteError> {
    let bytes = s.as_bytes();
    let canonical = !bytes.is_empty() && bytes.len() <= 39 && bytes.iter().all(u8::is_ascii_digit) && bytes[0] != b'0';
    if !canonical {
        return Err(NoteError::InvalidDenomination);
    }
    match s.parse::<u128>() {
        Ok(v) if v <= MAX_COINS => Ok(v),
        _ => Err(NoteError::InvalidDenomination),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_ff::Field;
    use proptest::prelude::*;

    /// FAKE test values, never used for funds.
    fn fake_note() -> Note {
        let mut n = [0x11u8; SECRET_LEN];
        n[0] = 0xfa;
        let mut s = [0x22u8; SECRET_LEN];
        s[0] = 0xfe;
        Note::from_bytes(n, s).unwrap()
    }

    fn fake_envelope() -> NoteEnvelope {
        NoteEnvelope {
            network: Network::Testnet,
            pool: PoolAddress { workchain: 0, hash: [0xab; 32] },
            denomination: 1_000_000_000,
            note: fake_note(),
        }
    }

    #[test]
    fn generate_gives_distinct_notes() {
        let a = Note::generate().unwrap();
        let b = Note::generate().unwrap();
        assert!(!a.ct_eq(&b));
        assert_ne!(a.nullifier(), a.secret());
        assert_ne!(a.commitment(), b.commitment());
        assert_ne!(a.nullifier_hash(), b.nullifier_hash());
    }

    #[test]
    fn rejects_zero_values() {
        assert_eq!(Note::from_bytes([0; SECRET_LEN], [1; SECRET_LEN]).unwrap_err(), NoteError::DegenerateRandomness);
        assert_eq!(Note::from_bytes([1; SECRET_LEN], [0; SECRET_LEN]).unwrap_err(), NoteError::DegenerateRandomness);
    }

    #[test]
    fn max_bytes_fit_in_field() {
        let n = Note::from_bytes([0xff; SECRET_LEN], [0xff; SECRET_LEN]).unwrap();
        // 2^248 - 1, not reduced.
        let expected = Fr::from(2u64).pow([248]) - Fr::from(1u64);
        assert_eq!(n.nullifier(), expected);
        assert_eq!(crate::field::to_be_bytes(&n.secret())[1..], [0xff; SECRET_LEN]);
    }

    #[test]
    fn debug_hides_secrets() {
        let env = fake_envelope();
        let dbg = format!("{env:?}");
        assert!(dbg.contains("Note(<redacted>)"));
        assert!(!dbg.contains("fa1111"), "{dbg}");
        assert!(!dbg.contains("250, 17"), "{dbg}");
    }

    #[test]
    fn known_string() {
        let s = fake_envelope().to_note_string();
        let expected =
            format!("uro:v1:testnet:0:{}:1000000000:fa{}fe{}", "ab".repeat(32), "11".repeat(30), "22".repeat(30));
        assert_eq!(s.as_str(), expected);
        let back = NoteEnvelope::parse(&s).unwrap();
        assert!(back.note.ct_eq(&fake_note()));
        assert_eq!(back.network, Network::Testnet);
        assert_eq!(back.denomination, 1_000_000_000);
        assert_eq!(back.pool, PoolAddress { workchain: 0, hash: [0xab; 32] });
    }

    #[test]
    fn rejects_malformed() {
        let good = fake_envelope().to_note_string().to_string();
        let parts: Vec<&str> = good.split(':').collect();
        let with = |i: usize, v: &str| {
            let mut p = parts.clone();
            p[i] = v;
            p.join(":")
        };
        let cases: Vec<(String, NoteError)> = vec![
            (String::new(), NoteError::Malformed),
            (good[..good.len() - 1].to_string(), NoteError::Malformed),
            (format!("{good}0"), NoteError::Malformed),
            (format!("{good}:"), NoteError::Malformed),
            (good.to_uppercase(), NoteError::Malformed),
            (with(0, "URO"), NoteError::Malformed),
            (with(1, "v2"), NoteError::Malformed),
            (with(2, "Testnet"), NoteError::UnknownNetwork),
            (with(2, "devnet"), NoteError::UnknownNetwork),
            (with(3, "1"), NoteError::UnsupportedWorkchain),
            (with(3, "+0"), NoteError::UnsupportedWorkchain),
            (with(3, "-0"), NoteError::UnsupportedWorkchain),
            (with(4, &"AB".repeat(32)), NoteError::Malformed),
            (with(5, "0"), NoteError::InvalidDenomination),
            (with(5, "01"), NoteError::InvalidDenomination),
            (with(5, "+1"), NoteError::InvalidDenomination),
            (with(5, "1e9"), NoteError::InvalidDenomination),
            (with(5, &(MAX_COINS + 1).to_string()), NoteError::InvalidDenomination),
            (with(5, &u128::MAX.to_string()), NoteError::InvalidDenomination),
            (with(6, &"00".repeat(62)), NoteError::DegenerateRandomness),
            (with(6, &format!("{}{}", "00".repeat(31), "01".repeat(31))), NoteError::DegenerateRandomness),
        ];
        for (input, err) in cases {
            assert_eq!(NoteEnvelope::parse(&input).unwrap_err(), err, "{input}");
        }
        assert_eq!(NoteEnvelope::parse(&with(5, &MAX_COINS.to_string())).unwrap().denomination, MAX_COINS);
        assert_eq!(NoteEnvelope::parse(&with(3, "-1")).unwrap().pool.workchain, -1);
    }

    proptest! {
        #[test]
        fn roundtrip(
            n in any::<[u8; SECRET_LEN]>(),
            s in any::<[u8; SECRET_LEN]>(),
            mainnet in any::<bool>(),
            master in any::<bool>(),
            hash in any::<[u8; 32]>(),
            denomination in 1..=MAX_COINS,
        ) {
            prop_assume!(n != [0; SECRET_LEN] && s != [0; SECRET_LEN]);
            let env = NoteEnvelope {
                network: if mainnet { Network::Mainnet } else { Network::Testnet },
                pool: PoolAddress { workchain: if master { -1 } else { 0 }, hash },
                denomination,
                note: Note::from_bytes(n, s).unwrap(),
            };
            let text = env.to_note_string();
            let back = NoteEnvelope::parse(&text).unwrap();
            prop_assert!(back.note.ct_eq(&env.note));
            prop_assert_eq!(back.network, env.network);
            prop_assert_eq!(back.pool, env.pool);
            prop_assert_eq!(back.denomination, env.denomination);
            // Canonical: re-encoding gives the same string.
            let again = back.to_note_string();
            prop_assert_eq!(again.as_str(), text.as_str());
        }

        /// The parser never panics, and anything it accepts re-encodes to the same input.
        #[test]
        fn parse_arbitrary(input in ".{0,300}") {
            if let Ok(env) = NoteEnvelope::parse(&input) {
                let again = env.to_note_string();
                prop_assert_eq!(again.as_str(), input.as_str());
            }
        }

        /// Single-character edits of a valid note are either rejected or give a
        /// different note (never silently the same one under another spelling).
        #[test]
        fn single_edit_is_canonical(pos in 0usize..256, c in proptest::char::range(' ', '~')) {
            let good = fake_envelope().to_note_string().to_string();
            let pos = pos % good.len();
            let mut edited: Vec<char> = good.chars().collect();
            prop_assume!(edited[pos] != c);
            edited[pos] = c;
            let edited: String = edited.into_iter().collect();
            if let Ok(env) = NoteEnvelope::parse(&edited) {
                let again = env.to_note_string();
                prop_assert_eq!(again.as_str(), edited.as_str());
            }
        }
    }
}
