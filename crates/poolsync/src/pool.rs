//! The pools the clients accept: exactly the pool code embedded below with the approved
//! parameters (depth 20, history 30, 4 levels per step) and one of [`DENOMINATIONS`]. A pool at any other address (other
//! code, a planted tree, other parameters) is refused before anything is built for it
//! (threat model P1, CL4, FE5).

use common::note::{Network, TonAddress};
use common::ton_address::{base64_encode, to_friendly};
use common::ton_cell::{Cell, PoolParams, parse_boc, pool_address};

/// Pool code of each network (`npm run gen:withdraw`): the same contract, each with the verifier
/// of its network's key set (`keys/ACTIVE`, spec §1b). Different keys, so different code and
/// different pool addresses: a pool of one network is never a pool of the other.
pub const POOL_CODE_TESTNET: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/pool_code_testnet.boc");
pub const POOL_CODE_MAINNET: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/pool_code_mainnet.boc");

/// Tree depth of every accepted pool (matches the verification key).
pub const DEPTH: usize = 20;
/// Roots history of every accepted pool.
pub const HISTORY_SIZE: u8 = 30;
/// Insertion levels per transaction of every accepted pool.
pub const LEVELS_PER_STEP: u8 = 4;

/// Denominations of the canonical pools (spec §30, owner's choice): 1, 10, 50, 100 and 1000 TON.
/// Each is its own pool and its own anonymity set. No pool below 1 TON: the deposit gas
/// (about 0.16 TON) and the relayer fee floor would eat most of it.
pub const DENOMINATIONS: [u128; 5] =
    [1_000_000_000, 10_000_000_000, 50_000_000_000, 100_000_000_000, 1_000_000_000_000];

/// Highest `getWithdrawMinValue` the clients and the relayer accept (0.2 TON, about 4.6 times
/// today's 0.043 TON). The relayer fee follows that value, which comes from an RPC server: a
/// lying server must not be able to raise the fee towards the whole denomination (RL12).
pub const MAX_WITHDRAW_MIN: u128 = 200_000_000;

/// The fee floor is rounded up to this step (0.01 TON), so small price moves do not change the
/// fee and all withdrawals of one period pay the same.
pub const RELAYER_FEE_STEP: u128 = 10_000_000;

/// Lowest relayer fee at the network's current prices: the pool's withdraw minimum (the gas of
/// a whole withdrawal, spec §18) plus 15 %, rounded up to [`RELAYER_FEE_STEP`]. 0.05 TON at
/// today's prices; it rises with gas, so a relayer never relays at a loss (spec §30). `None`
/// for a minimum of 0 or above [`MAX_WITHDRAW_MIN`].
pub const fn relayer_fee_floor(withdraw_min: u128) -> Option<u128> {
    if withdraw_min == 0 || withdraw_min > MAX_WITHDRAW_MIN {
        return None;
    }
    Some((withdraw_min * 115).div_ceil(100 * RELAYER_FEE_STEP) * RELAYER_FEE_STEP)
}

/// The relayer fee of a pool (owner's decision, spec §30, 2026-11-24): [`relayer_fee_floor`] of
/// the pool's current `getWithdrawMinValue`, the same for every pool (0.05 TON at today's
/// prices), never more than the denomination. The same for every withdrawal at the same
/// prices, so it tells nothing about the user (RL10). `None` if the minimum is out of range.
pub const fn relayer_fee(denomination: u128, withdraw_min: u128) -> Option<u128> {
    let Some(floor) = relayer_fee_floor(withdraw_min) else {
        return None;
    };
    Some(if floor > denomination { denomination } else { floor })
}

/// A pool of an earlier version of the code (spec §1b). Never canonical again: clients refuse to
/// deposit into it, and this version cannot withdraw from it (its verifier is another key's).
pub struct DeprecatedPool {
    /// User-friendly testnet address.
    pub address: &'static str,
    /// Which version it belongs to.
    pub version: &'static str,
    /// The git tag whose CLI can still withdraw from it, if one is kept.
    pub tag: Option<&'static str>,
}

/// Every earlier testnet pool. All ran the INSECURE fixed-seed setup: anyone could forge proofs
/// for them.
pub const DEPRECATED_POOLS: &[DeprecatedPool] = &[
    DeprecatedPool { address: "kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB", version: "testnet v1", tag: None },
    DeprecatedPool { address: "kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_", version: "testnet v2", tag: None },
    // v2.1 (spec §30): deprecated once the testnet v2 keys are active; until then they are this
    // build's canonical pools and `deprecated_pool` ignores them.
    DeprecatedPool {
        address: "kQCguF4ADuhr-dfDmdSpEglRhn2cQamRoxKZdCPLQGASxVfl",
        version: "testnet v2.1, 1 TON",
        tag: Some(V21_TAG),
    },
    DeprecatedPool {
        address: "kQAgYv3jJ5u2cpnsG8pJUtfsREceU4FDYn4nWvP0NAqmv9J3",
        version: "testnet v2.1, 10 TON",
        tag: Some(V21_TAG),
    },
    DeprecatedPool {
        address: "kQDdwdpGzDYUTShz4d0N6NkR-EQk50hvg383piENKl9TxIOo",
        version: "testnet v2.1, 50 TON",
        tag: Some(V21_TAG),
    },
    DeprecatedPool {
        address: "kQDTYF2GwJW2kWo7SIFukubWAF3CRdEs3r-OIHpfmTkhhciL",
        version: "testnet v2.1, 100 TON",
        tag: Some(V21_TAG),
    },
];

