#!/bin/sh
# Deploys every canonical testnet v2 pool (1, 10, 50, 100 and 1000 TON) from the Acton wallet
# "deployer-testnet-v2" (spec §1b). TESTNET ONLY.
#
#   sh scripts/deploy_testnet_v2.sh                 # checks + emulation of each deploy, nothing sent
#   sh scripts/deploy_testnet_v2.sh --net testnet   # checks + real deploys (only on the owner's "deploy")
#
# Refuses unless every link from the keys to the deployed code holds:
#   1. keys/ACTIVE names testnet-v2 for testnet and keys/testnet-v2 matches its keys.sha256 (and the VK is the PK's);
#   2. the verifier regenerated from that VK equals contracts/withdraw_verifier.tolk (invariant 7);
#   3. the pool code rebuilt now equals circuits/withdraw/artifacts/pool_code_testnet.boc, which records
#      that it was built from that VK (pool_code_testnet.keys);
#   4. the clients pin the same set (cargo test: the_clients_use_the_active_key_set);
#   5. the working tree is clean (what is deployed is a commit).
# After a real deploy: writes deployments/testnet.json and checks each pool's code on chain.
set -eu
cd "$(dirname "$0")/.."
# npm tools (export-ton-verifier) also when run directly, not through npm run.
PATH="$PWD/node_modules/.bin:$PATH"
NET=""
case "${1:-}" in
    "") ;;
    --net) [ "${2:-}" = testnet ] || { echo "only --net testnet" >&2; exit 1; }; NET="--net testnet" ;;
    *) echo "usage: sh scripts/deploy_testnet_v2.sh [--net testnet]" >&2; exit 1 ;;
esac
fail() { echo "deploy_testnet_v2: $1" >&2; exit 1; }

grep -qx 'testnet testnet-v2' keys/ACTIVE || fail "keys/ACTIVE does not name testnet-v2 for testnet"
cargo run -q --release -p withdraw --bin withdraw-export -- check-keys keys/testnet-v2
VK_SHA=$(sed -n 's/^\([0-9a-f]\{64\}\)  withdraw_vk.json$/\1/p' keys/testnet-v2/keys.sha256)
[ "$(cat circuits/withdraw/artifacts/pool_code_testnet.keys)" = "testnet-v2 $VK_SHA" ] || fail "pool_code_testnet.boc was not built from keys/testnet-v2"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export-ton-verifier keys/testnet-v2/withdraw_vk.json "$tmp/withdraw_verifier.tolk" --force >/dev/null
cmp -s "$tmp/withdraw_verifier.tolk" contracts/withdraw_verifier.tolk || fail "contracts/withdraw_verifier.tolk is not export-ton-verifier's output for the VK"
acton build Pool >/dev/null
node -e "require('fs').writeFileSync('$tmp/pool_code.boc', Buffer.from(require('./build/Pool.json').code_boc64, 'base64'))"
cmp -s "$tmp/pool_code.boc" circuits/withdraw/artifacts/pool_code_testnet.boc || fail "the pool code built now differs from pool_code_testnet.boc"
cargo test -q -p prover --test prover the_clients_use_the_active_key_set_of_each_network >/dev/null || fail "the clients do not pin keys/testnet-v2"
[ -z "$(git status --porcelain)" ] || fail "the working tree is not clean: deploy a commit"
echo "checks passed: keys/testnet-v2 ($VK_SHA) -> verifier -> pool code -> clients"

for d in 1000000000 10000000000 50000000000 100000000000 1000000000000; do
    echo "--- pool $d nanoton"
    # shellcheck disable=SC2086
    acton script scripts/deploy_pool.tolk $NET "$d"
done

if [ -n "$NET" ]; then
    mkdir -p deployments
    cargo run -q -p cli --bin tonpool-deployment -- testnet manifest > deployments/testnet.json
    echo "wrote deployments/testnet.json"
    cargo run -q -p cli --bin tonpool-deployment -- testnet verify
fi
