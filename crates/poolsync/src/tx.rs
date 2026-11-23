//! Transactions as toncenter v2 returns them (`ext.transaction`), and get-method numbers.

use common::note::TonAddress;
use common::ton_address::{base64_decode, parse_address};
use common::ton_cell::{Cell, parse_boc};
use serde_json::Value;

use crate::Error as CliError;

/// A message as the client needs it.
#[derive(Clone, Debug)]
pub struct Msg {
    /// Sender (`None` for external messages).
    pub source: Option<TonAddress>,
    /// Destination (`None` for external-out messages, e.g. logs).
    pub destination: Option<TonAddress>,
    /// Body, if it is a raw BOC that parses. Text comments and unparsable bodies are `None`.
    pub body: Option<Cell>,
}

/// A transaction of the pool.
#[derive(Clone, Debug)]
pub struct Tx {
    /// Logical time.
    pub lt: u64,
    /// Unix time.
    pub utime: u64,
    /// Inbound message.
    pub in_msg: Option<Msg>,
    /// Outbound messages.
    pub out_msgs: Vec<Msg>,
}

/// An integer from a get-method's stack (up to 256 bits, with sign).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Num {
    /// Sign.
    pub negative: bool,
    /// Magnitude, big-endian.
    pub magnitude: [u8; 32],
}

impl Num {
    /// Non-negative value that fits in a `u128`.
    pub fn as_u128(&self) -> Result<u128, CliError> {
        if self.negative || self.magnitude[..16].iter().any(|&b| b != 0) {
            return Err(CliError::new("get-method returned an out-of-range number"));
        }
        Ok(u128::from_be_bytes(self.magnitude[16..].try_into().expect("16 bytes")))
    }

    /// TVM boolean: -1 true, 0 false, anything else is an error.
    pub fn as_bool(&self) -> Result<bool, CliError> {
        let one = self.magnitude[..31].iter().all(|&b| b == 0) && self.magnitude[31] == 1;
        let zero = self.magnitude.iter().all(|&b| b == 0);
        match (self.negative, one, zero) {
            (true, true, _) => Ok(true),
            (_, _, true) => Ok(false),
            _ => Err(CliError::new("get-method returned a non-boolean")),
        }
    }

    /// Parses `0x…`, `-0x…` or decimal.
    pub fn parse(s: &str) -> Result<Num, CliError> {
        let bad = || CliError::new("get-method returned a malformed number");
        let (negative, rest) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let mut magnitude = [0u8; 32];
        if let Some(hex) = rest.strip_prefix("0x") {
            if hex.is_empty() || hex.len() > 64 {
                return Err(bad());
            }
            let padded = format!("{hex:0>64}");
            for i in 0..32 {
                magnitude[i] = u8::from_str_radix(&padded[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
            }
        } else {
            if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            for d in rest.bytes() {
                let mut carry = u32::from(d - b'0');
                for byte in magnitude.iter_mut().rev() {
                    let v = u32::from(*byte) * 10 + carry;
                    *byte = v as u8;
                    carry = v >> 8;
                }
                if carry != 0 {
                    return Err(bad());
                }
            }
        }
        Ok(Num { negative, magnitude })
    }
}

fn parse_addr_field(v: &Value) -> Result<Option<TonAddress>, CliError> {
    match v.as_str() {
        None | Some("") => Ok(None),
        Some(s) => parse_address(s)
            .map(|p| Some(p.address))
            .map_err(|e| CliError::new(format!("toncenter returned a bad address: {e}"))),
    }
}

fn parse_msg(v: &Value) -> Result<Msg, CliError> {
    let body = match (v["msg_data"]["@type"].as_str(), v["msg_data"]["body"].as_str()) {
        (Some("msg.dataRaw"), Some(b64)) => base64_decode(b64).and_then(|b| parse_boc(&b).ok()),
        _ => None,
    };
    Ok(Msg { source: parse_addr_field(&v["source"])?, destination: parse_addr_field(&v["destination"])?, body })
}

/// Parses one toncenter `ext.transaction`.
pub fn parse_tx(v: &Value) -> Result<Tx, CliError> {
    let bad = || CliError::new("toncenter returned a malformed transaction");
    let lt = v["transaction_id"]["lt"].as_str().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    let utime = v["utime"].as_u64().ok_or_else(bad)?;
    let in_msg = if v["in_msg"].is_object() { Some(parse_msg(&v["in_msg"])?) } else { None };
    let out_msgs = v["out_msgs"].as_array().ok_or_else(bad)?.iter().map(parse_msg).collect::<Result<_, _>>()?;
    Ok(Tx { lt, utime, in_msg, out_msgs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_toncenter() {
        let root = Num::parse("0x20d28a5b7104db7da640ad27394f71cb2731e524d3a316e45cdddd5d50beae74").unwrap();
        assert_eq!(root.magnitude[0], 0x20);
        assert_eq!(Num::parse("0x3b9aca00").unwrap().as_u128().unwrap(), 1_000_000_000);
        assert_eq!(Num::parse("1000000000").unwrap().as_u128().unwrap(), 1_000_000_000);
        assert!(Num::parse("-0x1").unwrap().as_bool().unwrap());
        assert!(!Num::parse("0x0").unwrap().as_bool().unwrap());
        assert!(Num::parse("0x2").unwrap().as_bool().is_err());
        assert!(Num::parse("-0x1").unwrap().as_u128().is_err());
        for bad in ["", "0x", "0xzz", "12a", &format!("0x{}", "f".repeat(65))] {
            assert!(Num::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn transaction_from_toncenter() {
        // Shape of a real testnet transaction of the pool: a text-comment transfer, bounced.
        let v: Value = serde_json::from_str(
            r#"{"@type":"ext.transaction","utime":1795414792,
            "transaction_id":{"@type":"internal.transactionId","lt":"111579566000003","hash":"x"},
            "in_msg":{"source":"EQCxEal2I247XpkKJQQGCYvmDqfBokLNQFWndLEG2rlo5yfJ",
                "destination":"EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL","value":"1000000",
                "msg_data":{"@type":"msg.dataText","text":"R2V0"}},
            "out_msgs":[{"source":"EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL",
                "destination":"EQCxEal2I247XpkKJQQGCYvmDqfBokLNQFWndLEG2rlo5yfJ","value":"839599",
                "msg_data":{"@type":"msg.dataRaw",
                "body":"te6cckEBAQEAJgAASP////8AAAAAR2V0IDMwMCB0ZXN0bmV0IFRPTiB8IFRHOiBAdCV7ZnM=","init_state":""}}]}"#,
        )
        .unwrap();
        let tx = parse_tx(&v).unwrap();
        assert_eq!((tx.lt, tx.utime), (111_579_566_000_003, 1_795_414_792));
        assert!(tx.in_msg.as_ref().unwrap().body.is_none()); // text comment
        let pool = parse_address("EQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoVgL").unwrap().address;
        assert_eq!(tx.in_msg.unwrap().destination, Some(pool));
        let bounce = tx.out_msgs[0].body.as_ref().unwrap();
        assert_eq!(bounce.parser().uint(32).unwrap(), 0xffff_ffff);
    }
}
