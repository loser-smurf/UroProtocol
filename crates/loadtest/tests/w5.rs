//! W5 (wallet v5r1) encoding against a real testnet wallet (public chain data: `deployer-v5`'s
//! code and data, read on 2026-11-24), and the keys file. Keys here are FAKE test values.

use common::ton_address::parse_address;
use common::ton_cell::{Cell, CellBuilder, parse_boc, state_init_address};
use ed25519_dalek::{Signature, SigningKey};
use loadtest::parse_keys;
use loadtest::w5::{self, SEND_MODE, TESTNET_GLOBAL_ID, Wallet};

const DEPLOYER_V5: &str = "kQAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1Nqh9z";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn the_code_is_the_published_w5_code() {
    assert_eq!(hex(&w5::code().hash()), "20834b7b72b112147e1b2fb457b84e74d1a30f04f737d4f62a668e9552d2b72f");
}

#[test]
fn wallet_ids_follow_the_specification() {
    // Client context of workchain 0, version 0, subwallet 0 is 0x80000000.
    assert_eq!(w5::wallet_id(TESTNET_GLOBAL_ID, 0, 0), 0x7fff_fffd);
    assert_eq!(w5::wallet_id(-239, 0, 0), 0x7fff_ff11); // mainnet: another id
    assert_eq!(w5::wallet_id(TESTNET_GLOBAL_ID, -1, 0), 0x7fff_fffd ^ (0xff << 23));
    assert_eq!(w5::wallet_id(TESTNET_GLOBAL_ID, 0, 5), 0x7fff_fffd ^ 5);
}

#[test]
fn a_real_testnet_wallet_has_the_address_we_compute() {
    // deployer-v5's data on chain: signatures allowed, its seqno, wallet id, public key, no
    // extensions. With seqno 0 the same key and id must give its address.
    let data = parse_boc(include_bytes!("fixtures/testnet_w5_data.boc")).unwrap();
    let mut p = data.parser();
    assert_eq!(p.uint(1).unwrap(), 1);
    let _seqno = p.uint(32).unwrap();
    let wallet_id = p.uint(32).unwrap() as u32;
    let key: [u8; 32] = p.bytes().unwrap();
    assert_eq!(p.uint(1).unwrap(), 0);
    p.end().unwrap();
    assert_eq!(wallet_id, w5::wallet_id(TESTNET_GLOBAL_ID, 0, 0));
    let expected = parse_address(DEPLOYER_V5).unwrap().address;
    assert_eq!(state_init_address(0, &w5::code(), &w5::data(&key, wallet_id)), expected);
}

fn fake_wallet() -> Wallet {
    Wallet::new(SigningKey::from_bytes(&[7u8; 32])) // FAKE key
}

fn some_message(n: u8) -> Cell {
    let dest = common::note::TonAddress { workchain: 0, hash: [n; 32] };
    w5::internal(&dest, 1_000_000_000 + u128::from(n), true, CellBuilder::new().uint(0xabcd, 16).build().unwrap())
}

#[test]
fn a_signed_request_has_the_w5_layout_and_a_valid_signature() {
    let w = fake_wallet();
    let msgs = [some_message(1), some_message(2)];
    let body = w.signed_body(5, 1_800_000_000, &msgs);
    let mut p = body.parser();
    assert_eq!(p.uint(32).unwrap(), 0x7369_676e);
    assert_eq!(p.uint(32).unwrap() as u32, w.wallet_id);
    assert_eq!(p.uint(32).unwrap(), 1_800_000_000);
    assert_eq!(p.uint(32).unwrap(), 5);
    assert_eq!(p.uint(1).unwrap(), 1); // out actions present
    let list = p.reference().unwrap();
    assert_eq!(p.uint(1).unwrap(), 0); // no extended actions
    let sig: [u8; 64] = p.bytes().unwrap();
    p.end().unwrap();

    // The signature covers the hash of the cell without it (same bits, same refs).
    let unsigned_bits = body.bit_len() - 512;
    let mut data = body.data()[..unsigned_bits.div_ceil(8)].to_vec();
    if unsigned_bits % 8 != 0 {
        let last = data.len() - 1;
        data[last] &= 0xff << (8 - unsigned_bits % 8);
    }
    let unsigned = Cell::new(data, unsigned_bits, body.refs().to_vec()).unwrap();
    w.signing_check(&unsigned.hash(), &Signature::from_bytes(&sig));

    // The list: last message outermost, each `prev` ref first, then tag, mode, message ref.
    let mut cell = list;
    for expected in msgs.iter().rev() {
        let mut q = cell.parser();
        let prev = q.reference().unwrap();
        assert_eq!(q.uint(32).unwrap(), 0x0ec3_c86d);
        assert_eq!(q.uint(8).unwrap(), u128::from(SEND_MODE));
        assert_eq!(q.reference().unwrap().hash(), expected.hash());
        q.end().unwrap();
        cell = prev;
    }
    assert_eq!((cell.bit_len(), cell.refs().len()), (0, 0), "the list ends in the empty cell");

    // A different seqno or deadline is a different signature.
    assert_ne!(w.signed_body(6, 1_800_000_000, &msgs).hash(), body.hash());
    // SEND_MODE includes +2 (W5 refuses external requests without it).
    assert_eq!(SEND_MODE & 2, 2);
}

