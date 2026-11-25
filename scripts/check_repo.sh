#!/bin/sh
# Static checks that no unit test can make (threat model T8, P6, TN4; open question 52).
# Runs locally and in CI: sh scripts/check_repo.sh
set -eu
cd "$(dirname "$0")/.."
fail() { echo "check_repo: $1" >&2; exit 1; }

# T8: production contracts never import test code, and the test-only contracts live in tests/.
if grep -rnE '^import "(@tests|\.\./tests|tests/)' contracts/; then fail "a contract imports test code"; fi
grep -q 'src = "tests/contracts/merkle_harness.tolk"' Acton.toml || fail "MerkleHarness must stay under tests/"
for f in contracts/*.tolk; do
    if grep -qi 'TEST ONLY' "$f"; then fail "$f is marked TEST ONLY but lives in contracts/"; fi
done
# Testnet scripts deploy or address only the pool, never a harness or the toy verifier.
if grep -nE 'MerkleHarness|ToyMultiplyVerifier' scripts/*.tolk; then fail "a script touches a test contract"; fi

# Spec §1b: the exposed wallet deployer-v5 is never used by a script (only named in comments).
if grep -nE '^[^/]*"deployer-v5"' scripts/*.tolk; then fail "a script uses the exposed wallet deployer-v5"; fi

# Spec §1b: one active key set per network (keys/ACTIVE: "<network> <set>"). The web client loads
# and the prover pins exactly those; the INSECURE test set is never one of them.
for net in testnet mainnet; do
    set=$(sed -n "s/^$net \([a-z0-9-]*\)$/\1/p" keys/ACTIVE)
    [ -n "$set" ] || fail "keys/ACTIVE names no key set for $net"
    [ "$set" != insecure-test ] || fail "the INSECURE test keys are active for $net"
    grep -q "keys/$set/withdraw_pk.bin?url" app/src/lib/worker.ts || fail "app/src/lib/worker.ts does not load keys/$set"
    grep -q "keys/$set/keys.sha256" crates/prover/src/lib.rs || fail "crates/prover does not pin keys/$set"
done
# The INSECURE test keys are named only by tests and the test generators.
if git grep -nE 'keys/insecure-test|insecure_setup\(' -- crates app/src web scripts ':!*tests*' ':!scripts/check_repo.sh'; then
    fail "the INSECURE test keys are referenced outside tests"
fi

# P6: the pool's message union is exactly the six documented messages.
union=$(grep -E '^type PoolMessage = ' contracts/pool.tolk || true)
[ "$union" = "type PoolMessage = Init | Deposit | ContinueInsert | Withdraw | SpentOk | AlreadySpent" ] ||
    fail "PoolMessage changed: $union (update spec, threat model and this check together)"
[ "$(grep -c '^type .*Message = ' contracts/nullifier.tolk)" -le 1 ] || fail "nullifier has several message unions"

# TN4 / question 52: no tracked secret files.
if git ls-files | grep -E '(^|/)\.env$|mnemonic|\.note$|(^|/)\.acton/'; then fail "a secret-looking file is tracked"; fi

# Question 52: the pre-commit hook refuses a staged secret and lets a clean commit through.
if command -v gitleaks >/dev/null 2>&1; then
    hook="$(pwd)/scripts/hooks/pre-commit"
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    (
        cd "$tmp"
        git init -q .
        echo 'clean = "nothing secret here"' > clean.txt
        git add clean.txt
        "$hook" >/dev/null 2>&1 || { echo "check_repo: hook refused a clean change" >&2; exit 1; }
        # FAKE credential in a well-known format, only in this throwaway repository.
        printf 'token = "ghp_%s"\n' "0123456789abcdefABCDEF0123456789abcd" > leak.txt
        git add leak.txt
        if "$hook" >/dev/null 2>&1; then echo "check_repo: hook let a secret through" >&2; exit 1; fi
    )
else
    echo "check_repo: gitleaks not installed, hook test skipped" >&2
    [ -z "${CI:-}" ] || fail "gitleaks is required in CI"
fi

echo "check_repo: ok"