/// The last commit whose clients run the v2.1 pools (INSECURE keys).
pub const V21_TAG: &str = "testnet-v2.1-insecure";

/// The deprecated pool at `address`, if it is one and not a canonical pool of this build. All
/// deprecated pools are testnet pools: mainnet has none.
pub fn deprecated_pool(network: Network, address: &TonAddress) -> Option<&'static DeprecatedPool> {
    if network != Network::Testnet || DENOMINATIONS.iter().any(|d| canonical_address(network, *d) == *address) {
        return None;
    }
    DEPRECATED_POOLS.iter().find(|d| common::ton_address::parse_address(d.address).is_ok_and(|p| p.address == *address))
}

/// What a client says about a note for a deprecated pool.
pub fn deprecated_message(d: &DeprecatedPool) -> String {
    let how = match d.tag {
        Some(tag) => format!("withdraw it with the CLI of git tag {tag}"),
        None => "this client cannot withdraw from it".to_string(),
    };
    format!("this note is for a deprecated pool ({}, INSECURE setup): deposits are closed and {how}", d.version)
}

/// Denomination from the `TONPOOL_DENOMINATION` setting: nanoton, one of [`DENOMINATIONS`].
pub fn parse_denomination(s: &str) -> Option<u128> {
    s.trim().parse().ok().filter(|d| DENOMINATIONS.contains(d))
}

/// The embedded pool code of `network`.
pub fn pool_code(network: Network) -> Cell {
    let boc = match network {
        Network::Testnet => POOL_CODE_TESTNET,
        Network::Mainnet => POOL_CODE_MAINNET,
    };
    parse_boc(boc).expect("committed pool code is a valid BOC")
}

/// Address of the canonical pool of `network` with this denomination.
pub fn canonical_address(network: Network, denomination: u128) -> TonAddress {
    let params =
        PoolParams { denomination, depth: DEPTH as u8, history_size: HISTORY_SIZE, levels_per_step: LEVELS_PER_STEP };
    pool_address(&pool_code(network), 0, &params)
}

/// Whether user-friendly addresses of `network` carry the test-only flag.
pub fn is_testnet(network: Network) -> bool {
    network == Network::Testnet
}

