//! External withdraw data and its hash, the third public input of the withdraw proof.
//!
//! `extDataHash` binds the proof to one network, one pool, one recipient, one relayer and
//! one fee (invariants 4 and 9). The contract never takes it from the message: it
//! recomputes it from the message fields with TVM `SHA256U` (`slice.bitsHash()`), so a
//! proof made for other values fails verification.
//!
//! Encoding (123 bytes = 984 bits, fits one cell; fixed length, so injective):
//!
//! ```text
//! "uwd1"                         4 bytes  domain tag (UroProtocol withdraw, v1)
//! network global_id   int32 BE   4 bytes
//! pool        workchain int8 + account id   33 bytes
//! recipient   workchain int8 + account id   33 bytes
//! relayer     workchain int8 + account id   33 bytes
//! fee         uint128 BE (nanoton)          16 bytes
//! ```
//!
//! `extDataHash = SHA-256(encoding)[0..31]` as a big-endian integer, i.e. the digest
//! shifted right by 8 bits (`hash >> 8` in TVM). It is `< 2^248 < r`, so always canonical.

use ark_bls12_381::Fr;
use ark_ff::PrimeField;
use sha2::{Digest, Sha256};

use crate::note::{MAX_COINS, Network, TonAddress};

/// Domain tag at the start of the encoding.
pub const EXT_DATA_TAG: [u8; 4] = *b"uwd1";
/// Length of the encoding in bytes.
pub const EXT_DATA_LEN: usize = 4 + 4 + 3 * 33 + 16;

/// Errors for invalid external data. Carry no data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtDataError {
    /// A workchain other than 0 or -1.
    UnsupportedWorkchain,
    /// Fee above [`MAX_COINS`].
    FeeTooLarge,
}

impl core::fmt::Display for ExtDataError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::UnsupportedWorkchain => "unsupported workchain",
            Self::FeeTooLarge => "fee exceeds the coin range",
        })
    }
}

impl std::error::Error for ExtDataError {}

/// Values bound into a withdraw proof besides the root and nullifier hash.
///
/// `fee <= denomination` and the relayer rules are enforced by the contract, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtData {
    network: Network,
    pool: TonAddress,
    recipient: TonAddress,
    relayer: TonAddress,
    fee: u128,
}

fn check_wc(a: &TonAddress) -> Result<(), ExtDataError> {
    match a.workchain {
        0 | -1 => Ok(()),
        _ => Err(ExtDataError::UnsupportedWorkchain),
    }
}

impl ExtData {
    /// Validates and builds external data.
    pub fn new(
        network: Network,
        pool: TonAddress,
        recipient: TonAddress,
        relayer: TonAddress,
        fee: u128,
    ) -> Result<Self, ExtDataError> {
        for a in [&pool, &recipient, &relayer] {
            check_wc(a)?;
        }
        if fee > MAX_COINS {
            return Err(ExtDataError::FeeTooLarge);
        }
        Ok(Self { network, pool, recipient, relayer, fee })
    }

    /// Fixed-length byte encoding (see module docs).
    pub fn encode(&self) -> [u8; EXT_DATA_LEN] {
        let mut out = [0u8; EXT_DATA_LEN];
        let mut pos = 0;
        let mut put = |bytes: &[u8]| {
            out[pos..pos + bytes.len()].copy_from_slice(bytes);
            pos += bytes.len();
        };
        put(&EXT_DATA_TAG);
        put(&self.network.global_id().to_be_bytes());
        for a in [&self.pool, &self.recipient, &self.relayer] {
            put(&a.workchain.to_be_bytes());
            put(&a.hash);
        }
        put(&self.fee.to_be_bytes());
        debug_assert_eq!(pos, EXT_DATA_LEN);
        out
    }

    /// `extDataHash`: top 248 bits of SHA-256 of the encoding.
    pub fn hash(&self) -> Fr {
        let digest = Sha256::digest(self.encode());
        Fr::from_be_bytes_mod_order(&digest[..31])
    }

