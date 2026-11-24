#!/bin/sh
# Switches every client and the pool code to a withdraw key set (spec §1b):
#
#   sh scripts/switch_keys.sh testnet-v2
#
# Edits the three places that name the set (keys/ACTIVE, crates/prover/src/lib.rs,
# app/src/lib/worker.ts), then regenerates the verifier, the pool code and the test proofs from
# its verification key (scripts/gen_withdraw.sh). Run the full test suite afterwards.
set -eu
cd "$(dirname "$0")/.."
SET="${1:-}"
case "$SET" in
    insecure-test | testnet-v2) ;;
    *) echo "usage: sh scripts/switch_keys.sh testnet-v2 | insecure-test" >&2; exit 1 ;;
esac
cargo run -q --release -p withdraw --bin withdraw-export -- check-keys "keys/$SET"
OLD=$(tr -d '[:space:]' < keys/ACTIVE)
printf '%s\n' "$SET" > keys/ACTIVE
sed -i.bak \
    -e "s|^pub const KEY_SET: &str = \"$OLD\";|pub const KEY_SET: \&str = \"$SET\";|" \
    -e "s|keys/$OLD/keys.sha256|keys/$SET/keys.sha256|" \
    -e "s|keys/$OLD/withdraw_pk.bin|keys/$SET/withdraw_pk.bin|" \
    crates/prover/src/lib.rs
sed -i.bak -e "s|keys/$OLD/withdraw_pk.bin?url|keys/$SET/withdraw_pk.bin?url|" app/src/lib/worker.ts
rm -f crates/prover/src/lib.rs.bak app/src/lib/worker.ts.bak
grep -q "pub const KEY_SET: &str = \"$SET\";" crates/prover/src/lib.rs || { echo "crates/prover/src/lib.rs not switched" >&2; exit 1; }
sh scripts/gen_withdraw.sh
echo "switched from $OLD to $SET; now run: cargo test --workspace && acton test && sh scripts/check_repo.sh"
