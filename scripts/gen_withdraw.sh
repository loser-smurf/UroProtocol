#!/bin/sh
# Regenerates everything that follows from the active withdraw key sets (keys/ACTIVE: one line
# "<network> <set>" per network, spec §1b):
#
# - per network: its verifier (export-ton-verifier, never edited by hand; invariant 7), the pool
#   code built with it (circuits/withdraw/artifacts/pool_code_<network>.boc) and a record of the
#   verification key it embeds (pool_code_<network>.keys); the mainnet verifier is also kept as
#   circuits/withdraw/artifacts/withdraw_verifier_mainnet.tolk;
# - contracts/withdraw_verifier.tolk ends as the TESTNET verifier: the Acton tests run on it;
# - the Acton test proofs (FAKE notes, seeded blinding) from the testnet set and pool code.
#
# It never generates keys: the INSECURE test set comes from `npm run gen:insecure-keys`, the
# production sets only from the owner's `gen-keys` (docs/testnet-launch.md).
set -eu
cd "$(dirname "$0")/.."
# npm tools (export-ton-verifier) also when run directly, not through npm run.
PATH="$PWD/node_modules/.bin:$PATH"
A=circuits/withdraw/artifacts

set_of() {
    s=$(sed -n "s/^$1 \([a-z0-9-]*\)$/\1/p" keys/ACTIVE)
    case "$s" in
        insecure-test | testnet-v2 | mainnet-v1) echo "$s" ;;
        *) echo "keys/ACTIVE: no valid key set for $1" >&2; exit 1 ;;
    esac
}

build_pool() { # <network>
    net=$1
    set=$(set_of "$net")
    K="keys/$set"
    cargo run -q --release -p withdraw --bin withdraw-export -- check-keys "$K"
    export-ton-verifier "$K/withdraw_vk.json" contracts/withdraw_verifier.tolk --force
    acton build Pool
    node -e "require('fs').writeFileSync('$A/pool_code_$net.boc', Buffer.from(require('./build/Pool.json').code_boc64, 'base64'))"
    vk=$(sed -n 's/^\([0-9a-f]\{64\}\)  withdraw_vk.json$/\1/p' "$K/keys.sha256")
    printf '%s %s\n' "$set" "$vk" > "$A/pool_code_$net.keys"
    echo "$net pool code built with the $set verification key ($vk)"
}

# Mainnet first, testnet last: the contracts tree ends with the verifier the tests use.
build_pool mainnet
cp contracts/withdraw_verifier.tolk "$A/withdraw_verifier_mainnet.tolk"
build_pool testnet

T="keys/$(set_of testnet)"
cargo run -q --release -p withdraw --bin withdraw-export -- proofs "$T" "$A" "$A/pool_code_testnet.boc"
cargo run -q --release -p withdraw --bin e2e-export -- "$T" "$A" "$A/pool_code_testnet.boc" 12 7
