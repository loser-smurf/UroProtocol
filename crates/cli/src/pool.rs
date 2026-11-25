//! The canonical pool ([`poolsync::pool`]) and its check against the chain.

use common::note::{Network, TonAddress};
pub use poolsync::pool::*;

use crate::CliError;
use crate::chain::Chain;

/// Largest gas and storage part of a deposit a client accepts (about 3× today's 0.16 TON).
pub const MAX_DEPOSIT_GAS: u128 = 500_000_000;

/// A pool that passed [`verify_pool`].
#[derive(Clone, Copy, Debug)]
pub struct PoolInfo {
    /// Its address.
    pub address: TonAddress,
    /// Nanoton per deposit and withdrawal.
    pub denomination: u128,
    /// Exactly what a deposit must carry right now (`getDepositValue`, spec §30).
    pub deposit_value: u128,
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
    if !DENOMINATIONS.contains(&denomination) || canonical_address(Network::Testnet, denomination) != *address {
        return Err(CliError::new(
            "this is not a pool this client accepts: its address does not match the embedded pool code \
             and parameters (other code, other parameters, or a planted tree)",
        ));
    }
    let deposit_value = one("getDepositValue")?;
    // The contract computes it from the network's prices; an API that answers more than
    // denomination + MAX_DEPOSIT_GAS is lying or the prices are absurd: refuse (fail closed).
    if deposit_value <= denomination || deposit_value - denomination > MAX_DEPOSIT_GAS {
        return Err(CliError::new("the pool's deposit value is outside the expected range"));
    }
    Ok(PoolInfo { address: *address, denomination, deposit_value })
}
