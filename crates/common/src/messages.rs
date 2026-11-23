//! Pool message bodies built and read by the client, bit for bit as in `contracts/pool.tolk`
//! and `contracts/nullifier_types.tolk`. Cross-checked against the contract in Acton
//! (`tests/e2e.test.tolk` sends bodies built here).

use ark_bls12_381::Fr;

use crate::field::{from_be_bytes, to_be_bytes};
use crate::note::TonAddress;
use crate::ton_cell::{Cell, CellBuilder, CellError};

/// `Deposit` opcode.
pub const DEPOSIT_OP: u32 = 0x55524f44;
/// `Withdraw` opcode.
pub const WITHDRAW_OP: u32 = 0x55524f57;
/// `SpentOk` opcode (nullifier -> pool).
pub const SPENT_OK_OP: u32 = 0x55524f53;

/// Compressed Groth16 proof points as the verifier expects them.
pub struct ProofBytes {
    /// G1, 48 bytes.
    pub a: [u8; 48],
    /// G2, 96 bytes.
    pub b: [u8; 96],
    /// G1, 48 bytes.
    pub c: [u8; 48],
}

/// `Deposit { commitment: uint256 }`.
pub fn deposit_body(commitment: &Fr) -> Cell {
    CellBuilder::new().uint(u64::from(DEPOSIT_OP), 32).bytes(&to_be_bytes(commitment)).build().expect("288 bits fit")
}

/// `Withdraw { proof: ref(piA, piB, piC), root, nullifierHash, ext: ref(recipient, relayer,
/// fee:uint128) }`.
pub fn withdraw_body(
    proof: &ProofBytes,
    root: &Fr,
    nullifier_hash: &Fr,
    recipient: &TonAddress,
    relayer: &TonAddress,
    fee: u128,
) -> Cell {
    let point = |b: &[u8]| CellBuilder::new().bytes(b).build().expect("point fits");
    let proof_cell = CellBuilder::new()
        .reference(point(&proof.a))
        .reference(point(&proof.b))
        .reference(point(&proof.c))
        .build()
        .expect("three refs fit");
    let ext = CellBuilder::new()
        .address(recipient)
        .address(relayer)
        .bytes(&fee.to_be_bytes())
        .build()
        .expect("2 * 267 + 128 bits fit");
    CellBuilder::new()
        .uint(u64::from(WITHDRAW_OP), 32)
        .reference(proof_cell)
        .bytes(&to_be_bytes(root))
        .bytes(&to_be_bytes(nullifier_hash))
        .reference(ext)
        .build()
        .expect("544 bits and 2 refs fit")
}

/// Body of a deposit log: `commitment:uint256 leafIndex:uint64`, nothing else.
pub fn parse_deposit_log(body: &Cell) -> Result<(Fr, u64), CellError> {
    let mut p = body.parser();
    let commitment = from_be_bytes(&p.bytes::<32>()?).map_err(|_| CellError::BadCell)?;
    let leaf = p.uint(64)? as u64;
    p.end()?;
    Ok((commitment, leaf))
}

/// `SpentOk { nullifierHash, payout: ref }`: the nullifier hash. The payout is not read.
pub fn parse_spent_ok(body: &Cell) -> Result<Fr, CellError> {
    let mut p = body.parser();
    if p.uint(32)? != u128::from(SPENT_OK_OP) {
        return Err(CellError::BadCell);
    }
    let h = from_be_bytes(&p.bytes::<32>()?).map_err(|_| CellError::BadCell)?;
    p.reference()?;
    p.end()?;
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deposit_log_roundtrip_and_strictness() {
        let c = Fr::from(123u64);
        let log = CellBuilder::new().bytes(&to_be_bytes(&c)).uint(7, 64).build().unwrap();
        assert_eq!(parse_deposit_log(&log).unwrap(), (c, 7));
        let longer = CellBuilder::new().bytes(&to_be_bytes(&c)).uint(7, 64).bit(true).build().unwrap();
        assert!(parse_deposit_log(&longer).is_err());
        // A commitment >= r is not a field element.
        let big = CellBuilder::new().bytes(&[0xff; 32]).uint(0, 64).build().unwrap();
        assert!(parse_deposit_log(&big).is_err());
    }

    #[test]
    fn spent_ok_needs_the_opcode_and_the_payout_ref() {
        let h = Fr::from(9u64);
        let payout = CellBuilder::new().build().unwrap();
        let ok = CellBuilder::new()
            .uint(u64::from(SPENT_OK_OP), 32)
            .bytes(&to_be_bytes(&h))
            .reference(payout.clone())
            .build()
            .unwrap();
        assert_eq!(parse_spent_ok(&ok).unwrap(), h);
        let already =
            CellBuilder::new().uint(0x55524f41, 32).bytes(&to_be_bytes(&h)).reference(payout).build().unwrap();
        assert!(parse_spent_ok(&already).is_err());
        let no_ref = CellBuilder::new().uint(u64::from(SPENT_OK_OP), 32).bytes(&to_be_bytes(&h)).build().unwrap();
        assert!(parse_spent_ok(&no_ref).is_err());
    }
}
