//! The committed vectors must equal what the code produces now, and the binary companions
//! must hold the same data as the JSON files.

use std::path::PathBuf;

use common::field::from_hex;
use common::merkle::MerklePath;
use common::poseidon;
use serde_json::Value;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("vectors")
}

#[test]
fn committed_vectors_are_current() {
    for (name, bytes) in common::vectors::all_files() {
        let committed =
            std::fs::read(dir().join(&name)).unwrap_or_else(|e| panic!("{name}: {e}; run `npm run gen:vectors`"));
        assert!(committed == bytes, "{name} is stale; run `npm run gen:vectors`");
    }
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir().join(name)).unwrap()).unwrap()
}

fn fr(v: &Value) -> ark_bls12_381::Fr {
    from_hex(v.as_str().unwrap()).unwrap()
}

/// Minimal reader for the binary layout, independent of the writer.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u8(&mut self) -> usize {
        let v = self.0[0];
        self.0 = &self.0[1..];
        v.into()
    }
    fn u16(&mut self) -> usize {
        let v = u16::from_be_bytes([self.0[0], self.0[1]]);
        self.0 = &self.0[2..];
        v.into()
    }
    fn hex(&mut self) -> String {
        let (head, rest) = self.0.split_at(32);
        self.0 = rest;
        let mut s = String::from("0x");
        for b in head {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }
    fn expect(&mut self, v: &Value) {
        assert_eq!(self.hex(), v.as_str().unwrap());
    }
}

#[test]
fn poseidon_json_is_self_consistent_and_matches_bin() {
    let j = json("poseidon.json");
    let bin = std::fs::read(dir().join("poseidon.bin")).unwrap();
    let mut r = Reader(&bin);
    assert_eq!(r.u8(), 1);
    assert_eq!(r.u8(), 3);
    assert_eq!(r.u8(), 8);
    assert_eq!(r.u8(), 57);
    for row in j["round_constants"].as_array().unwrap() {
        row.as_array().unwrap().iter().for_each(|x| r.expect(x));
    }
    for row in j["mds"].as_array().unwrap() {
        row.as_array().unwrap().iter().for_each(|x| r.expect(x));
    }
    let perms = j["permutation"].as_array().unwrap();
    assert_eq!(r.u8(), perms.len());
    for p in perms {
        let input: Vec<_> = p["input"].as_array().unwrap().iter().map(fr).collect();
        let out = poseidon::permute([input[0], input[1], input[2]]);
        for (k, x) in p["output"].as_array().unwrap().iter().enumerate() {
            assert_eq!(fr(x), out[k]);
        }
        p["input"].as_array().unwrap().iter().for_each(|x| r.expect(x));
        p["output"].as_array().unwrap().iter().for_each(|x| r.expect(x));
    }
    let hashes = j["hashes"].as_array().unwrap();
    assert_eq!(r.u8(), hashes.len());
    for h in hashes {
        let tag = h["tag"].as_u64().unwrap();
        let (a, b) = (fr(&h["a"]), fr(&h["b"]));
        let expected = match h["domain"].as_str().unwrap() {
            "commitment" => poseidon::commitment(a, b),
            "nullifier" => {
                assert_eq!(b, ark_bls12_381::Fr::from(0u64));
                poseidon::nullifier_hash(a)
            }
            "node" => poseidon::node(a, b),
            other => panic!("unknown domain {other}"),
        };
        assert_eq!(fr(&h["output"]), expected);
        assert_eq!(r.u8() as u64, tag);
        r.expect(&h["a"]);
        r.expect(&h["b"]);
        r.expect(&h["output"]);
    }
    assert!(r.0.is_empty(), "trailing bytes in poseidon.bin");
}

