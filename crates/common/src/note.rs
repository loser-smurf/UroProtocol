//! Deposit notes.
//!
//! A note is `(nullifier, secret)`: two independent 31-byte values from the OS CSPRNG.
//! 31 bytes (248 bits) are always `< r`, so `bytes -> Fr` (big-endian) is injective and
//! needs no reduction or rejection sampling.
//!
//! Text form (spec §1a, step 9.1):
//!
//! ```text
//! tonpool-v1-<network>-<workchain>:<pool hash, 64 hex>-<denomination, nanoton>-<hex>
//! hex = nullifier (31 B) ‖ secret (31 B) ‖ checksum (4 B), 132 lowercase hex
//! checksum = SHA-256(everything before <hex> ‖ nullifier ‖ secret)[0..4]
//! ```
//!
//! It contains only what a withdrawal needs: version, network, pool, denomination and the
//! secret material. No deposit tx hash, depositor address or timestamp. All hex is
//! lowercase and numbers have no leading zeros, so each note has one canonical string. The
//! checksum catches a damaged note (typo, truncation) before it is used: without it, most
//! damaged notes would parse as a different, valid note.

use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::field::{decode_hex, push_hex};
use crate::poseidon;

/// Length of `nullifier` and of `secret` in bytes.
pub const SECRET_LEN: usize = 31;

const PREFIX: &str = "tonpool";
const VERSION: &str = "v1";
/// Bytes of the checksum at the end of the hex part.
const CHECKSUM_LEN: usize = 4;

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
    /// The checksum does not match: the note is damaged.
    BadChecksum,
    /// The note is for another network than the one in use.
    WrongNetwork,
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
            Self::BadChecksum => "note checksum mismatch: the note is damaged",
            Self::WrongNetwork => "note is for another network",
        })
    }
}

impl std::error::Error for NoteError {}

/// A commitment equal to the empty leaf ([`crate::merkle::ZERO_LEAF`] = 0) would be accepted by
/// the pool but could never be told apart from an empty slot (open question 32). Reachable only
/// with a Poseidon preimage of 0, so a note that hashes to it is refused as broken randomness.
pub fn check_commitment(commitment: &Fr) -> Result<(), NoteError> {
    if *commitment == crate::merkle::ZERO_LEAF {
        return Err(NoteError::DegenerateRandomness);
    }
    Ok(())
}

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
        check_commitment(&self.commitment())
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
    /// `"mainnet"` or `"testnet"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Network::Mainnet => "mainnet",
            Network::Testnet => "testnet",
        }
    }

    /// Exactly `"mainnet"` or `"testnet"`; anything else is refused.
    pub fn parse(s: &str) -> Result<Self, NoteError> {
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

/// Raw TON address (`workchain:account_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TonAddress {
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
    pub pool: TonAddress,
    /// Pool denomination in nanoton.
    pub denomination: u128,
    /// Secret material.
    pub note: Note,
}

impl NoteEnvelope {
    /// Everything before the hex part, ending with `-`.
    fn header(&self) -> String {
        let mut s = String::with_capacity(128);
        s.push_str(PREFIX);
        s.push('-');
        s.push_str(VERSION);
        s.push('-');
        s.push_str(self.network.as_str());
        s.push('-');
        s.push_str(&self.pool.workchain.to_string());
        s.push(':');
        push_hex(&mut s, &self.pool.hash);
        s.push('-');
        s.push_str(&self.denomination.to_string());
        s.push('-');
        s
    }

    /// Canonical text form. The returned buffer is zeroized on drop. Only basechain pools are
    /// encodable: `-1` would contain the field separator (pools live in the basechain).
    pub fn to_note_string(&self) -> Result<Zeroizing<String>, NoteError> {
        if self.pool.workchain != 0 {
            return Err(NoteError::UnsupportedWorkchain);
        }
        let header = self.header();
        let mut s = Zeroizing::new(String::with_capacity(header.len() + 2 * (2 * SECRET_LEN + CHECKSUM_LEN)));
        s.push_str(&header);
        push_hex(&mut s, &self.note.nullifier);
        push_hex(&mut s, &self.note.secret);
        push_hex(&mut s, &checksum(&header, &self.note.nullifier, &self.note.secret));
        Ok(s)
    }

