//! The browser's path (`historyFromTransactions` -> `checkHistory`) on the first testnet pool's
//! real history (public chain data, no secrets).

use common::ton_address::parse_address;
use poolsync::check::check;
use poolsync::client::history_from_transactions;
use poolsync::snapshot::{from_json, to_json};

#[test]
fn toncenter_json_to_checked_history() {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../cli/tests/fixtures/testnet_pool_transactions.json")).unwrap();
    let txs = serde_json::to_string(&json["result"]).unwrap();
    let v1 = parse_address("kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB").unwrap().address;
    let h = history_from_transactions(&txs, &v1).unwrap();
    assert_eq!((h.deposits.len(), h.spent.len()), (1, 1));
    // Through the snapshot format and back, as the worker does.
    assert_eq!(from_json(&to_json(&v1, &h), &v1).unwrap(), h);
    let root = common::field::from_hex("0x6a41a81b5141fcacfd908eff0ee152d8e385d691d3a45a05eee33404c41f19c9").unwrap();
    let mut never = |_: &_| -> Result<bool, poolsync::Error> { panic!("not behind") };
    let c = check(&h, 1, root, &mut never).unwrap();
    assert!(c.current && c.completed == 1);
    // A wrong root or another leaf count is refused.
    assert!(check(&h, 1, common::field::from_hex(&format!("0x{}", "11".repeat(32))).unwrap(), &mut never).is_err());
    assert!(check(&h, 0, root, &mut never).is_err());
    // A transaction listed twice is refused (the browser dedupes pages before).
    let arr = json["result"].as_array().unwrap();
    let doubled = serde_json::to_string(&[arr.clone(), vec![arr[0].clone()]].concat()).unwrap();
    assert!(history_from_transactions(&doubled, &v1).is_err());
}
