# Open questions

Anything uncertain goes here. Each item: the question, why it matters, current status. Settled questions move to `resolved-questions.md` and leave a one-line pointer here, so the numbers stay.

Pass of 2026-11-23: every question was decided (owner's instruction: security and speed first, with scaling in mind). What is still open below either needs the owner (a deploy, a push, a phone) or is a condition for mainnet. Everything else is in `resolved-questions.md` under its number.

## Still open

- **14.** **Poseidon round numbers: 56 or 57, and algebraic attacks after 2022.** A weakness here breaks commitments, nullifiers and the tree at once, and fixing it later means a new circuit, a new key and new pools. _Checked 2026-11-24:_
    - **The discrepancy is explained.** The original `calc_round_numbers.py` (hadeshash master, sha256 `000e0eed…65b2`), run unchanged on the exact BLS12-381 `r`, gives `(R_F, R_P) = (8, 56)` with the reference margin (`R_F + 2`, `R_P × 1.075`) and `(6, 52)` without. The hadeshash README calls that script deprecated and points to `generate_params_poseidon.sage` (sha256 `a451c8b8…8577`), which adds a third Gröbner bound and the Gröbner cost bound of eprint 2023/537. Its round search, run unchanged (only Sage's `binomial` replaced by `math.comb`), gives the same `(8, 56)` / `(6, 52)`. The binding bound is interpolation; the 2023/537 bound puts the Gröbner cost of our `(8, 57)` at about 2^281, far above 2^128. Our 57 is the original paper's table value, one partial round above today's reference result. `poseidon.rs` now tests every inequality of the current script on our numbers.
    - **Literature after 2022** (abstracts and the scripts were read; the full PDFs on eprint were not reachable from here): eprint [2023/537](https://eprint.iacr.org/2023/537) (Gröbner analysis of HADES: the original argument fails from the 384-bit level; the designers updated their bounds, which the current script includes); [2025/954](https://eprint.iacr.org/2025/954) (subspace-trail Gröbner model: round requirements mis-estimated in both directions, it "confirms the overall security" of Poseidon); [2025/937](https://eprint.iacr.org/2025/937) and [2025/1916](https://eprint.iacr.org/2025/1916) (Graeffe root-finding, interpolation attacks on **reduced-round** bounty instances, about 2^13 faster in time; designers should account for interpolation explicitly); [2026/306](https://eprint.iacr.org/2026/306) (Poseidon2, not Poseidon); [2026/1692](https://eprint.iacr.org/2026/1692) (up to 28 of 31 rounds of KoalaBear Poseidon, not our field). The [Ethereum Foundation Poseidon Cryptanalysis Initiative](https://www.poseidon-initiative.info/) ran bounties on exactly our field and width (BLS12-381, t = 3, x^5) with `R_F = 6`: `R_P = 8` and `9` were solved, `11` and `16` were not claimed; it makes no statement against the full parameters.
    - **Conclusion.** No result found reaches the full `(8, 57)` instance or recommends more rounds for it. The only bound that binds is interpolation, which the Graeffe work speeds up: a rough estimate (each extra round multiplies the degree by 5, about 2.3 bits) puts our two extra full rounds and five extra partial rounds above the reference minimum at about 16 bits, above the reported 2^13 gain. **Keep `(8, 57)`.**
    - _Status: open until mainnet. Before mainnet: read the full texts (above all 2025/954 and 2025/1916) and the initiative's survey, and check for newer results. If the margin is ever in doubt, raise `R_P` while the pools are still testnet (it changes the circuit, the key, the contract and every pool address)._
- **21.** **Phone proving time.** Laptop browser measured: Chromium 1.49 s per proof, key load 0.2 s (spec §24), as fast as Node. _Status: open until the owner runs `npm run serve:web` on a phone; no design doubt left._
- **49.** **CI on GitHub.** _Update 2026-11-24:_ CI ran on GitHub for the first time; 7 of 8 jobs passed on `ubuntu-latest` (so Node 26 runs `export-ton-verifier` the same way and the generators are byte-identical on Linux). The web client job failed because the type check ran before the build that writes the WASM prover; fixed. Since spec §1b the reproducibility job also checks every committed key set against its `keys.sha256`, checks that `gen-keys` refuses in CI, and never generates production keys. _Status: open until a whole run is green._
- **51.** **The testnet pool can be drained by anyone.** Its verifier uses the INSECURE fixed-seed setup; whoever runs the generator can forge proofs. _Update 2026-11-24 (spec §1b):_ replaced by the owner's solo setup for testnet v2; the tooling, the key separation and the deploy checks are in place. _Update 2026-11-24:_ keys generated and active (spec §1b, hashes there). _Status: open until the v2 pools are deployed; then resolved for testnet (mainnet: question 68)._
- **53.** **The CLI trusts toncenter.** It checks the deposit list against the pool's own getters (root, leaf count), but an API that lies consistently in both (or a man in the middle without TLS) is not detectable by a light client. The spent list has the same limit: hiding a `SpentOk` only makes a spent note look unspent, and the pool then refunds. _Status: accepted for testnet; for production consider proofs from liteservers or several independent APIs._
- **63.** **The relayer sends through Acton** (owner's choice for testnet): one `acton script` process per withdrawal, from `deployer-v5`. Slow (it waits for TON Center's trace) and tied to Acton's wallet store. _Status: accepted for testnet; a production relayer needs its own wallet code and key handling._
- **64.** **Scaling: deposits are serialised, and every client downloads the whole deposit list.** (1) The pool runs one insertion at a time (5 transactions at depth 20); a deposit sent during another's insertion is refused and bounced (tested). At a few seconds per transaction that is on the order of a few hundred deposits per hour per pool, and a stalled insertion blocks all deposits until someone resumes it. (2) A sync downloads and hashes every leaf: about 150 bytes of JSON per deposit in `tonpool-snapshot-v1`, so a full depth-20 pool would be ~150 MB and ~1 M Poseidon hashes in WASM. Neither matters at testnet size. _Decision for later (before mainnet, no code yet): (a) keep the fail-closed refusal over an on-chain queue (a queue adds state and unbounded-looking paths); spread load over several pools of the same denomination only if one pool saturates, since that splits the anonymity set; (b) a binary snapshot (32 bytes per leaf plus the spent list; `tonpool-snapshot-v2` is now the JSON bundle of every pool, §25, so this would be v3) and a client cache of the public deposit list, so a sync downloads only new deposits; never a request for one leaf or one chunk that contains the user's leaf._
- **67.** **The indexer bundle carries every pool, under one 256 MiB limit.** Since 2026-11-24 one request returns the lists of all five pools (§25). At testnet size that is a few kB; the limit was sized for one full depth-20 pool (~150 MB), so several large pools together would exceed it and every client would fall back to toncenter. The indexer also rebuilds all five full histories every round, so a round gets slower as pools grow. _Status: open, not a problem at testnet size; solved together with question 64(b) (binary format, incremental download)._
- **68.** **MPC ceremony for mainnet.** The testnet v2 keys come from the owner alone (spec §1b): whoever ran the setup could have kept its randomness and forge proofs. Mainnet needs a multi-party ceremony where one honest participant is enough: phase 1 from the existing Zcash Powers of Tau on BLS12-381 (the curve of this circuit), phase 2 for this circuit with independent participants, a public transcript and a verifier anyone can run. _Update 2026-11-25:_ the owner launched mainnet v1 without it, on solo keys (spec §1c), accepting the risk. _Status: open; the mainnet pools stay trusted-setup pools until a ceremony and new pools. Not started._
- **66.** **The 1000 TON pool is not deployed yet (spec §30).** Clients, scripts and tests accept it. _Update 2026-11-24:_ it will not be deployed with the INSECURE v2.1 code; `scripts/deploy_testnet_v2.sh` deploys all five v2 pools, including 1000 TON, from the new wallet `deployer-testnet-v2` (spec §1b). _Status: waiting for the owner's keys, wallet and "deploy"._

## Resolved (crossed out; details in `resolved-questions.md`)

- ~~**65.** Pool v2.1 is not deployed yet~~ — the four pools were deployed on 2026-11-24 (spec §30).
- ~~**1.** create-ton is deprecated in favour of Acton~~ — moved to Acton 1.2.1.
- ~~**2.** `npm audit` reports 21 vulnerabilities (18 moderate, 3 high)~~ — `npm audit` 0 (see 13).
- ~~**3.** TypeScript 7~~ — TypeScript removed with Blueprint.
- ~~**4.** ESLint, cargo-audit, cargo-deny, wasm-pack are not installed yet~~ — cargo-audit 0.23.0 and cargo-deny 0.22.0 in CI, clean; wasm-pack in use; no ESLint.
- ~~**5.** Blueprint no longer compiles Tolk~~ — moved to Acton.
- ~~**6.** export-ton-verifier is GPL-3.0-or-later~~ — split licence, `LICENSING.md`.
- ~~**7.** arkworks → export-ton-verifier format, checked in practice~~ — 3 public inputs verified in step 7.3.
- ~~**8.** Verifier gas~~ — ≈ 129 000 gas for all withdraw checks.
- ~~**9.** Poseidon on-chain cost~~ — multi-transaction insertion (spec #2).
- ~~**10.** Poseidon parameters~~ — gcd and round inequalities tested in `poseidon.rs`.
- ~~**11.** Acton tests cannot read JSON~~ — binary companions, layout tested, CI regenerates.
- ~~**12.** Acton is installed outside the repo~~ — CI uses `setup-acton`; PATH in README.md.
- ~~**13.** `npm audit` after the move to Acton:~~ — `npm audit fix`: bfj 7.0.2 drops underscore, 0 vulnerabilities.
- ~~**15.** Secret copies in memory~~ — accepted: notes zeroized, `Fr` copies not; the worker is terminated.
- ~~**16.** Tree depth and root history in vectors~~ — depth 20, history 30 approved (spec §29).
- ~~**17.** Note string format~~ — note format, spec §1a.
- ~~**18.** Relayer field when there is no relayer~~ — `relayer = recipient`, `fee = 0`, set by the clients.
- ~~**19.** Proof blinding randomness~~ — OS-seeded blinding, tested.
- ~~**20.** Verifier with 3 public inputs~~ — done in step 7.3.
- ~~**22.** `sha2` is now a direct dependency of `common`~~ — accepted, pinned by a known-answer test.
- ~~**23.** On-chain tree does not fit one transaction at depth ≥ 11~~ — multi-transaction insertion.
- ~~**24.** Poseidon gas can be reduced further~~ — not doing it: reviewable Tolk code over ~2× gas.
- ~~**25.** `acton check` E004 false positive~~ — accepted: 11 warnings, all in tests.
- ~~**26.** Gas and storage prices~~ — testnet prices equal the emulator's (`scripts/testnet_config.tolk`).
- ~~**27.** Depth and history~~ — 20 / 30 / 4 approved.
- ~~**28.** Deposit cost with depth 20~~ — the depositor now pays the real cost (§26).
- ~~**29.** A failed deploy still activates the account~~ — `Init` in the deploy message, result checked.
- ~~**30.** `depositFee` has only a lower bound~~ — moot: the surplus is refunded.
- ~~**31.** Client must verify the pool address~~ — CLI and app check the canonical address.
- ~~**32.** Commitment 0 is accepted~~ — refused by clients and, since v2.1, by the contract (416).
- ~~**33.** Reserve arithmetic relies on `getOriginalBalance() − in.valueCoins`~~ — same prices on testnet, the cycles behaved as in the emulator.
- ~~**34.** `depositFee` must cover the whole insertion~~ — v2.1: the deposit value is computed from the network's prices (spec §30).
- ~~**35.** Gas price changes after deployment~~ — v2.1: the deposit value follows the prices; a rise mid-insertion stalls without loss (DV5).
- ~~**36.** Surplus fees are locked forever~~ — surplus refunded (spec §26).
- ~~**37.** Duplicate commitment withdrawal is not tested yet~~ — covered by `pool_race`.
- ~~**38.** Nullifier deletion horizon~~ — testnet config 21 equals the emulator's: horizon stands.
- ~~**39.** Pool side of the nullifier flow~~ — implemented in steps 7.5 and 7.6.
- ~~**40.** Spent-status check in the client~~ — full spent list from the history or a snapshot.
- ~~**41.** `WITHDRAW_MIN_VALUE = 0.2 TON` is provisional~~ — `withdrawMinValue` (spec §18).
- ~~**42.** Emulator global id is −239 (mainnet)~~ — testnet id −3 checked by the scripts.
- ~~**43.** Withdraw test artifacts depend on the pool code~~ — accepted; CI checks staleness.
- ~~**44.** Intermediate version~~ — done in step 7.6.
- ~~**45.** Payouts reveal amounts but not links~~ — no change.
- ~~**46.** Can a contract send a message with the `bounced` flag set?~~ — no: the validator clears `bounced` (`transaction.cpp`).
- ~~**47.** Out-of-gas in the nullifier burns the relayer's value~~ — accepted, with a re-check procedure.
- ~~**48.** Gas bounds depend on the TVM gas schedule~~ — accepted, with a re-check procedure.
- ~~**50.** `ton://transfer` link format has no current official spec~~ — TON Connect is the supported way; the link is a fallback.
- ~~**52.** Deployer secrets~~ — gitleaks clean over the history; CI job and pre-commit hook.
- ~~**54.** The CLI's proving key was rebuilt from the INSECURE seed at every run~~ — pinned proving key.
- ~~**55.** toncenter's testnet archival mode is often unavailable~~ — indexer first, fast fallback.
- ~~**56.** Benchmark page over plain HTTP on the LAN~~ — accepted, measurement only.
- ~~**57.** wasm-pack downloads `wasm-bindgen-cli` on first use~~ — built from source in CI.
- ~~**58.** A pool continuation can be delayed on the live network~~ — tested: withdrawals work and the insertion stays intact; app refuses to deposit meanwhile.
- ~~**59.** Deposit time and depositor in the indexer snapshot are not verifiable~~ — accepted, warnings are advisory.
- ~~**60.** Sync timing~~ — accepted; use Tor/VPN.
- ~~**61.** The TON Connect bridge sees the user's IP, wallet address and every transaction they sign~~ — accepted, warned on screen.
- ~~**62.** A relayer sees the IP and time of each withdrawal it relays~~ — accepted; use Tor, several relayers.