    /// Fee in nanoton.
    pub fn fee(&self) -> u128 {
        self.fee
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::to_be_bytes;
    use proptest::prelude::*;

    fn addr(wc: i8, b: u8) -> TonAddress {
        TonAddress { workchain: wc, hash: [b; 32] }
    }

    fn sample() -> ExtData {
        ExtData::new(Network::Testnet, addr(0, 1), addr(0, 2), addr(-1, 3), 5_000_000).unwrap()
    }

    #[test]
    fn encoding_layout() {
        let e = sample().encode();
        assert_eq!(EXT_DATA_LEN, 123);
        const { assert!(EXT_DATA_LEN * 8 <= 1023, "must fit one cell") };
        assert_eq!(&e[..4], b"uwd1");
        assert_eq!(&e[4..8], &(-3i32).to_be_bytes());
        assert_eq!(e[8], 0);
        assert_eq!(&e[9..41], &[1; 32]);
        assert_eq!(e[41], 0);
        assert_eq!(&e[42..74], &[2; 32]);
        assert_eq!(e[74], 0xff); // -1
        assert_eq!(&e[75..107], &[3; 32]);
        assert_eq!(&e[107..], &5_000_000u128.to_be_bytes());
    }

    #[test]
    fn hash_is_top_248_bits_of_sha256() {
        let d = sample();
        let digest = Sha256::digest(d.encode());
        let h = to_be_bytes(&d.hash());
        assert_eq!(h[0], 0);
        assert_eq!(&h[1..], &digest[..31]);
    }

    /// SHA-256 of "abc" (FIPS 180-2 test vector) pins the sha2 crate itself.
    #[test]
    fn sha256_known_answer() {
        let d = Sha256::digest(b"abc");
        assert_eq!(
            d.as_slice(),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23, 0xb0,
                0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad
            ]
        );
    }

    #[test]
    fn rejects_invalid() {
        let ok = addr(0, 1);
        assert_eq!(ExtData::new(Network::Testnet, addr(1, 1), ok, ok, 0), Err(ExtDataError::UnsupportedWorkchain));
        assert_eq!(ExtData::new(Network::Testnet, ok, ok, addr(-2, 1), 0), Err(ExtDataError::UnsupportedWorkchain));
        assert_eq!(ExtData::new(Network::Testnet, ok, ok, ok, MAX_COINS + 1), Err(ExtDataError::FeeTooLarge));
        assert!(ExtData::new(Network::Testnet, ok, ok, ok, MAX_COINS).is_ok());
    }

    fn arb_addr() -> impl Strategy<Value = TonAddress> {
        (any::<bool>(), any::<[u8; 32]>()).prop_map(|(m, hash)| TonAddress { workchain: if m { -1 } else { 0 }, hash })
    }

    proptest! {
        /// Changing any single field changes the hash (each field is bound).
        #[test]
        fn every_field_is_bound(
            pool in arb_addr(), recipient in arb_addr(), relayer in arb_addr(),
            other in arb_addr(), fee in 0..=MAX_COINS, fee2 in 0..=MAX_COINS,
        ) {
            let base = ExtData::new(Network::Testnet, pool, recipient, relayer, fee).unwrap();
            let h = base.hash();
            let variants = [
                ExtData::new(Network::Mainnet, pool, recipient, relayer, fee),
                ExtData::new(Network::Testnet, other, recipient, relayer, fee),
                ExtData::new(Network::Testnet, pool, other, relayer, fee),
                ExtData::new(Network::Testnet, pool, recipient, other, fee),
                ExtData::new(Network::Testnet, pool, recipient, relayer, fee2),
                // Recipient and relayer swapped.
                ExtData::new(Network::Testnet, pool, relayer, recipient, fee),
            ];
            for v in variants {
                let v = v.unwrap();
                if v != base {
                    prop_assert_ne!(v.hash(), h);
                }
            }
        }
    }
}