/// `ton://transfer/<bounceable address of network>?amount=<nanoton>&bin=<url-encoded base64 BOC>`
/// (Tonkeeper wallet-api format; question 50).
pub fn transfer_link(network: Network, to: &TonAddress, amount: u128, body_boc: &[u8]) -> String {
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
    format!("ton://transfer/{}?amount={amount}&bin={enc}", to_friendly(to, true, is_testnet(network)))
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
    fn deprecated_pools_are_never_canonical_and_say_so() {
        let canonical: Vec<_> = DENOMINATIONS.iter().map(|d| canonical_address(Network::Testnet, *d)).collect();
        for d in DEPRECATED_POOLS {
            let a = parse_address(d.address).unwrap().address;
            if canonical.contains(&a) {
                // v2.1 while its keys are still active: not deprecated in this build.
                assert!(deprecated_pool(Network::Testnet, &a).is_none());
                assert_eq!(d.tag, Some(V21_TAG));
                continue;
            }
            assert_eq!(deprecated_pool(Network::Testnet, &a).unwrap().address, d.address);
            let m = deprecated_message(d);
            assert!(m.contains("deprecated") && m.contains("INSECURE") && m.contains(d.version), "{m}");
        }
        for a in &canonical {
            assert!(deprecated_pool(Network::Testnet, a).is_none());
        }
    }

    #[test]
    fn mainnet_and_testnet_pools_never_share_an_address() {
        // Different key sets, so different pool code: no address is canonical on both networks.
        let t: Vec<_> = DENOMINATIONS.iter().map(|d| canonical_address(Network::Testnet, *d)).collect();
        let m: Vec<_> = DENOMINATIONS.iter().map(|d| canonical_address(Network::Mainnet, *d)).collect();
        assert_ne!(pool_code(Network::Testnet).hash(), pool_code(Network::Mainnet).hash());
        for a in &m {
            assert!(!t.contains(a));
            // Mainnet has no deprecated pools; a mainnet pool is never named deprecated.
            assert!(deprecated_pool(Network::Mainnet, a).is_none());
        }
        for d in DEPRECATED_POOLS {
            let a = parse_address(d.address).unwrap().address;
            assert!(deprecated_pool(Network::Mainnet, &a).is_none());
        }
        // Friendly addresses: test-only flag on testnet only.
        assert!(transfer_link(Network::Testnet, &t[0], 1, &[0]).starts_with("ton://transfer/kQ"));
        assert!(transfer_link(Network::Mainnet, &m[0], 1, &[0]).starts_with("ton://transfer/EQ"));
    }

    #[test]
    fn older_testnet_pools_are_no_longer_accepted() {
        // v1 (spec §22, before the refund) and v2 (spec §26, fixed fee) run older code: neither
        // is a canonical pool of this client any more (CL4).
        let v1 = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
        let v2 = parse_address("kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_").unwrap().address;
        for d in DENOMINATIONS {
            assert_ne!(canonical_address(Network::Testnet, d), v1);
            assert_ne!(canonical_address(Network::Testnet, d), v2);
        }
        // One pool per denomination, all different.
        let mut all: Vec<_> = DENOMINATIONS.iter().map(|d| canonical_address(Network::Testnet, *d)).collect();
        all.sort_by_key(|a| a.hash);
        all.dedup();
        assert_eq!(all.len(), DENOMINATIONS.len());
    }

    /// `getWithdrawMinValue` of the canonical pool at the emulator's (and today's testnet) prices.
    const MIN_TODAY: u128 = 43_146_672;

    #[test]
    fn relayer_fee_is_the_floor_for_every_pool() {
        let ton = 1_000_000_000u128;
        let fee = |d| relayer_fee(d, MIN_TODAY).unwrap();
        // 0.05 TON at today's prices, whatever the denomination (no share of the amount).
        for d in DENOMINATIONS {
            assert_eq!(fee(d), 50_000_000, "{d}");
        }
        assert_eq!(fee(20 * ton), 50_000_000);
        assert_eq!(fee(10_000_000), 10_000_000); // never more than the denomination
        for d in DENOMINATIONS {
            for min in [1, MIN_TODAY, MAX_WITHDRAW_MIN] {
                assert!(relayer_fee(d, min).unwrap() <= d);
                assert_eq!(relayer_fee(d, min), relayer_fee_floor(min), "{d} {min}");
            }
        }
    }

    #[test]
    fn relayer_fee_floor_follows_gas_prices() {
        // Today: 0.0431 TON + 15 % = 0.0496, rounded up to 0.05 TON.
        assert_eq!(relayer_fee_floor(MIN_TODAY), Some(50_000_000));
        // Every floor covers the withdrawal with at least 15 % and is a whole 0.01 TON.
        for min in [1, 9_999_999, 43_478_260, 43_478_261, MIN_TODAY * 12 / 10, MIN_TODAY * 3, MAX_WITHDRAW_MIN] {
            let f = relayer_fee_floor(min).unwrap();
            assert!(f * 100 >= min * 115, "{min}");
            assert!(f * 100 < min * 115 + 100 * RELAYER_FEE_STEP, "{min}");
            assert_eq!(f % RELAYER_FEE_STEP, 0, "{min}");
        }
        // Boundary of the rounding: 0.05 TON covers a minimum up to 43 478 260.
        assert_eq!(relayer_fee_floor(43_478_260), Some(50_000_000));
        assert_eq!(relayer_fee_floor(43_478_261), Some(60_000_000));
        // Gas 20 % dearer: the floor moves to 0.06 TON, a 1 TON pool's fee with it.
        assert_eq!(relayer_fee(1_000_000_000, MIN_TODAY * 12 / 10), Some(60_000_000));
        // 3 times the prices (minimum 0.0683 TON in spec §18, about 0.129 here): 0.15 TON.
        assert_eq!(relayer_fee_floor(MIN_TODAY * 3), Some(150_000_000));
        // At the highest accepted minimum every pool pays the same 0.23 TON.
        assert_eq!(relayer_fee(1_000_000_000_000, MAX_WITHDRAW_MIN), Some(230_000_000));
    }

    #[test]
    fn relayer_fee_refuses_a_minimum_out_of_range() {
        // An RPC server reporting an absurd minimum cannot inflate the fee (RL12).
        for bad in [0, MAX_WITHDRAW_MIN + 1, u128::MAX / 200, u128::MAX] {
            assert_eq!(relayer_fee_floor(bad), None, "{bad}");
            assert_eq!(relayer_fee(1_000_000_000, bad), None, "{bad}");
        }
        assert_eq!(relayer_fee_floor(MAX_WITHDRAW_MIN), Some(230_000_000));
    }

    #[test]
    fn only_listed_denominations_are_settings() {
        assert_eq!(parse_denomination("1000000000"), Some(1_000_000_000));
        assert_eq!(parse_denomination("50000000000"), Some(50_000_000_000));
        assert_eq!(parse_denomination("1000000000000"), Some(1_000_000_000_000));
        for bad in ["", "1", "100000000", "2000000000", "1e9", "-1000000000", " 1000000000x"] {
            assert_eq!(parse_denomination(bad), None, "{bad}");
        }
    }

    #[test]
    fn link_format() {
        let to = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
        let body = [0xfbu8, 0xff, 0x00];
        let link = transfer_link(Network::Testnet, &to, 1_300_000_000, &body);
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
