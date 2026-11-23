# Open questions

Anything uncertain goes here. Each item: the question, why it matters, current status. Settled questions move to `resolved-questions.md` and leave a one-line pointer here, so the numbers stay.

Pass of 2026-11-23: every question was decided (owner's instruction: security and speed first, with scaling in mind). What is still open below either needs the owner (a deploy, a push, a phone) or is a condition for mainnet. Everything else is in `resolved-questions.md` under its number.

## Still open

- **14.** **Poseidon round numbers: 56 or 57?** The reference parameter file for BLS12-381 uses `R_P = 57`. Re-running the round search from `calc_round_numbers.py`, as transcribed from the fetched source (not run from the original file), gives `R_P = 56` for M = 128. We use 57, the larger value, so this does not weaken security, but the transcription or the reference may differ. The script also does not include bounds from later algebraic attacks (e.g. Bariant et al. 2022). _Status: open; check the current literature before mainnet._
- **21.** **Phone proving time.** Laptop browser measured: Chromium 1.49 s per proof, key load 0.2 s (spec §24), as fast as Node. _Status: open until the owner runs `npm run serve:web` on a phone; no design doubt left._
- **49.** **CI has not run on GitHub yet.** The workflow was dry-run locally on a clean copy (macOS); on `ubuntu-latest` two things are unverified: that Node 26 via `setup-node` runs `export-ton-verifier` the same way, and that the generators give byte-identical output on Linux (compiled BOC, proofs from a seeded ChaCha RNG; expected, not proven). _Status: open until the first push; nothing is pushed without the owner's go-ahead._ _Update 2026-11-23: CI now also has jobs `secrets` (gitleaks) and `audit` (cargo audit, cargo deny, npm audit), likewise never run on GitHub._
- **51.** **The testnet pool can be drained by anyone.** Its verifier uses the INSECURE fixed-seed setup; whoever runs the generator can forge proofs. _Status: accepted for testnet; only test value goes in. A real pool needs an MPC setup._
- **53.** **The CLI trusts toncenter.** It checks the deposit list against the pool's own getters (root, leaf count), but an API that lies consistently in both (or a man in the middle without TLS) is not detectable by a light client. The spent list has the same limit: hiding a `SpentOk` only makes a spent note look unspent, and the pool then refunds. _Status: accepted for testnet; for production consider proofs from liteservers or several independent APIs._
- **63.** **The relayer sends through Acton** (owner's choice for testnet): one `acton script` process per withdrawal, from `deployer-v5`. Slow (it waits for TON Center's trace) and tied to Acton's wallet store. _Status: accepted for testnet; a production relayer needs its own wallet code and key handling._
- **64.** **Scaling: deposits are serialised, and every client downloads the whole deposit list.** (1) The pool runs one insertion at a time (5 transactions at depth 20); a deposit sent during another's insertion is refused and bounced (tested). At a few seconds per transaction that is on the order of a few hundred deposits per hour per pool, and a stalled insertion blocks all deposits until someone resumes it. (2) A sync downloads and hashes every leaf: about 150 bytes of JSON per deposit in `tonpool-snapshot-v1`, so a full depth-20 pool would be ~150 MB and ~1 M Poseidon hashes in WASM. Neither matters at testnet size. _Decision for later (before mainnet, no code yet): (a) keep the fail-closed refusal over an on-chain queue (a queue adds state and unbounded-looking paths); spread load over several pools of the same denomination only if one pool saturates, since that splits the anonymity set; (b) a binary snapshot v2 (32 bytes per leaf plus the spent list) and a client cache of the public deposit list, so a sync downloads only new deposits; never a request for one leaf or one chunk that contains the user's leaf._
- **65.** **Pool v3 (queued, spec §29).** On-chain refusal of commitment 0 (question 32) and `depositFee = 0.5 TON` (questions 34, 35) change the pool code or parameters, so the canonical address changes: they ship together in one new pool. _Status: waiting for the owner's go-ahead to deploy (about 1 TON from `deployer-v5`)._

## Resolved (see `resolved-questions.md`)

- **1.** create-ton is deprecated in favour of Acton. _Resolved, see `resolved-questions.md`._
- **2.** `npm audit` reports 21 vulnerabilities (18 moderate, 3 high). _Resolved, see `resolved-questions.md`._
- **3.** TypeScript 7. _Resolved, see `resolved-questions.md`._
- **4.** ESLint, cargo-audit, cargo-deny, wasm-pack are not installed yet. _Resolved, see `resolved-questions.md`._
- **5.** Blueprint no longer compiles Tolk. _Resolved, see `resolved-questions.md`._
- **6.** export-ton-verifier is GPL-3.0-or-later. _Resolved, see `resolved-questions.md`._
- **7.** arkworks → export-ton-verifier format, checked in practice. _Resolved, see `resolved-questions.md`._
- **8.** Verifier gas. _Resolved, see `resolved-questions.md`._
- **9.** Poseidon on-chain cost. _Resolved, see `resolved-questions.md`._
- **10.** Poseidon parameters. _Resolved, see `resolved-questions.md`._
- **11.** Acton tests cannot read JSON. _Resolved, see `resolved-questions.md`._
- **12.** Acton is installed outside the repo. _Resolved, see `resolved-questions.md`._
- **13.** `npm audit` after the move to Acton:. _Resolved, see `resolved-questions.md`._
- **15.** Secret copies in memory. _Resolved, see `resolved-questions.md`._
- **16.** Tree depth and root history in vectors. _Resolved, see `resolved-questions.md`._
- **17.** Note string format. _Resolved, see `resolved-questions.md`._
- **18.** Relayer field when there is no relayer. _Resolved, see `resolved-questions.md`._
- **19.** Proof blinding randomness. _Resolved, see `resolved-questions.md`._
- **20.** Verifier with 3 public inputs. _Resolved, see `resolved-questions.md`._
- **22.** `sha2` is now a direct dependency of `common`. _Resolved, see `resolved-questions.md`._
- **23.** On-chain tree does not fit one transaction at depth ≥ 11. _Resolved, see `resolved-questions.md`._
- **24.** Poseidon gas can be reduced further. _Resolved, see `resolved-questions.md`._
- **25.** `acton check` E004 false positive. _Resolved, see `resolved-questions.md`._
- **26.** Gas and storage prices. _Resolved, see `resolved-questions.md`._
- **27.** Depth and history. _Resolved, see `resolved-questions.md`._
- **28.** Deposit cost with depth 20. _Resolved, see `resolved-questions.md`._
- **29.** A failed deploy still activates the account. _Resolved, see `resolved-questions.md`._
- **30.** `depositFee` has only a lower bound. _Resolved, see `resolved-questions.md`._
- **31.** Client must verify the pool address. _Resolved, see `resolved-questions.md`._
- **32.** Commitment 0 is accepted. _Resolved, see `resolved-questions.md`._
- **33.** Reserve arithmetic relies on `getOriginalBalance() − in.valueCoins`. _Resolved, see `resolved-questions.md`._
- **34.** `depositFee` must cover the whole insertion. _Resolved, see `resolved-questions.md`._
- **35.** Gas price changes after deployment. _Resolved, see `resolved-questions.md`._
- **36.** Surplus fees are locked forever. _Resolved, see `resolved-questions.md`._
- **37.** Duplicate commitment withdrawal is not tested yet. _Resolved, see `resolved-questions.md`._
- **38.** Nullifier deletion horizon. _Resolved, see `resolved-questions.md`._
- **39.** Pool side of the nullifier flow. _Resolved, see `resolved-questions.md`._
- **40.** Spent-status check in the client. _Resolved, see `resolved-questions.md`._
- **41.** `WITHDRAW_MIN_VALUE = 0.2 TON` is provisional. _Resolved, see `resolved-questions.md`._
- **42.** Emulator global id is −239 (mainnet). _Resolved, see `resolved-questions.md`._
- **43.** Withdraw test artifacts depend on the pool code. _Resolved, see `resolved-questions.md`._
- **44.** Intermediate version. _Resolved, see `resolved-questions.md`._
- **45.** Payouts reveal amounts but not links. _Resolved, see `resolved-questions.md`._
- **46.** Can a contract send a message with the `bounced` flag set?. _Resolved, see `resolved-questions.md`._
- **47.** Out-of-gas in the nullifier burns the relayer's value. _Resolved, see `resolved-questions.md`._
- **48.** Gas bounds depend on the TVM gas schedule. _Resolved, see `resolved-questions.md`._
- **50.** `ton://transfer` link format has no current official spec. _Resolved, see `resolved-questions.md`._
- **52.** Deployer secrets. _Resolved, see `resolved-questions.md`._
- **54.** The CLI's proving key was rebuilt from the INSECURE seed at every run. _Resolved, see `resolved-questions.md`._
- **55.** toncenter's testnet archival mode is often unavailable. _Resolved, see `resolved-questions.md`._
- **56.** Benchmark page over plain HTTP on the LAN. _Resolved, see `resolved-questions.md`._
- **57.** wasm-pack downloads `wasm-bindgen-cli` on first use. _Resolved, see `resolved-questions.md`._
- **58.** A pool continuation can be delayed on the live network. _Resolved, see `resolved-questions.md`._
- **59.** Deposit time and depositor in the indexer snapshot are not verifiable. _Resolved, see `resolved-questions.md`._
- **60.** Sync timing. _Resolved, see `resolved-questions.md`._
- **61.** The TON Connect bridge sees the user's IP, wallet address and every transaction they sign. _Resolved, see `resolved-questions.md`._
- **62.** A relayer sees the IP and time of each withdrawal it relays. _Resolved, see `resolved-questions.md`._