    /// Strict parser: accepts exactly the strings produced by [`Self::to_note_string`].
    /// Checks the format and version, then the checksum.
    pub fn parse(input: &str) -> Result<Self, NoteError> {
        let mut parts = input.split('-');
        let mut next = || parts.next().ok_or(NoteError::Malformed);
        let (prefix, version, network, pool, denomination, secrets) =
            (next()?, next()?, next()?, next()?, next()?, next()?);
        if parts.next().is_some() || prefix != PREFIX || version != VERSION {
            return Err(NoteError::Malformed);
        }

        let network = Network::parse(network)?;
        let (workchain, pool_hash) = pool.split_once(':').ok_or(NoteError::Malformed)?;
        if workchain != "0" {
            return Err(NoteError::UnsupportedWorkchain);
        }
        let workchain = 0;
        let mut hash = [0u8; 32];
        decode_hex(pool_hash, &mut hash).map_err(|()| NoteError::Malformed)?;
        let denomination = parse_coins(denomination)?;

        let mut raw = Zeroizing::new([0u8; 2 * SECRET_LEN + CHECKSUM_LEN]);
        decode_hex(secrets, raw.as_mut()).map_err(|()| NoteError::Malformed)?;
        let mut nullifier = Zeroizing::new([0u8; SECRET_LEN]);
        let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
        nullifier.copy_from_slice(&raw[..SECRET_LEN]);
        secret.copy_from_slice(&raw[SECRET_LEN..2 * SECRET_LEN]);
        let header_len = input.len() - secrets.len();
        let expected = checksum(&input[..header_len], &nullifier, &secret);
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(&raw[2 * SECRET_LEN..]) {
            diff |= a ^ b;
        }
        if diff != 0 {
            return Err(NoteError::BadChecksum);
        }
        let note = Note::from_bytes(*nullifier, *secret)?;
        Ok(NoteEnvelope { network, pool: TonAddress { workchain, hash }, denomination, note })
    }

    /// [`Self::parse`], then rejects a note for another network than `expected`.
    pub fn parse_for(input: &str, expected: Network) -> Result<Self, NoteError> {
        let env = Self::parse(input)?;
        if env.network != expected {
            return Err(NoteError::WrongNetwork);
        }
        Ok(env)
    }
}

