//! The indexer's bundle of every pool (spec §25, format `tonpool-snapshot-v2`): read only as a
//! whole, strictly. Threat model IX10, IX11. Values are fake test data.

use ark_bls12_381::Fr;
use common::note::{Network, TonAddress};
use poolsync::history::{Deposit, History};
use poolsync::pool::{DENOMINATIONS, canonical_address};
use poolsync::snapshot::{BUNDLE_FORMAT, bundle_to_json, from_bundle_json, from_json, to_json};

fn history(seed: u64) -> History {
    History {
        deposits: vec![
            Deposit { commitment: Fr::from(seed), utime: 1_700_000_000, depositor: None },
            Deposit {
                commitment: Fr::from(seed + 1),
                utime: 1_700_000_100,
                depositor: Some(TonAddress { workchain: 0, hash: [7; 32] }),
            },
        ],
        spent: vec![Fr::from(seed + 100)],
    }
}

fn pools() -> Vec<(TonAddress, History)> {
    DENOMINATIONS
        .iter()
        .enumerate()
        .map(|(i, d)| (canonical_address(Network::Testnet, *d), history(10 * i as u64 + 1)))
        .collect()
}

#[test]
fn every_pool_reads_its_own_lists() {
    let all = pools();
    let json = bundle_to_json(&all);
    for (pool, h) in &all {
        assert_eq!(&from_bundle_json(&json, pool).unwrap(), h);
    }
    // An empty pool is listed with empty lists.
    let empty = History { deposits: vec![], spent: vec![] };
    let one = bundle_to_json(&[(all[0].0, empty.clone())]);
    assert_eq!(from_bundle_json(&one, &all[0].0).unwrap(), empty);
}

#[test]
fn a_pool_not_listed_is_an_error() {
    let all = pools();
    let json = bundle_to_json(&all[1..]);
    assert!(from_bundle_json(&json, &all[0].0).unwrap_err().0.contains("does not list this pool"));
}

#[test]
fn a_repeated_pool_rejects_the_bundle() {
    // Two lists for one pool: which one is true is undecidable, so neither is used.
    let all = pools();
    let json = bundle_to_json(&[all[0].clone(), (all[0].0, history(99))]);
    assert!(from_bundle_json(&json, &all[0].0).unwrap_err().0.contains("listed twice"));
    // Also when the user's pool is another one.
    let json = bundle_to_json(&[all[1].clone(), all[0].clone(), (all[0].0, history(99))]);
    assert!(from_bundle_json(&json, &all[1].0).is_err());
}

#[test]
fn more_entries_than_pools_reject_the_bundle() {
    let mut all = pools();
    all.push((TonAddress { workchain: 0, hash: [9; 32] }, history(500)));
    let json = bundle_to_json(&all);
    assert!(from_bundle_json(&json, &all[0].0).unwrap_err().0.contains("more pools"));
}

#[test]
fn a_bad_entry_of_another_pool_rejects_the_bundle() {
    let all = pools();
    let good = bundle_to_json(&all);
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    // A non-canonical field element (r + 0) in another pool's list.
    let r_hex = "0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001";
    v["pools"][1]["deposits"][0]["commitment"] = r_hex.into();
    assert!(from_bundle_json(&v.to_string(), &all[0].0).unwrap_err().0.contains("canonical"));
    // A repeated spent hash in another pool's list.
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    let h = v["pools"][2]["spent"][0].clone();
    v["pools"][2]["spent"].as_array_mut().unwrap().push(h);
    assert!(from_bundle_json(&v.to_string(), &all[0].0).is_err());
    // A bad pool address.
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["pools"][3]["pool"] = "not an address".into();
    assert!(from_bundle_json(&v.to_string(), &all[0].0).is_err());
}

#[test]
fn unknown_fields_and_formats_are_refused() {
    let all = pools();
    let good = bundle_to_json(&all);
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["extra"] = 1.into();
    assert!(from_bundle_json(&v.to_string(), &all[0].0).is_err());
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["pools"][0]["note"] = "x".into();
    assert!(from_bundle_json(&v.to_string(), &all[0].0).is_err());
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["format"] = "tonpool-snapshot-v3".into();
    assert!(from_bundle_json(&v.to_string(), &all[0].0).unwrap_err().0.contains("unknown format"));
    // A single-pool v1 snapshot is not a bundle, and a bundle is not a v1 snapshot.
    let v1 = to_json(&all[0].0, &all[0].1);
    assert!(from_bundle_json(&v1, &all[0].0).is_err());
    assert!(from_json(&good, &all[0].0).is_err());
    assert!(good.contains(BUNDLE_FORMAT));
}
