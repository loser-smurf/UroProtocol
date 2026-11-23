//! The pools this client accepts: exactly the pool code embedded below with the working
//! parameters (depth 20, history 30, 4 levels per step). A pool at any other address (other
//! code, a planted tree, other parameters) is refused before anything is built for it
//! (threat model P1, CL4).

use common::note::TonAddress;
use common::ton_address::{base64_encode, to_friendly};
use common::ton_cell::{Cell, PoolParams, parse_boc, pool_address};

use crate::CliError;
use crate::chain::Chain;

/// Pool code this client was built with (`npm run gen:withdraw`). Its verification key is the
/// INSECURE fixed-seed one that `withdraw::insecure_setup` reproduces.
pub const POOL_CODE_BOC: &[u8] = include_bytes!("../../../circuits/withdraw/artifacts/pool_code.boc");

/// Tree depth of every accepted pool (matches the verification key).
pub const DEPTH: usize = 20;
/// Roots history of every accepted pool.
pub const HISTORY_SIZE: u8 = 30;
/// Insertion levels per transaction of every accepted pool.
pub const LEVELS_PER_STEP: u8 = 4;

/// The embedded pool code.
pub fn pool_code() -> Cell {
    parse_boc(POOL_CODE_BOC).expect("committed pool code is a valid BOC")
}

/// Address of the canonical pool with these amounts.
pub fn canonical_address(denomination: u128, deposit_fee: u128) -> TonAddress {
    let params = PoolParams {
        denomination,
        deposit_fee,
        depth: DEPTH as u8,
        history_size: HISTORY_SIZE,
        levels_per_step: LEVELS_PER_STEP,
    };
    pool_address(&pool_code(), 0, &params)
}

/// A pool that passed [`verify_pool`].
#[derive(Clone, Copy, Debug)]
pub struct PoolInfo {
    /// Its address.
    pub address: TonAddress,
    /// Nanoton per deposit and withdrawal.
    pub denomination: u128,
    /// Nanoton added to each deposit.
    pub deposit_fee: u128,
}

/// Reads the pool's amounts and checks that its address is the canonical one for them.
pub fn verify_pool(chain: &dyn Chain, address: &TonAddress) -> Result<PoolInfo, CliError> {
    let one = |method: &str| -> Result<u128, CliError> {
        let stack = chain.get_method(address, method, &[])?;
        match stack.as_slice() {
            [n] => n.as_u128(),
            _ => Err(CliError::new(format!("get-method {method} returned {} values", stack.len()))),
        }
    };
    let denomination = one("getDenomination")?;
    let deposit_fee = one("getDepositFee")?;
    if canonical_address(denomination, deposit_fee) != *address {
        return Err(CliError::new(
            "this is not a pool this client accepts: its address does not match the embedded pool code \
             and parameters (other code, other parameters, or a planted tree)",
        ));
    }
    Ok(PoolInfo { address: *address, denomination, deposit_fee })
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
    fn the_first_testnet_pool_is_no_longer_accepted() {
        // The pool deployed on 2026-11-23 (spec §22) runs the code before the fee refund
        // (spec §26): it is not the canonical pool of this client any more, so the client
        // refuses it (CL4). It holds no unspent notes.
        let v1 = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
        assert_ne!(canonical_address(1_000_000_000, 300_000_000), v1);
        // The canonical address still depends on every parameter.
        assert_ne!(canonical_address(1_000_000_000, 300_000_000), canonical_address(1_000_000_000, 300_000_001));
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