#[test]
fn the_first_transfer_carries_the_wallets_state_init() {
    let w = fake_wallet();
    let ext = w.transfer(0, 1_800_000_000, &[some_message(1)], true);
    let mut p = ext.parser();
    assert_eq!(p.uint(2).unwrap(), 0b10); // ext_in_msg_info
    assert_eq!(p.uint(2).unwrap(), 0b00); // src addr_none
    assert_eq!(p.address().unwrap(), w.address);
    assert_eq!(p.uint(4).unwrap(), 0); // import_fee 0
    assert_eq!(p.uint(2).unwrap(), 0b11); // init present, in a ref
    let init = p.reference().unwrap();
    assert_eq!(init.hash(), w.address.hash, "StateInit hash is the address");
    assert_eq!(p.uint(1).unwrap(), 1); // body in a ref
    assert_eq!(p.reference().unwrap().hash(), w.signed_body(0, 1_800_000_000, &[some_message(1)]).hash());
    p.end().unwrap();
    // Later transfers carry no StateInit.
    let later = w.transfer(1, 1_800_000_000, &[some_message(1)], false);
    let mut p = later.parser();
    p.uint(2).unwrap();
    p.uint(2).unwrap();
    p.address().unwrap();
    p.uint(4).unwrap();
    assert_eq!(p.uint(1).unwrap(), 0);
}

#[test]
fn an_internal_message_has_the_relaxed_layout() {
    let dest = common::note::TonAddress { workchain: 0, hash: [3; 32] };
    let body = CellBuilder::new().uint(1, 8).build().unwrap();
    let m = w5::internal(&dest, 1_227_201_356, true, body.clone());
    let mut p = m.parser();
    assert_eq!(p.uint(4).unwrap(), 0b0110); // int_msg_info$0, ihr_disabled, bounce, not bounced
    assert_eq!(p.uint(2).unwrap(), 0b00); // src addr_none
    assert_eq!(p.address().unwrap(), dest);
    let len = p.uint(4).unwrap() as usize;
    assert_eq!(p.uint(8 * len).unwrap(), 1_227_201_356);
    assert_eq!(p.uint(1).unwrap(), 0); // no extra currencies
    assert_eq!(p.uint(4).unwrap(), 0); // ihr_fee
    assert_eq!(p.uint(4).unwrap(), 0); // fwd_fee
    assert_eq!(p.uint(64).unwrap(), 0);
    assert_eq!(p.uint(32).unwrap(), 0);
    assert_eq!(p.uint(2).unwrap(), 0b01); // no init, body in a ref
    assert_eq!(p.reference().unwrap().hash(), body.hash());
    p.end().unwrap();
    let plain = w5::internal(&dest, 1, false, body);
    let mut p = plain.parser();
    assert_eq!(p.uint(4).unwrap(), 0b0100); // non-bounceable
}

// ------------------------------------------------------------------ keys file

const SEED: &str = "0707070707070707070707070707070707070707070707070707070707070707"; // FAKE

#[test]
fn keys_in_both_forms_are_read_and_bad_lines_named_by_number() {
    let pk = hex(&SigningKey::from_bytes(&[0x22u8; 32]).verifying_key().to_bytes());
    let text = format!("# test wallets\n\n{SEED}\n0x{}\n{}{pk}\n", "11".repeat(32), "22".repeat(32));
    let keys = parse_keys(&text).unwrap();
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0].to_bytes(), [7u8; 32]);

    for (bad, line) in [
        (format!("{SEED}\n{}", &SEED[..62]), 2),   // too short
        (format!("{}zz", &SEED[..62]), 1),         // not hex
        (format!("+1{}", &SEED[2..]), 1),          // a sign is not hex
        (format!("{SEED}{}", "00".repeat(32)), 1), // wrong public key half
        (format!("{SEED}\n# x\n{SEED}"), 3),       // listed twice
    ] {
        let e = parse_keys(&bad).unwrap_err().0;
        assert!(e.contains(&format!("line {line}")), "{e}");
        assert!(!e.contains("0707"), "the error shows key material: {e}");
    }
    assert!(parse_keys("# nothing\n\n").is_err());
}

trait Check {
    fn signing_check(&self, hash: &[u8; 32], sig: &Signature);
}

impl Check for Wallet {
    fn signing_check(&self, hash: &[u8; 32], sig: &Signature) {
        let vk = ed25519_dalek::VerifyingKey::from_bytes(&self.public_key()).unwrap();
        vk.verify_strict(hash, sig).expect("the signature verifies over the unsigned cell's hash");
    }
}
