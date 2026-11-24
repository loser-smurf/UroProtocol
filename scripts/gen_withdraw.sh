#!/bin/sh
# Regenerates everything that follows from the active withdraw key set (keys/ACTIVE): the
# verifier (export-ton-verifier, never edited by hand; invariant 7), the pool code, a record of
# which verification key the pool code embeds, and the Acton test proofs (FAKE notes, seeded
# blinding). It never generates keys: the INSECURE test set comes from `npm run gen:insecure-keys`,
# the production set only from the owner's `gen-keys` (docs/testnet-launch.md).
set -eu
cd "$(dirname "$0")/.."
# npm tools (export-ton-verifier) also when run directly, not through npm run.
PATH="$PWD/node_modules/.bin:$PATH"
SET=$(tr -d '[:space:]' < keys/ACTIVE)
case "$SET" in
    insecure-test | testnet-v2) ;;
    *) echo "keys/ACTIVE: unknown key set '$SET'" >&2; exit 1 ;;
esac
K="keys/$SET"
A=circuits/withdraw/artifacts
cargo run -q --release -p withdraw --bin withdraw-export -- check-keys "$K"
export-ton-verifier "$K/withdraw_vk.json" contracts/withdraw_verifier.tolk --force
acton build Pool
node -e "require('fs').writeFileSync('$A/pool_code.boc', Buffer.from(require('./build/Pool.json').code_boc64, 'base64'))"
VK_SHA=$(sed -n 's/^\([0-9a-f]\{64\}\)  withdraw_vk.json$/\1/p' "$K/keys.sha256")
printf '%s %s\n' "$SET" "$VK_SHA" > "$A/pool_code.keys"
cargo run -q --release -p withdraw --bin withdraw-export -- proofs "$K" "$A" "$A/pool_code.boc"
cargo run -q --release -p withdraw --bin e2e-export -- "$K" "$A" "$A/pool_code.boc" 12 7
echo "pool code built with the $SET verification key ($VK_SHA)"