#[test]
fn merkle_json_is_self_consistent_and_matches_bin() {
    let j = json("merkle_depth4.json");
    let depth = j["depth"].as_u64().unwrap() as usize;
    let bin = std::fs::read(dir().join("merkle_depth4.bin")).unwrap();
    let mut r = Reader(&bin);
    assert_eq!(r.u8(), 1);
    assert_eq!(r.u8(), depth);
    assert_eq!(r.u8() as u64, j["root_history_size"].as_u64().unwrap());
    let deposits = j["deposits"].as_array().unwrap();
    assert_eq!(r.u16(), deposits.len());
    assert_eq!(deposits.len() as u64, j["capacity"].as_u64().unwrap());
    r.expect(&j["initial_root"]);
    j["zeros"].as_array().unwrap().iter().for_each(|x| r.expect(x));

    for (i, d) in deposits.iter().enumerate() {
        // Recompute every derived value from the fake note.
        let (n, s) = (fr(&d["nullifier"]), fr(&d["secret"]));
        assert_eq!(fr(&d["commitment"]), poseidon::commitment(n, s));
        assert_eq!(fr(&d["nullifier_hash"]), poseidon::nullifier_hash(n));
        let path = MerklePath {
            index: i as u64,
            siblings: d["path"]["siblings"].as_array().unwrap().iter().map(fr).collect(),
        };
        assert_eq!(d["path"]["index"].as_u64().unwrap(), i as u64);
        assert!(path.verify(fr(&d["commitment"]), fr(&d["root_after"]), depth));
        let bits: Vec<bool> = d["path"]["bits"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
        assert_eq!(bits, path.bits());

        for key in ["nullifier", "secret", "commitment", "nullifier_hash", "root_after"] {
            r.expect(&d[key]);
        }
        d["filled_subtrees_after"].as_array().unwrap().iter().for_each(|x| r.expect(x));
        d["path"]["siblings"].as_array().unwrap().iter().for_each(|x| r.expect(x));
    }
    r.expect(&j["final_root"]);
    let final_root = fr(&j["final_root"]);
    for (i, p) in j["final_paths"].as_array().unwrap().iter().enumerate() {
        let path = MerklePath { index: i as u64, siblings: p["siblings"].as_array().unwrap().iter().map(fr).collect() };
        assert!(path.verify(fr(&deposits[i]["commitment"]), final_root, depth));
        p["siblings"].as_array().unwrap().iter().for_each(|x| r.expect(x));
    }
    assert!(r.0.is_empty(), "trailing bytes in merkle_depth4.bin");
}

#[test]
fn ext_data_json_matches_bin_and_recomputes() {
    use common::ext_data::ExtData;
    use common::note::{Network, TonAddress};

    fn parse_addr(s: &str) -> TonAddress {
        let (wc, hex) = s.split_once(':').unwrap();
        let mut hash = [0u8; 32];
        for (i, b) in hash.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
        }
        TonAddress { workchain: wc.parse().unwrap(), hash }
    }

    let j = json("ext_data.json");
    let bin = std::fs::read(dir().join("ext_data.bin")).unwrap();
    let mut r = Reader(&bin);
    assert_eq!(r.u8(), 1);
    let cases = j["cases"].as_array().unwrap();
    assert_eq!(r.u8(), cases.len());
    for c in cases {
        let network = match c["network_global_id"].as_i64().unwrap() {
            -3 => Network::Testnet,
            -239 => Network::Mainnet,
            other => panic!("unknown network {other}"),
        };
        let d = ExtData::new(
            network,
            parse_addr(c["pool"].as_str().unwrap()),
            parse_addr(c["recipient"].as_str().unwrap()),
            parse_addr(c["relayer"].as_str().unwrap()),
            c["fee"].as_str().unwrap().parse().unwrap(),
        )
        .unwrap();
        let enc: String = d.encode().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(enc, c["encoding"].as_str().unwrap());
        assert_eq!(fr(&c["hash"]), d.hash());

        let (head, rest) = r.0.split_at(123);
        r.0 = rest;
        assert_eq!(head, d.encode().as_slice());
        r.expect(&c["hash"]);
    }
    assert!(r.0.is_empty(), "trailing bytes in ext_data.bin");
}

#[test]
fn committed_tolk_constants_are_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/poseidon_constants.tolk");
    let committed =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}; run `npm run gen:vectors`", path.display()));
    assert!(
        committed == common::vectors::tolk_constants(),
        "contracts/poseidon_constants.tolk is stale; run `npm run gen:vectors`"
    );
}
