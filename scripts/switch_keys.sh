#!/bin/sh
# Switches one network's clients and pool code to another withdraw key set (spec §1b):
#
#   sh scripts/switch_keys.sh testnet testnet-v3
#
# Edits the places that name the set (keys/ACTIVE, crates/prover/src/lib.rs, app/src/lib/worker.ts),
# then regenerates both networks' verifiers and pool code and the test proofs
# (scripts/gen_withdraw.sh). Run the full test suite afterwards.
set -eu
cd "$(dirname "$0")/.."
NET="${1:-}"
SET="${2:-}"
case "$NET" in
    testnet) CONST=TESTNET_KEY_SET ;;
    mainnet) CONST=MAINNET_KEY_SET ;;
    *) echo "usage: sh scripts/switch_keys.sh <testnet|mainnet> <key set>" >&2; exit 1 ;;
esac
case "$SET" in
    "" | *[!a-z0-9-]*) echo "usage: sh scripts/switch_keys.sh <testnet|mainnet> <key set>" >&2; exit 1 ;;
esac
[ "$SET" != insecure-test ] || { echo "the INSECURE test keys are never active" >&2; exit 1; }
cargo run -q --release -p withdraw --bin withdraw-export -- check-keys "keys/$SET"
OLD=$(sed -n "s/^$NET \([a-z0-9-]*\)$/\1/p" keys/ACTIVE)
[ -n "$OLD" ] || { echo "keys/ACTIVE names no set for $NET" >&2; exit 1; }
sed -i.bak -e "s|^$NET $OLD\$|$NET $SET|" keys/ACTIVE
sed -i.bak \
    -e "s|^pub const $CONST: &str = \"$OLD\";|pub const $CONST: \&str = \"$SET\";|" \
    -e "s|keys/$OLD/keys.sha256|keys/$SET/keys.sha256|" \
    -e "s|keys/$OLD/withdraw_pk.bin|keys/$SET/withdraw_pk.bin|" \
    crates/prover/src/lib.rs
sed -i.bak -e "s|keys/$OLD/withdraw_pk.bin?url|keys/$SET/withdraw_pk.bin?url|" app/src/lib/worker.ts
rm -f keys/ACTIVE.bak crates/prover/src/lib.rs.bak app/src/lib/worker.ts.bak
grep -q "pub const $CONST: &str = \"$SET\";" crates/prover/src/lib.rs || { echo "crates/prover/src/lib.rs not switched" >&2; exit 1; }
sh scripts/gen_withdraw.sh
echo "$NET switched from $OLD to $SET; now run: cargo test --workspace && acton test && sh scripts/check_repo.sh"