/// First [`CHECKSUM_LEN`] bytes of `SHA-256(header ‖ nullifier ‖ secret)`.
fn checksum(header: &str, nullifier: &[u8; SECRET_LEN], secret: &[u8; SECRET_LEN]) -> [u8; CHECKSUM_LEN] {
    let mut h = Sha256::new();
    h.update(header.as_bytes());
    h.update(nullifier);
    h.update(secret);
    let digest = h.finalize();
    let mut out = [0u8; CHECKSUM_LEN];
    out.copy_from_slice(&digest[..CHECKSUM_LEN]);
    out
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

    #[test]
    fn commitment_equal_to_the_empty_leaf_is_refused() {
        // Question 32: the pool would insert 0 as a leaf indistinguishable from an empty one.
        assert_eq!(check_commitment(&crate::merkle::ZERO_LEAF), Err(NoteError::DegenerateRandomness));
        assert_eq!(check_commitment(&Fr::from(1u64)), Ok(()));
        assert_eq!(check_commitment(&fake_note().commitment()), Ok(()));
    }

    fn fake_envelope() -> NoteEnvelope {
        NoteEnvelope {
            network: Network::Testnet,
            pool: TonAddress { workchain: 0, hash: [0xab; 32] },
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

    /// Recomputes the checksum of `s` after an edit to its header or secrets, so a test can
    /// reach the checks behind it.
    fn reseal(s: &str) -> String {
        let (header, hex) = s.rsplit_once('-').unwrap();
        let header = format!("{header}-");
        let mut raw = [0u8; 2 * SECRET_LEN];
        if hex.len() < 4 * SECRET_LEN || decode_hex(&hex[..4 * SECRET_LEN], &mut raw).is_err() {
            return s.to_string();
        }
        let n: [u8; SECRET_LEN] = raw[..SECRET_LEN].try_into().unwrap();
        let sec: [u8; SECRET_LEN] = raw[SECRET_LEN..].try_into().unwrap();
        let mut out = format!("{header}{}", &hex[..4 * SECRET_LEN]);
        push_hex(&mut out, &checksum(&header, &n, &sec));
        out
    }

    #[test]
    fn known_string() {
        let s = fake_envelope().to_note_string().unwrap();
        let header = format!("tonpool-v1-testnet-0:{}-1000000000-", "ab".repeat(32));
        let mut n = [0x11u8; SECRET_LEN];
        n[0] = 0xfa;
        let mut sec = [0x22u8; SECRET_LEN];
        sec[0] = 0xfe;
        let mut sum = String::new();
        push_hex(&mut sum, &checksum(&header, &n, &sec));
        let expected = format!("{header}fa{}fe{}{sum}", "11".repeat(30), "22".repeat(30));
        assert_eq!(s.as_str(), expected);
        assert_eq!(s.len(), header.len() + 132);
        let back = NoteEnvelope::parse(&s).unwrap();
        assert!(back.note.ct_eq(&fake_note()));
        assert_eq!(back.network, Network::Testnet);
        assert_eq!(back.denomination, 1_000_000_000);
        assert_eq!(back.pool, TonAddress { workchain: 0, hash: [0xab; 32] });
    }

    #[test]
    fn rejects_malformed() {
        let good = fake_envelope().to_note_string().unwrap().to_string();
        let parts: Vec<&str> = good.split('-').collect();
        // Replace field `i` and recompute the checksum, so the field's own check is reached.
        let with = |i: usize, v: &str| {
            let mut p = parts.clone();
            p[i] = v;
            reseal(&p.join("-"))
        };
        let pool_hash = &parts[3][2..];
        let cases: Vec<(String, NoteError)> = vec![
            (String::new(), NoteError::Malformed),
            (good[..good.len() - 1].to_string(), NoteError::Malformed),
            (format!("{good}0"), NoteError::Malformed),
            (format!("{good}-"), NoteError::Malformed),
            (good.to_uppercase(), NoteError::Malformed),
            (good.replacen('-', ":", 1), NoteError::Malformed),
            (with(0, "uro"), NoteError::Malformed),
            (with(0, "TONPOOL"), NoteError::Malformed),
            (with(1, "v2"), NoteError::Malformed),
            (with(1, "v0"), NoteError::Malformed),
            (with(2, "Testnet"), NoteError::UnknownNetwork),
            (with(2, "devnet"), NoteError::UnknownNetwork),
            (with(3, &format!("1:{pool_hash}")), NoteError::UnsupportedWorkchain),
            (with(3, &format!("+0:{pool_hash}")), NoteError::UnsupportedWorkchain),
            (with(3, &format!("-0:{pool_hash}")), NoteError::Malformed), // splits into more fields
            (with(3, pool_hash), NoteError::Malformed),
            (with(3, &format!("0:{}", "AB".repeat(32))), NoteError::Malformed),
            (with(3, &format!("0:{}", "ab".repeat(31))), NoteError::Malformed),
            (with(4, "0"), NoteError::InvalidDenomination),
            (with(4, "01"), NoteError::InvalidDenomination),
            (with(4, "+1"), NoteError::InvalidDenomination),
            (with(4, "1e9"), NoteError::InvalidDenomination),
            (with(4, &(MAX_COINS + 1).to_string()), NoteError::InvalidDenomination),
            (with(4, &u128::MAX.to_string()), NoteError::InvalidDenomination),
            (
                reseal(&format!("{}-{}{}", parts[..5].join("-"), "00".repeat(62), "00".repeat(4))),
                NoteError::DegenerateRandomness,
            ),
            (
                reseal(&format!("{}-{}{}{}", parts[..5].join("-"), "00".repeat(31), "01".repeat(31), "00".repeat(4))),
                NoteError::DegenerateRandomness,
            ),
        ];
        for (input, err) in cases {
            assert_eq!(NoteEnvelope::parse(&input).unwrap_err(), err, "{input}");
        }
        assert_eq!(NoteEnvelope::parse(&with(4, &MAX_COINS.to_string())).unwrap().denomination, MAX_COINS);
        assert_eq!(NoteEnvelope::parse(&with(3, &format!("-1:{pool_hash}"))).unwrap_err(), NoteError::Malformed);
    }

    #[test]
    fn masterchain_pool_is_not_encodable() {
        let mut env = fake_envelope();
        env.pool.workchain = -1;
        // `-1` would contain the separator: a masterchain pool is not encodable (spec §1a).
        assert_eq!(env.to_note_string().unwrap_err(), NoteError::UnsupportedWorkchain);
    }

    #[test]
    fn damaged_notes_are_rejected_by_the_checksum() {
        let good = fake_envelope().to_note_string().unwrap().to_string();
        let bytes = good.as_bytes();
        let hex_start = good.rfind('-').unwrap() + 1;
        let mut rejected = 0;
        // Every single hex digit of the secrets and checksum changed to every other hex digit.
        for pos in hex_start..good.len() {
            for c in b"0123456789abcdef" {
                if *c == bytes[pos] {
                    continue;
                }
                let mut edited = bytes.to_vec();
                edited[pos] = *c;
                let edited = String::from_utf8(edited).unwrap();
                assert_eq!(NoteEnvelope::parse(&edited).unwrap_err(), NoteError::BadChecksum, "{pos}");
                rejected += 1;
            }
        }
        assert_eq!(rejected, 132 * 15);
        // Header edits that stay well-formed are caught too: the checksum covers the header.
        for (from, to) in [("testnet", "mainnet"), ("1000000000", "2000000000"), ("abab", "abac")] {
            let edited = good.replacen(from, to, 1);
            assert_eq!(NoteEnvelope::parse(&edited).unwrap_err(), NoteError::BadChecksum, "{to}");
        }
        // Two swapped adjacent secret digits.
        let mut swapped = bytes.to_vec();
        swapped.swap(hex_start, hex_start + 1);
        assert_eq!(NoteEnvelope::parse(&String::from_utf8(swapped).unwrap()).unwrap_err(), NoteError::BadChecksum);
    }

    #[test]
    fn wrong_network_is_rejected() {
        let testnet = fake_envelope().to_note_string().unwrap();
        assert!(NoteEnvelope::parse_for(&testnet, Network::Testnet).is_ok());
        assert_eq!(NoteEnvelope::parse_for(&testnet, Network::Mainnet).unwrap_err(), NoteError::WrongNetwork);
        let mut env = fake_envelope();
        env.network = Network::Mainnet;
        let mainnet = env.to_note_string().unwrap();
        assert_eq!(NoteEnvelope::parse_for(&mainnet, Network::Testnet).unwrap_err(), NoteError::WrongNetwork);
        // A damaged note is reported as damaged, not as another network.
        let damaged = testnet.replacen("testnet", "mainnet", 1);
        assert_eq!(NoteEnvelope::parse_for(&damaged, Network::Testnet).unwrap_err(), NoteError::BadChecksum);
    }

    proptest! {
        #[test]
        fn roundtrip(
            n in any::<[u8; SECRET_LEN]>(),
            s in any::<[u8; SECRET_LEN]>(),
            mainnet in any::<bool>(),
            hash in any::<[u8; 32]>(),
            denomination in 1..=MAX_COINS,
        ) {
            prop_assume!(n != [0; SECRET_LEN] && s != [0; SECRET_LEN]);
            let env = NoteEnvelope {
                network: if mainnet { Network::Mainnet } else { Network::Testnet },
                pool: TonAddress { workchain: 0, hash },
                denomination,
                note: Note::from_bytes(n, s).unwrap(),
            };
            let text = env.to_note_string().unwrap();
            let back = NoteEnvelope::parse(&text).unwrap();
            prop_assert!(back.note.ct_eq(&env.note));
            prop_assert_eq!(back.network, env.network);
            prop_assert_eq!(back.pool, env.pool);
            prop_assert_eq!(back.denomination, env.denomination);
            // Canonical: re-encoding gives the same string.
            let again = back.to_note_string().unwrap();
            prop_assert_eq!(again.as_str(), text.as_str());
        }

        /// The parser never panics, and anything it accepts re-encodes to the same input.
        #[test]
        fn parse_arbitrary(input in ".{0,300}") {
            if let Ok(env) = NoteEnvelope::parse(&input) {
                let again = env.to_note_string().unwrap();
                prop_assert_eq!(again.as_str(), input.as_str());
            }
        }

        /// Single-character edits of a valid note are either rejected or give a
        /// different note (never silently the same one under another spelling).
        #[test]
        fn single_edit_is_canonical(pos in 0usize..256, c in proptest::char::range(' ', '~')) {
            let good = fake_envelope().to_note_string().unwrap().to_string();
            let pos = pos % good.len();
            let mut edited: Vec<char> = good.chars().collect();
            prop_assume!(edited[pos] != c);
            edited[pos] = c;
            let edited: String = edited.into_iter().collect();
            if let Ok(env) = NoteEnvelope::parse(&edited) {
                let again = env.to_note_string().unwrap();
                prop_assert_eq!(again.as_str(), edited.as_str());
            }
        }
    }
}
