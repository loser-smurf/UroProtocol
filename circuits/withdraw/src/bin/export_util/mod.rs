//! Byte and hex helpers shared by the test-vector exporters (`withdraw-export`, `e2e-export`).
//! Test tooling only: nothing here handles real secrets.

use ark_bls12_381::Fr;
use ark_ff::{BigInteger, PrimeField};
use ark_serialize::CanonicalSerialize;
use common::note::TonAddress;

pub fn addr(wc: i8, b: u8) -> TonAddress {
    TonAddress { workchain: wc, hash: [b; 32] }
}

fn push_hex(s: &mut String, bytes: &[u8]) {
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::from("0x");
    push_hex(&mut s, bytes);
    s
}

pub fn fr_bytes(x: &Fr) -> [u8; 32] {
    let be = x.into_bigint().to_bytes_be();
    let mut out = [0u8; 32];
    out[32 - be.len()..].copy_from_slice(&be);
    out
}

pub fn point_bytes<T: CanonicalSerialize>(p: &T) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut v = Vec::new();
    p.serialize_compressed(&mut v)?;
    Ok(v)
}

pub fn push_addr(out: &mut Vec<u8>, a: &TonAddress) {
    out.push(a.workchain as u8);
    out.extend_from_slice(&a.hash);
}

pub fn raw(a: &TonAddress) -> String {
    let mut s = format!("{}:", a.workchain);
    push_hex(&mut s, &a.hash);
    s
}
