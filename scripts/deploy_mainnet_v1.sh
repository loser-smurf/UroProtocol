#!/bin/sh
# Deploys every canonical MAINNET v1 pool (1, 10, 50, 100 and 1000 TON). REAL FUNDS: the code is
# not audited and the keys come from the owner's solo setup, not an MPC ceremony (spec §1b).
#
#   sh scripts/deploy_mainnet_v1.sh                              # checks + emulation, nothing sent
#   sh scripts/deploy_mainnet_v1.sh --net mainnet --tonconnect   # real deploys, each approved in
#                                                                # the owner's wallet (TON Connect)
#
# Refuses unless every link from the keys to the deployed code holds:
#   1. keys/ACTIVE names mainnet-v1 for mainnet, and keys/mainnet-v1 matches its keys.sha256
#      (and the VK is the PK's);
#   2. the verifier regenerated from that VK equals artifacts/withdraw_verifier_mainnet.tolk
#      (invariant 7), and the pool code rebuilt with it equals artifacts/pool_code_mainnet.boc,
#      which records that it was built from that VK (pool_code_mainnet.keys);
#   3. the clients pin the same set (cargo test), and the working tree is clean.
# The mainnet verifier is in contracts/ only while this runs; the testnet one is put back after.
# After a real deploy: writes deployments/mainnet.json and checks each pool's code on chain.
set -eu
cd "$(dirname "$0")/.."
PATH="$PWD/node_modules/.bin:$PATH"
NET=""
case "$*" in
    "") ;;
    "--net mainnet --tonconnect") NET="--net mainnet --tonconnect" ;;
    *) echo "usage: sh scripts/deploy_mainnet_v1.sh [--net mainnet --tonconnect]" >&2; exit 1 ;;
esac
fail() { echo "deploy_mainnet_v1: $1" >&2; exit 1; }
A=circuits/withdraw/artifacts

grep -qx 'mainnet mainnet-v1' keys/ACTIVE || fail "keys/ACTIVE does not name mainnet-v1 for mainnet"
cargo run -q --release -p withdraw --bin withdraw-export -- check-keys keys/mainnet-v1
VK_SHA=$(sed -n 's/^\([0-9a-f]\{64\}\)  withdraw_vk.json$/\1/p' keys/mainnet-v1/keys.sha256)
[ "$(cat $A/pool_code_mainnet.keys)" = "mainnet-v1 $VK_SHA" ] || fail "pool_code_mainnet.boc was not built from keys/mainnet-v1"
cargo test -q -p prover --test prover the_clients_use_the_active_key_set_of_each_network >/dev/null ||
    fail "the clients do not pin keys/mainnet-v1"
[ -z "$(git status --porcelain)" ] || fail "the working tree is not clean: deploy a commit"

tmp=$(mktemp -d)
restore() {
    git checkout -q -- contracts/withdraw_verifier.tolk
    rm -rf "$tmp"
}
trap restore EXIT
# sh runs the EXIT trap on exit only, not when a signal kills it: turn Ctrl+C and kill into an
# exit, so the testnet verifier is always put back.
trap 'exit 130' INT TERM HUP
export-ton-verifier keys/mainnet-v1/withdraw_vk.json "$tmp/withdraw_verifier.tolk" --force >/dev/null
cmp -s "$tmp/withdraw_verifier.tolk" $A/withdraw_verifier_mainnet.tolk ||
    fail "withdraw_verifier_mainnet.tolk is not export-ton-verifier's output for the mainnet VK"
cp "$tmp/withdraw_verifier.tolk" contracts/withdraw_verifier.tolk
acton build Pool >/dev/null
node -e "require('fs').writeFileSync('$tmp/pool_code.boc', Buffer.from(require('./build/Pool.json').code_boc64, 'base64'))"
cmp -s "$tmp/pool_code.boc" $A/pool_code_mainnet.boc || fail "the mainnet pool code built now differs from pool_code_mainnet.boc"
echo "checks passed: keys/mainnet-v1 ($VK_SHA) -> verifier -> pool code -> clients"

for d in 1000000000 10000000000 50000000000 100000000000 1000000000000; do
    echo "--- mainnet pool $d nanoton"
    # shellcheck disable=SC2086
    acton script scripts/deploy_pool_mainnet.tolk $NET "$d"
done

if [ -n "$NET" ]; then
    restore
    trap - EXIT INT TERM HUP
    mkdir -p deployments
    cargo run -q -p cli --bin tonpool-deployment -- mainnet manifest > deployments/mainnet.json
    echo "wrote deployments/mainnet.json"
    cargo run -q -p cli --bin tonpool-deployment -- mainnet verify
fi
