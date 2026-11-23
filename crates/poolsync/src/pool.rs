//! The pools the clients accept: exactly the pool code embedded below with the approved
//! parameters (depth 20, history 30, 4 levels per step) and one of [`DENOMINATIONS`]. A pool at any other address (other
//! code, a planted tree, other parameters) is refused before anything is built for it
//! (threat model P1, CL4, FE5).

use common::note::TonAddress;
use common::ton_address::{base64_encode, to_friendly};
use common::ton_cell::{Cell, PoolParams, parse_boc, pool_address};

/// Pool code this client was built with (`npm run gen:withdraw`). Its verification key is the
/// INSECURE fixed-seed one that `withdraw::insecure_setup` reproduces.
pub const POOL_CODE_BOC: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/pool_code.boc");

/// Tree depth of every accepted pool (matches the verification key).
pub const DEPTH: usize = 20;
/// Roots history of every accepted pool.
pub const HISTORY_SIZE: u8 = 30;
/// Insertion levels per transaction of every accepted pool.
pub const LEVELS_PER_STEP: u8 = 4;

/// Denominations of the canonical pools (spec §30, owner's choice): 1, 10, 50 and 100 TON.
/// Each is its own pool and its own anonymity set. No pool below 1 TON: the deposit gas
/// (about 0.16 TON) and the relayer fee floor would eat most of it.
pub const DENOMINATIONS: [u128; 4] = [1_000_000_000, 10_000_000_000, 50_000_000_000, 100_000_000_000];

/// Lowest relayer fee: about the gas of a whole withdrawal at today's prices (0.043 TON, spec
/// §18), so a relayer never pays a withdrawal out of its own pocket.
pub const RELAYER_FEE_FLOOR: u128 = 50_000_000;

/// The relayer fee of a pool (owner's decision, spec §30): 0.3 % of the denomination, at least
/// [`RELAYER_FEE_FLOOR`], never more than the denomination. The same for every withdrawal of
/// one pool, so it tells nothing about the user (RL10).
pub const fn relayer_fee(denomination: u128) -> u128 {
    let share = denomination / 1000 * 3 + denomination % 1000 * 3 / 1000;
    let fee = if share > RELAYER_FEE_FLOOR { share } else { RELAYER_FEE_FLOOR };
    if fee > denomination { denomination } else { fee }
}

/// Denomination from the `TONPOOL_DENOMINATION` setting: nanoton, one of [`DENOMINATIONS`].
pub fn parse_denomination(s: &str) -> Option<u128> {
    s.trim().parse().ok().filter(|d| DENOMINATIONS.contains(d))
}

/// The embedded pool code.
pub fn pool_code() -> Cell {
    parse_boc(POOL_CODE_BOC).expect("committed pool code is a valid BOC")
}

/// Address of the canonical pool with this denomination.
pub fn canonical_address(denomination: u128) -> TonAddress {
    let params =
        PoolParams { denomination, depth: DEPTH as u8, history_size: HISTORY_SIZE, levels_per_step: LEVELS_PER_STEP };
    pool_address(&pool_code(), 0, &params)
}

/// `ton://transfer/<bounceable testnet address>?amount=<nanoton>&bin=<url-encoded base64 BOC>`
/// (Tonkeeper wallet-api format; question 50).
pub fn transfer_link(to: &TonAddress, amount: u128, body_boc: &[u8]) -> String {
    let b64 = base64_encode(body_boc, false);
    let mut enc = String::with_capacity(b64.len() * 3 / 2);
    for c in b64.chars() {
        match c {
            '+' => enc.push_str("%2B"),
            '/' => enc.push_str("%2F"),
            '=' => enc.push_str("%3D"),
            c => enc.push(c),
        }
    }
    format!("ton://transfer/{}?amount={amount}&bin={enc}", to_friendly(to, true, true))
}

/// Nanoton as TON with 9 decimals.
pub fn ton(nanoton: u128) -> String {
    format!("{}.{:09}", nanoton / 1_000_000_000, nanoton % 1_000_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::ton_address::{base64_decode, parse_address};

    #[test]
    fn older_testnet_pools_are_no_longer_accepted() {
        // v1 (spec §22, before the refund) and v2 (spec §26, fixed fee) run older code: neither
        // is a canonical pool of this client any more (CL4).
        let v1 = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
        let v2 = parse_address("kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_").unwrap().address;
        for d in DENOMINATIONS {
            assert_ne!(canonical_address(d), v1);
            assert_ne!(canonical_address(d), v2);
        }
        // One pool per denomination, all different.
        let mut all: Vec<_> = DENOMINATIONS.iter().map(|d| canonical_address(*d)).collect();
        all.sort_by_key(|a| a.hash);
        all.dedup();
        assert_eq!(all.len(), DENOMINATIONS.len());
    }

    #[test]
    fn relayer_fee_is_three_per_mille_with_a_floor() {
        let ton = 1_000_000_000u128;
        assert_eq!(relayer_fee(ton), RELAYER_FEE_FLOOR); // 1 TON: 0.003 < 0.05
        assert_eq!(relayer_fee(10 * ton), RELAYER_FEE_FLOOR); // 10 TON: 0.03 < 0.05
        assert_eq!(relayer_fee(50 * ton), 150_000_000); // 50 TON: 0.3 %
        assert_eq!(relayer_fee(100 * ton), 300_000_000); // 100 TON: 0.3 %
        assert_eq!(relayer_fee(20 * ton), 60_000_000); // above the floor: exactly 0.3 %
        assert_eq!(relayer_fee(10_000_000), 10_000_000); // never more than the denomination
        for d in DENOMINATIONS {
            assert!(relayer_fee(d) <= d);
        }
    }

    #[test]
    fn only_listed_denominations_are_settings() {
        assert_eq!(parse_denomination("1000000000"), Some(1_000_000_000));
        assert_eq!(parse_denomination("50000000000"), Some(50_000_000_000));
        for bad in ["", "1", "100000000", "2000000000", "1e9", "-1000000000", " 1000000000x"] {
            assert_eq!(parse_denomination(bad), None, "{bad}");
        }
    }

    #[test]
    fn link_format() {
        let to = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
        let body = [0xfbu8, 0xff, 0x00];
        let link = transfer_link(&to, 1_300_000_000, &body);
        assert_eq!(
            link,
            "ton://transfer/kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB?amount=1300000000&bin=%2B%2F8A"
        );
        let bin = link.split("bin=").nth(1).unwrap().replace("%2B", "+").replace("%2F", "/").replace("%3D", "=");
        assert_eq!(base64_decode(&bin).unwrap(), body);
        assert_eq!(ton(1_300_000_000), "1.300000000");
        assert_eq!(ton(43_146_672), "0.043146672");
    }
}
