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

/// A `Withdraw` body read back strictly (the relayer's input, step 13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedWithdraw {
    /// Compressed proof points.
    pub a: [u8; 48],
    /// G2 point.
    pub b: [u8; 96],
    /// G1 point.
    pub c: [u8; 48],
    /// Root the proof is for (canonical, `< r`).
    pub root: Fr,
    /// Nullifier hash (canonical, `< r`).
    pub nullifier_hash: Fr,
    /// Bound recipient.
    pub recipient: TonAddress,
    /// Bound relayer.
    pub relayer: TonAddress,
    /// Bound fee, nanoton.
    pub fee: u128,
}

fn point<const N: usize>(cell: &Cell) -> Result<[u8; N], CellError> {
    let mut p = cell.parser();
    let b = p.bytes::<N>()?;
    p.end()?;
    Ok(b)
}

/// Reads a `Withdraw` body exactly as [`withdraw_body`] writes it: opcode, three point cells
/// of exactly 48, 96 and 48 bytes, canonical root and nullifier hash, the ext cell (two
/// standard addresses and a 128-bit fee), nothing more anywhere. Workchains other than 0 and
/// -1 are refused (outside the extDataHash encoding, as in the pool).
pub fn parse_withdraw(body: &Cell) -> Result<ParsedWithdraw, CellError> {
    let mut p = body.parser();
    if p.uint(32)? != u128::from(WITHDRAW_OP) {
        return Err(CellError::BadCell);
    }
    let proof = p.reference()?;
    let root = from_be_bytes(&p.bytes::<32>()?).map_err(|_| CellError::BadCell)?;
    let nullifier_hash = from_be_bytes(&p.bytes::<32>()?).map_err(|_| CellError::BadCell)?;
    let ext = p.reference()?;
    p.end()?;
    if proof.bit_len() != 0 || proof.refs().len() != 3 {
        return Err(CellError::BadCell);
    }
    let a = point::<48>(&proof.refs()[0])?;
    let b = point::<96>(&proof.refs()[1])?;
    let c = point::<48>(&proof.refs()[2])?;
    let mut e = ext.parser();
    let recipient = e.address()?;
    let relayer = e.address()?;
    let fee = e.uint(128)?;
    e.end()?;
    for w in [recipient.workchain, relayer.workchain] {
        if w != 0 && w != -1 {
            return Err(CellError::BadCell);
        }
    }
    Ok(ParsedWithdraw { a, b, c, root, nullifier_hash, recipient, relayer, fee })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (ProofBytes, TonAddress, TonAddress) {
        let proof = ProofBytes { a: [1; 48], b: [2; 96], c: [3; 48] };
        (proof, TonAddress { workchain: 0, hash: [4; 32] }, TonAddress { workchain: -1, hash: [5; 32] })
    }

    #[test]
    fn withdraw_body_round_trip_and_strictness() {
        let (proof, rcp, rel) = sample();
        let (root, nh) = (Fr::from(7u64), Fr::from(9u64));
        let body = withdraw_body(&proof, &root, &nh, &rcp, &rel, 50_000_000);
        let w = parse_withdraw(&body).unwrap();
        assert_eq!((w.a, w.b, w.c), (proof.a, proof.b, proof.c));
        assert_eq!((w.root, w.nullifier_hash, w.recipient, w.relayer, w.fee), (root, nh, rcp, rel, 50_000_000));

        // Another opcode, a trailing bit, a fourth point, a short point, a non-canonical root,
        // a workchain outside {0, -1}.
        let rebuild = |f: &dyn Fn(&mut CellBuilder)| {
            let mut b = CellBuilder::new();
            f(&mut b);
            b.build().unwrap()
        };
        let pt = |n: usize| CellBuilder::new().bytes(&vec![1u8; n]).build().unwrap();
        let points = |cells: Vec<Cell>| {
            let mut b = CellBuilder::new();
            for c in cells {
                b.reference(c);
            }
            b.build().unwrap()
        };
        let ext = |w: i8| {
            CellBuilder::new()
                .address(&TonAddress { workchain: w, hash: [4; 32] })
                .address(&rel)
                .bytes(&50_000_000u128.to_be_bytes())
                .build()
                .unwrap()
        };
        let good_points = || points(vec![pt(48), pt(96), pt(48)]);
        let body_with = |op: u64, pts: Cell, root: [u8; 32], ext: Cell, extra: bool| {
            rebuild(&|b| {
                b.uint(op, 32).reference(pts.clone()).bytes(&root).bytes(&to_be_bytes(&nh)).reference(ext.clone());
                if extra {
                    b.uint(1, 1);
                }
            })
        };
        let r = to_be_bytes(&root);
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), good_points(), r, ext(0), false)).is_ok());
        assert!(parse_withdraw(&body_with(u64::from(DEPOSIT_OP), good_points(), r, ext(0), false)).is_err());
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), good_points(), r, ext(0), true)).is_err());
        let four = points(vec![pt(48), pt(96), pt(48), pt(48)]);
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), four, r, ext(0), false)).is_err());
        let short = points(vec![pt(47), pt(96), pt(48)]);
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), short, r, ext(0), false)).is_err());
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), good_points(), [0xff; 32], ext(0), false)).is_err());
        assert!(parse_withdraw(&body_with(u64::from(WITHDRAW_OP), good_points(), r, ext(5), false)).is_err());
    }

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
