//! The canonical pool ([`poolsync::pool`]) and its check against the chain.

use common::note::TonAddress;
pub use poolsync::pool::*;

use crate::CliError;
use crate::chain::Chain;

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
