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
