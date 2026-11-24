//! Wallet v5r1 (W5), only what the mass test needs: the address of a key's wallet and a signed
//! external message that sends internal messages from it. Formats from the wallet's own
//! specification (github.com/ton-blockchain/wallet-contract-v5, `types.tlb`, docs.ton.org
//! "wallets/v5"); checked in `tests/w5.rs` against a real testnet W5 wallet.

use common::note::TonAddress;
use common::ton_cell::{Cell, CellBuilder, parse_boc, state_init_address};
use ed25519_dalek::{Signer, SigningKey};

/// The W5 code, as deployed on testnet (read from a live wallet on 2026-11-24). Its hash is the
/// published one: `20834b7b72b112147e1b2fb457b84e74d1a30f04f737d4f62a668e9552d2b72f`.
const CODE_BOC_HEX: &str = "b5ee9c7241021401000281000114ff00f4a413f4bcf2c80b01020120020302014804050102f20e02dcd020d749c120915b8f6320d70b1f2082106578746ebd21821073696e74bdb0925f03e082106578746eba8eb48020d72101d074d721fa4030fa44f828fa443058bd915be0ed44d0810141d721f4058307f40e6fa1319130e18040d721707fdb3ce03120d749810280b99130e070e2100f020120060702012008090019be5f0f6a2684080a0eb90fa02c02016e0a0b0201480c0d0019adce76a2684020eb90eb85ffc00019af1df6a2684010eb90eb858fc00017b325fb51341c75c875c2c7e00011b262fb513435c28020011e20d70b1f82107369676ebaf2e08a7f0f01e68ef0eda2edfb218308d722028308d723208020d721d31fd31fd31fed44d0d200d31f20d31fd3ffd70a000af90140ccf9109a28945f0adb31e1f2c087df02b35007b0f2d0845125baf2e0855036baf2e086f823bbf2d0882292f800de01a47fc8ca00cb1f01cf16c9ed542092f80fde70db3cd81003f6eda2edfb02f404216e926c218e4c0221d73930709421c700b38e2d01d72820761e436c20d749c008f2e09320d74ac002f2e09320d71d06c712c2005230b0f2d089d74cd7393001a4e86c128407bbf2e093d74ac000f2e093ed55e2d20001c000915be0ebd72c08142091709601d72c081c12e25210b1e30f20d74a111213009601fa4001fa44f828fa443058baf2e091ed44d0810141d718f405049d7fc8ca0040048307f453f2e08b8e14038307f45bf2e08c22d70a00216e01b3b0f2d090e2c85003cf1612f400c9ed54007230d72c08248e2d21f2e092d200ed44d0d2005113baf2d08f54503091319c01810140d721d70a00f2e08ee2c8ca0058cf16c9ed5493f2c08de20010935bdb31e1d74cd0a89fd648";

/// Global id of TON testnet (config param 19). Signatures carry the wallet id derived from it,
/// so a message signed here is refused by the same key's mainnet wallet.
pub const TESTNET_GLOBAL_ID: i32 = -3;
/// `external_signed` opcode ("sign").
const OP_SIGNED_EXTERNAL: u64 = 0x7369_676e;
/// `action_send_msg` tag.
const ACTION_SEND_MSG: u64 = 0x0ec3_c86d;
/// Send mode: pay fees separately (1) + ignore errors (2), which W5 requires in external
/// requests (exit code 137 otherwise).
pub const SEND_MODE: u8 = 3;

fn hex_bytes(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("constant hex")).collect()
}

/// The W5 code cell.
pub fn code() -> Cell {
    parse_boc(&hex_bytes(CODE_BOC_HEX)).expect("the embedded W5 code is a valid BOC")
}

/// `wallet_id = network_global_id XOR context` with the client context
/// `1 | workchain:int8 | wallet_version:uint8 (0 for v5r1) | subwallet:uint15`.
pub fn wallet_id(global_id: i32, workchain: i8, subwallet: u16) -> u32 {
    assert!(subwallet < 1 << 15, "subwallet is 15 bits");
    let context = (1u32 << 31) | (u32::from(workchain as u8) << 23) | u32::from(subwallet);
    (global_id as u32) ^ context
}

/// Initial data: signatures allowed, seqno 0, the wallet id, the key, no extensions.
pub fn data(public_key: &[u8; 32], wallet_id: u32) -> Cell {
    CellBuilder::new()
        .bit(true)
        .uint(0, 32)
        .uint(u64::from(wallet_id), 32)
        .bytes(public_key)
        .bit(false)
        .build()
        .expect("290 bits fit")
}

