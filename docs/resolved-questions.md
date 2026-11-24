# Resolved questions

Questions from `open-questions.md` that are settled: the question as it was asked, the decision, and where it is implemented and tested. The numbers are the same as in `open-questions.md`, where each one leaves a one-line pointer.

## 36. Surplus deposit fees were locked in the pool forever

**Question (as recorded in step 6.7).** **Surplus fees are locked forever.** The reserve grows by about 0.157 TON per deposit and has no withdrawal path (invariant 6). _Status: accepted by design; flag if a burn or donation path is ever wanted (it would need its own spec)._

**Decision (owner, 2026-11-23): refund the surplus to the depositor** (option 1 of three: refund, a lower `depositFee`, or keep as is).

- The last insertion step sends everything above the pool's reserve back to whoever funded the chain: the depositor for an ordinary deposit, or the stranger who resumed a stalled insertion with their own value.
- The pool keeps `DEPOSIT_STORAGE_SHARE` = 0.01 TON per deposit for its storage (the pool's state costs about 0.009 TON a year, spec §10), so the reserve still grows with use (threat model R1, RF6).
- `depositFee` itself is unchanged (0.3 TON, with its 2× margin for gas prices, question 35).
- In the emulator a depth-20 deposit now costs the depositor 0.1535 TON instead of 0.3 TON: 0.1435 TON insertion cost, 0.01 TON storage share; 0.1465 TON comes back.

**Where.** Spec §26, threat model RF1–RF8, `contracts/pool.tolk` (`refundUnspent`, `ContinueInsert.refundTo`, `DEPOSIT_STORAGE_SHARE`), tests `tests/pool_deposit_refund.test.tolk` (7 tests; 8 mutations killed) and the updated balance tests in `pool_deposit`, `pool_gas`, `pool_invariant`, `pool_tree_full`, `pool_duplicate`, `pool_deposit_log`.

**Consequence.** The pool code changed, so the canonical pool address changed. The first testnet pool (`kQCYWc_g…`, spec §22) keeps the old behaviour; it holds no unspent notes, and the client no longer accepts it. A new testnet pool needs a deploy (owner's go-ahead).

---

The entries below were settled on 2026-11-23 in one pass over the whole list (owner: "decide every open question yourself, for security and speed first, with scaling in mind"). The original wording of each question stays in git history (`docs/open-questions.md` before this commit).

## 1, 3, 5, 17, 20, 23, 41, 42, 44, 54. Already resolved in earlier steps

Their resolution was recorded inline: Acton instead of create-ton and Blueprint (1, 5), TypeScript removed (3), the note string format (17, spec §1a), the 3-input verifier (20, spec §14), multi-transaction insertion (23, spec #2), `withdrawMinValue` (41, spec §18), the testnet global id (42, spec §22), `AlreadySpent` and bounced `MarkSpent` (44, spec §17), the pinned proving key (54, spec §24).

## 2, 13. `npm audit` findings

**Decision: fixed.** `npm audit fix` resolves snarkjs's `bfj` to 7.0.2, inside snarkjs's own `^7.0.2` range. That version does not depend on `jsonpath`, so `underscore` (GHSA-qpx9-hpmf-5gmw) and four more packages leave the tree. `npm audit`: 0 vulnerabilities. `npm run gen:withdraw` and `npm run gen:toy` give byte-identical artifacts. CI runs `npm audit --audit-level=low` (job `audit`).

## 4. cargo-audit, cargo-deny, ESLint, wasm-pack

**Decision.** Use cargo-audit 0.23.0 and cargo-deny 0.22.0, both pinned in CI job `audit`. wasm-pack 0.15.1 has been in use since step 10. ESLint is not added (see `versions.md`).

- `cargo audit --deny warnings` is clean once two justified ignores are in place (`.cargo/audit.toml`):
    - `derivative` is unmaintained. It is a compile-time proc-macro of `ark-crypto-primitives`.
    - `chrono` is unmaintained. It sits only behind `ark-serialize`'s optional `serde_with` feature, which nothing enables. `cargo tree -i chrono --target all` prints nothing.
- The one real finding was `time` 0.3.45 (RUSTSEC-2026-0009), on the same unused path. Cargo.lock now pins 0.3.47; since `time` is never compiled, this changes no build.
- `cargo deny check` passes advisories, bans, licences and sources with no ignores. The two advisories above are not in the compiled graph, so cargo-deny does not see them.

## 6. export-ton-verifier is GPL-3.0-or-later

**Decision: split licence** (`LICENSING.md`).

- **GPL-3.0-or-later** covers contracts, wrappers, contract tests, scripts and the compiled contract code. The generated verifier is treated as a derivative of the GPL templates, and the pool is compiled together with it.
- **MIT OR Apache-2.0** covers the Rust crates, the app, the benchmark page and the docs, which contain no generated code.

This is the conservative reading. It costs nothing for a public, open-source pool.

## 7, 8. Verifier format and gas with more public inputs

**Resolved in step 7.3.** The withdraw verifier has 3 public inputs (`root`, `nullifierHash`, `extDataHash`; spec §7), not 5. Real proofs verify inside the pool. All withdraw checks including verification cost about 129 000 gas. A shifted input (`+ r`) is rejected for each input (spec §14).

## 9, 24, 28. Poseidon on-chain cost and a cheaper Poseidon

**Decision: keep the Tolk Poseidon; no hand-written TVM assembly.**

- Multi-transaction insertion (spec #2) solved the cost problem.
- Since spec §26 a depositor pays the real cost, about 0.1435 TON plus the 0.01 TON storage share, and the rest comes back.
- Hand-written assembly or sparse matrices would roughly halve the gas, but would replace code that is checked against the shared vectors with code that is much harder to review. For a contract holding funds that is the wrong trade.
- Revisit only if deposit throughput becomes the bottleneck (question 64): fewer steps per deposit is the main lever there.

## 10. Poseidon parameters

**Resolved in step 2.** `crates/common/src/poseidon.rs` tests both points:

- `gcd(5, r − 1) = 1`, i.e. `x^5` is a permutation;
- the round-number inequalities of the reference script for M = 128.

The remaining doubt (56 vs 57 partial rounds) is question 14.

## 11. Acton tests cannot read JSON

**Decision: accepted design.** Binary companions are written by the same Rust code in the same run, and a Rust test checks their layout. CI regenerates every artifact and requires a clean diff (job `generated`), so JSON and binary cannot drift silently.

## 12. Acton outside PATH

**Resolved.** CI uses `ton-blockchain/setup-acton` pinned by SHA. Locally, `README.md` documents `export PATH="$HOME/.acton/bin:$PATH"`.

## 15. Secret copies in memory

**Decision: accepted.**

- `Note` bytes and note strings are zeroized.
- Arkworks `Fr` values derived from them are not, and the compiler may leave stack copies.
- The WASM prover runs in a Web Worker that is terminated after use, so its whole memory goes away.
- Native zeroization of `Fr` would need changes inside arkworks: not worth a fork.

## 16, 27. Tree depth and root history (spec #6)

**Decision: depth 20, root history 30, 4 levels per insertion step**, the values of both testnet pools.

- **Capacity.** Depth 20 holds 1 048 576 deposits per pool. When a pool fills up, the next one is a new pool, and `TreeFull` is tested.
- **History.** A history of 30 roots lets a proof stay valid while up to 29 more deposits complete. Deposits are serialised (question 64), about one every few seconds at best, so that covers several minutes between sync and delivery. The client proves only against the current root (IX2) and re-syncs if the root has moved on.
- **Steps.** 4 levels per step keeps each step under half the gas limit (spec §8).

Larger values would cost storage and gas in every withdrawal for no gain at the throughput the pool can reach.

## 18. Relayer field when there is no relayer

**Decision: `relayer = recipient`, `fee = 0`, set by the clients and not enforced on chain.**

- Both clients do this: the CLI (`commands::withdraw`) and the web app (`proveWithdraw`).
- With `fee = 0` the pool sends nothing to `relayer` (`payOut` skips a zero fee, tested in `pool_payout`), so a deviating value has no effect on funds.
- A self-withdrawal is already public as such, because the sender of the withdraw message is the user's wallet.
- An on-chain rule would add a branch to the payout path and protect nothing.

## 19. Proof blinding randomness

**Resolved in step 10.** The prover seeds ChaCha from `getrandom` (the OS CSPRNG, or `crypto.getRandomValues` in browsers), and the seed is zeroized. The test `two_proofs_of_one_note_differ` (`crates/prover/tests/prover.rs`) shows that fresh blinding is used every time.

## 22. `sha2` as a direct dependency

**Decision: accepted.** The crate was already in the tree through arkworks, is pinned by a FIPS 180-2 known-answer test, and is allowed by `cargo deny`.

## 25. `acton check` E004 false positives

**Decision: accepted.** All 11 remaining warnings are in test code (`tests/`). The contracts have none. Nothing to change in contract code.

## 26, 33, 38. Gas, storage and forward prices on testnet; deletion thresholds

**Resolved.** `scripts/testnet_config.tolk` is read-only and sends nothing. It fetches config parameters 18, 20, 21, 24 and 25 from testnet and compares their cell hashes with the emulator's config:

```
network global id: -3
config 18: same as the emulator   (storage prices)
config 20: same as the emulator   (masterchain gas prices)
config 21: same as the emulator   (basechain gas prices, freeze_due_limit, delete_due_limit)
config 24: same as the emulator   (masterchain forward prices)
config 25: same as the emulator   (basechain forward prices)
0 of 5 price parameters differ
```

What follows from this:

- **Every measurement holds on testnet today:** the gas tables, `depositFee` margins, `withdrawMinValue` and the nullifier deletion horizon (about 1 550 years).
- **Reserve arithmetic (33)** behaved as in the emulator in the testnet cycles. The deposits on pool v2 were inserted and refunded, and the withdrawals paid exactly `denomination − fee`.
- **Price changes:** run the script again after any network config change. The question becomes "re-run when prices change", not an open doubt.

## 29. A failed deploy still activates the account

**Resolved.** `scripts/deploy_pool.tolk` sends `Init` in the deploy message itself. It then checks `isContractDeployed` and `getNextIndex == 0`, so an activated but uninitialised pool is detected. Clients accept only the canonical address of code + parameters + `tree = null` (question 31).

## 30. `depositFee` has only a lower bound

**Resolved by spec §26.** Since the surplus is refunded, a large `depositFee` costs the depositor nothing beyond the moment of sending. An upper bound would protect no one. The lower bound (`depositFee > DEPOSIT_STORAGE_SHARE`) stays.

## 31. Client must verify the pool address

**Resolved.** The CLI computes the address from code and parameters and refuses on mismatch (`crates/cli/src/pool.rs`, `canonical_address`). The web app does the same through WASM `canonicalPool`, then checks `getDenomination` and `getDepositFee` (`app/src/lib/sync.ts`).

## 32. Commitment 0 (the empty leaf) is accepted

**Decision: refuse it, in the client now and in the contract with the next pool version.**

- **Client (done).** `Note::from_bytes` and `Note::generate` refuse a note whose commitment equals `ZERO_LEAF` (`common::note::check_commitment`, test `commitment_equal_to_the_empty_leaf_is_refused`). Every client path builds deposits from a `Note`: CLI, WASM and app.
- **Contract (queued for pool v3, spec §29).** It is one comparison in `checkCommitment`.
    - Changing the code changes the canonical address. The web app checks the address, so it would refuse the live pool v2 until v3 is deployed. The contract check therefore goes out together with the v3 deploy, which needs the owner's go-ahead.
    - Meanwhile only a third-party client with a broken hash could send 0, and only its own deposit would be lost.

## 34, 35. `depositFee` margin against gas price rises

**Decision: `depositFee = 0.5 TON` for pool v3** (spec §29), about 3.5× the measured worst case, up from 2.1×.

- Since §26 the margin costs depositors nothing: everything unspent comes back seconds later.
- A larger margin makes the pool resist a bigger gas price rise before insertions start to stall. A stall would also block every later deposit (question 64).
- Pool v2 keeps 0.3 TON.

## 37. Duplicate commitment withdrawal

**Resolved in step 7.8.** `tests/pool_race.test.tolk` covers three cases:

- the note is withdrawable once;
- the second leaf first, then the first is refused;
- both leaves in one block pay exactly once.

## 39. Pool side of the nullifier flow

**Resolved in steps 7.5 and 7.6.**

- `SpentOk` is accepted only from the computed nullifier address and pays out.
- `AlreadySpent` and a bounced `MarkSpent` (`RichBounce`) refund `origin` (spec §16, §17; threat model Y1–Y8, Z1–Z6).

## 40. Spent status without asking for a specific nullifier

**Resolved in step 11.**

- The spent list comes from the pool's whole history (`SpentOk` transactions from the computed nullifier addresses) or from an indexer snapshot.
- An indexer's "spent" is re-checked against the full history (IX3).
- No client asks for one nullifier's address.

## 43. Withdraw test artifacts depend on the pool code

**Decision: accepted.** `npm run gen:withdraw` rebuilds them, and CI job `generated` fails if they are stale.

## 45. Payouts reveal amounts

**Decision: no change.** The amounts follow from the public withdraw message. The leftover reveals only the sender's gas budget, and the clients use fixed values.

## 46. Can a contract send a message with the `bounced` flag set?

**Resolved: no.** The validator clears the flag on every outbound internal message. From `crypto/block/transaction.cpp`, `Transaction::try_action_send_msg` (ton-blockchain/ton master, read on 2026-11-23):

```
  // set created_at and created_lt to correct values
  info.created_at = now;
  info.created_lt = ap.end_lt;
  // always clear bounced flag
  info.bounced = false;
```

The same function also overwrites `src`, `created_at` and `created_lt`. So `onBouncedMessage` runs only for bounces the network itself generates from the pool's own `MarkSpent`. The handler's sender check is defence in depth.

## 47, 48. Out-of-gas in the nullifier; gas bounds and TVM upgrades

**Decision: accepted, with a procedure.**

- The minimum withdraw value is priced at execution time (spec §18).
- `pool_gas_budget.test.tolk` fails if a bound is exceeded.
- `scripts/testnet_config.tolk` shows whether prices moved.
- After any TVM or config change: re-run both. A note is never lost in these cases, only the sender's gas.

## 50. `ton://transfer` link format

**Decision: TON Connect is the supported way to send from a wallet.**

- The owner connected Tonkeeper through TON Connect, and the full cycle ran through the page.
- The CLI still prints the `ton://transfer` link, plus the raw body for `acton script scripts/send_to_pool.tolk`, as an unverified convenience.
- The web app shows the link only as a fallback.

## 52. Deployer secrets

**Resolved.**

- `gitleaks git` over the whole history found no leaks (46 commits, 1.9 MB scanned).
- CI job `secrets` repeats the scan on every push, with the gitleaks 8.30.1 binary pinned by SHA-256.
- `scripts/hooks/pre-commit` (enabled with `git config core.hooksPath scripts/hooks`) refuses a commit with a secret staged. It was tested with a fake key: exit 1; clean: exit 0.
- The deploy wallet lives in Acton's wallet store. The exposed mnemonic is never used for anything but testnet.
- Reissuing the toncenter key is the owner's call.

## 55. toncenter's archival mode is often unavailable

**Resolved in step 11.** The indexer snapshot is the primary source. The direct fallback switches to regular nodes immediately on code 542 (app) and fails closed on a gap.

## 56. Benchmark page over plain HTTP on the LAN

**Decision: accepted.** It serves only the INSECURE key, the WASM and FAKE vectors, and only for timing. The real client is served from `app/dist` with the security headers.

## 57. wasm-pack downloads `wasm-bindgen-cli`

**Resolved.** CI builds `wasm-bindgen-cli` 0.2.130 from source with `cargo install --locked`, the version that Cargo.lock pins for `wasm-bindgen`. wasm-pack then finds it on PATH and downloads nothing.

## 58. A pool continuation can be delayed on the live network

**Resolved.** The pool stays consistent during such a delay, and the client explains it.

New tests in `tests/pool_pending_insert.test.tolk`:

- **A withdrawal is paid while an insertion waits.** The deposit's `ContinueInsert` is held in flight with a trace cursor. A withdrawal against the current root pays out without touching the pending insertion (the data hash is unchanged). The late continuation then completes the insertion and refunds the depositor.
    - Mutation check: with an "insertion pending" check added to `Withdraw` and the proofs regenerated, the test fails with that exit code.
- **The pending deposit's root does not exist until it completes.**
- **A new deposit during the wait** is refused with `InsertPending` and bounced, with the state unchanged. This was already covered in `pool_deposit` ("stuck insertion blocks deposits").

Client behaviour:

- Both clients show a pending deposit as "insertion in progress" and refuse to withdraw it until it completes.
- The app now re-syncs before a deposit (if it has not synced in the last minute or sees an insertion running). If one is running, it refuses to send rather than have the deposit bounced.

The delay itself (33 min on testnet) came from the network's queue. The pool cannot shorten it; anyone can resume a stalled insertion with `ContinueInsert`.

## 59, 60, 61, 62. What the indexer, toncenter, the TON Connect bridge and a relayer can see

**Decision: accepted and warned about.**

- Deposit time and depositor in a snapshot cannot be verified, and only advisory warnings depend on them (IX5).
- Sync timing (IX8), the bridge (FE7) and the relayer (RL11) see IP and timing. The client warns on screen, recommends Tor or a VPN and the relayer path, and sends nothing secret.
- A production client could sync on a schedule unrelated to withdrawals. That is a feature for later, not a doubt about the current design.

## 32, 34, 35 (update 2026-11-23). Done in pool v2.1 instead of v3

The owner asked for deposits of `1 TON + gas` with the gas computed up front (spec §30). That replaces the planned v3 with its fixed 0.5 TON fee:

- **Deposit value at the network's prices (34, 35).** It is computed in the contract from the current config: `getDepositValue()`, exact match required. A price change before a deposit just changes the amount. A rise in the middle of an insertion stalls it without loss, and anyone can finish it (DV5, tested with a tenfold price rise).
- **Commitment 0 is refused on chain (32)**, error 416, tested together with a mutation.
- **Found while testing:** a pool with more than 4 levels per step would stall every deposit, because its steps exceed the gas bound. `Init` now refuses it (DV6).

## 65. Pool v2.1 deployed (2026-11-24)

- All four canonical pools were deployed from `deployer-v5` with `scripts/deploy_pool.tolk --net testnet <denomination>`, 0.2 TON each: 1 TON `kQCguF4ADuhr-dfDmdSpEglRhn2cQamRoxKZdCPLQGASxVfl`, 10 TON `kQAgYv3jJ5u2cpnsG8pJUtfsREceU4FDYn4nWvP0NAqmv9J3`, 50 TON `kQDdwdpGzDYUTShz4d0N6NkR-EQk50hvg383piENKl9TxIOo`, 100 TON `kQDTYF2GwJW2kWo7SIFukubWAF3CRdEs3r-OIHpfmTkhhciL`.
- The code includes the 650 000 gas bound per insertion step. The address is the hash of code and data, so the deployed code is exactly the committed `pool_code.boc`.
- Checked on chain right after the deploy:
    - every getter returns the expected parameters;
    - 0 deposits, the empty-tree root;
    - deposit value `denomination + 0.227201356 TON`;
    - withdraw minimum 43 146 672 nanoton, the same as in the emulator.
- `tonpool sync` accepts the 1 TON and 100 TON pools; their roots match.
- Not yet run: a deposit and withdraw cycle on v2.1. The wallet has 0.18 TON left, and the cycle needs about 1.35 TON.