/// The testnet W5 wallet of this key in workchain 0, subwallet 0.
pub struct Wallet {
    key: SigningKey,
    pub wallet_id: u32,
    pub address: TonAddress,
}

impl Wallet {
    /// From a 32-byte ed25519 seed. The key is zeroized when the wallet is dropped.
    pub fn new(key: SigningKey) -> Wallet {
        let wallet_id = wallet_id(TESTNET_GLOBAL_ID, 0, 0);
        let address = state_init_address(0, &code(), &data(&key.verifying_key().to_bytes(), wallet_id));
        Wallet { key, wallet_id, address }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// The external message that makes the wallet send `msgs` (each with [`SEND_MODE`]),
    /// valid until `valid_until` (unix time), for its current `seqno`. `deploy` attaches the
    /// wallet's `StateInit` (its first message).
    pub fn transfer(&self, seqno: u32, valid_until: u32, msgs: &[Cell], deploy: bool) -> Cell {
        let body = self.signed_body(seqno, valid_until, msgs);
        let mut m = CellBuilder::new();
        // ext_in_msg_info$10 src:addr_none dest import_fee:0
        m.uint(0b10, 2).uint(0b00, 2).address(&self.address).coins(0);
        if deploy {
            // init: just (Either: ref) StateInit
            m.bit(true).bit(true).reference(state_init(&self.public_key(), self.wallet_id));
        } else {
            m.bit(false);
        }
        // body: in a ref
        m.bit(true).reference(body);
        m.build().expect("an external message fits")
    }

    /// `external_signed`: opcode, wallet id, valid until, seqno, the actions, no extended
    /// actions, then the signature of the hash of everything before it.
    pub fn signed_body(&self, seqno: u32, valid_until: u32, msgs: &[Cell]) -> Cell {
        let unsigned = |b: &mut CellBuilder| {
            b.uint(OP_SIGNED_EXTERNAL, 32)
                .uint(u64::from(self.wallet_id), 32)
                .uint(u64::from(valid_until), 32)
                .uint(u64::from(seqno), 32);
            if msgs.is_empty() {
                b.bit(false);
            } else {
                b.bit(true).reference(out_list(msgs));
            }
            b.bit(false);
        };
        let mut b = CellBuilder::new();
        unsigned(&mut b);
        let hash = b.build().expect("the request fits").hash();
        let signature = self.key.sign(&hash).to_bytes();
        let mut b = CellBuilder::new();
        unsigned(&mut b);
        b.bytes(&signature);
        b.build().expect("the request and its signature fit")
    }
}

fn state_init(public_key: &[u8; 32], wallet_id: u32) -> Cell {
    CellBuilder::new()
        .uint(0b00110, 5)
        .reference(code())
        .reference(data(public_key, wallet_id))
        .build()
        .expect("5 bits and 2 refs fit")
}

/// `out_list$_ prev:^OutList action:OutAction`, ending in the empty cell; the last message is
/// the outermost action.
fn out_list(msgs: &[Cell]) -> Cell {
    let mut list = CellBuilder::new().build().expect("empty cell");
    for msg in msgs {
        list = CellBuilder::new()
            .reference(list)
            .uint(ACTION_SEND_MSG, 32)
            .uint(u64::from(SEND_MODE), 8)
            .reference(msg.clone())
            .build()
            .expect("an action fits");
    }
    list
}

/// An internal message (`MessageRelaxed`) of `value` nanoton to `dest` with `body` in a ref.
pub fn internal(dest: &TonAddress, value: u128, bounce: bool, body: Cell) -> Cell {
    CellBuilder::new()
        // int_msg_info$0 ihr_disabled bounce bounced src:addr_none
        .bit(false)
        .bit(true)
        .bit(bounce)
        .bit(false)
        .uint(0b00, 2)
        .address(dest)
        .coins(value)
        // no extra currencies, ihr_fee 0, fwd_fee 0, created_lt 0, created_at 0
        .bit(false)
        .coins(0)
        .coins(0)
        .uint(0, 64)
        .uint(0, 32)
        // no init, body in a ref
        .bit(false)
        .bit(true)
        .reference(body)
        .build()
        .expect("an internal message fits")
}
