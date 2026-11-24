# UroProtocol

A privacy pool for native TON, written from scratch. You deposit a fixed amount and later withdraw it to an unrelated address with a zero-knowledge proof (Groth16 over BLS12-381, Poseidon hash). The chain cannot tell which deposit a withdrawal came from.

> **Unaudited. Testnet only.** The deployed v2.1 pools still use the INSECURE fixed-seed keys: anyone can forge proofs. They are being replaced by testnet v2 pools whose keys the project owner generates alone (spec §1b): not an MPC ceremony, so users trust the owner. Never send real funds. A production pool needs an MPC ceremony and an audit.

## Status (2026-11-23)

| Part                    | State                                                                                                                                                                                                                                                                                                                                                                                                              |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Contracts (Tolk, Acton) | Pool and nullifier: deposit, multi-transaction Merkle insertion, fee refund, withdraw with on-chain proof verification, payouts, bounces                                                                                                                                                                                                                                                                           |
| Circuit                 | Withdraw circuit, 5 320 constraints at depth 20; proof in 1.5 s in the browser (WASM, one thread)                                                                                                                                                                                                                                                                                                                  |
| CLI `tonpool`           | Notes, deposit, sync, status, withdraw (own wallet or relayer)                                                                                                                                                                                                                                                                                                                                                     |
| Indexer, relayer        | `tonpool-indexer` (whole-pool snapshots) and `tonpool-relayer` (checks a withdrawal like the pool, then sends it); no logs                                                                                                                                                                                                                                                                                         |
| Web client              | Svelte 5, strict CSP, TON Connect, WASM prover in a Web Worker, reproducible build                                                                                                                                                                                                                                                                                                                                 |
| Testnet                 | Code v2.1 (spec §30): five pools of 1, 10, 50, 100 and 1000 TON; a deposit carries the denomination plus gas at the network's prices (~0.227 TON, ~0.074 back); relayer fee the gas of a withdrawal plus 15 %, the same for every pool (0.05 TON today). 1–100 TON deployed 2026-11-24 (1000 TON not yet), no v2.1 cycle run yet; v2 (`kQCd6Nadh4…`) ran the full cycle through the web client, v1 through the CLI |
| Tests                   | 146 Rust, 189 Acton (emulator), Playwright privacy tests, static repository checks; `cargo audit`, `cargo deny`, `npm audit` and `gitleaks` clean                                                                                                                                                                                                                                                                  |

Open items (MPC setup, phone timing, pool v3, scaling) are in [`docs/open-questions.md`](docs/open-questions.md).

## Documents

| File                                                       | What                                                                               |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| [`docs/spec.md`](docs/spec.md)                             | Invariants, the design decisions and every measured number                         |
| [`docs/threat-model.md`](docs/threat-model.md)             | Every attack considered, its mitigation and the test that covers it                |
| [`docs/open-questions.md`](docs/open-questions.md)         | What is still open; resolved questions crossed out                                 |
| [`docs/resolved-questions.md`](docs/resolved-questions.md) | Each settled question with its decision and where it is tested                     |
| [`docs/versions.md`](docs/versions.md)                     | Pinned tools, dependencies and CI actions                                          |
| [`docs/testnet-launch.md`](docs/testnet-launch.md)         | Putting the web client, indexer and relayer online for a public testnet test       |
| [`LICENSING.md`](LICENSING.md)                             | Contracts GPL-3.0-or-later (generated verifier), everything else MIT OR Apache-2.0 |

## Layout

| Path              | What                                                                                         |
| ----------------- | -------------------------------------------------------------------------------------------- |
| `contracts/`      | Tolk sources: pool, nullifier, Poseidon, Merkle tree, generated verifiers                    |
| `wrappers/`       | Tolk wrappers generated by `acton wrapper`                                                   |
| `tests/`          | Acton tests in Tolk (emulator)                                                               |
| `scripts/`        | Acton scripts (testnet only), repository checks, git hook                                    |
| `crates/common`   | Hash, Merkle tree, note format, TON cells and addresses, shared vectors                      |
| `crates/poolsync` | Pool history, snapshots and root checks without network                                      |
| `crates/prover`   | Proving and client logic; builds for `wasm32-unknown-unknown`                                |
| `crates/cli`      | `tonpool` CLI                                                                                |
| `crates/indexer`  | `tonpool-indexer`                                                                            |
| `crates/relayer`  | `tonpool-relayer`                                                                            |
| `circuits/`       | arkworks circuits (withdraw; toy multiply for the verifier format)                           |
| `keys/`           | withdraw key sets: `insecure-test` (tests only), `testnet-v2` (owner's solo setup), `ACTIVE` |
| `app/`            | Web client                                                                                   |
| `web/`            | Prover benchmark page                                                                        |

## Commands

Acton 1.2.1 lives in `~/.acton/bin` (`export PATH="$HOME/.acton/bin:$PATH"`). Testnet wallets are kept by `acton wallet`, never in the repository; the toncenter key goes in `.env` (see `.env.example`).

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
acton fmt --check && acton check && acton test
npx prettier --check .
cargo audit --deny warnings && cargo deny check && npm audit
sh scripts/check_repo.sh                     # no test code in contracts, message union, secret files, hook
git config core.hooksPath scripts/hooks      # once: gitleaks pre-commit hook (brew install gitleaks)

npm run gen:insecure-keys   # INSECURE test key set (keys/insecure-test), from its fixed seed
npm run gen:withdraw        # verifier, pool code, proofs, e2e vectors from the active key set (keys/ACTIVE)
npm run gen:nullifier-code  # nullifier code BOC and address vectors
npm run gen:toy             # toy verifier and wrapper (INSECURE setup)

cargo run -p cli --bin tonpool -- <note new | deposit | sync | status | withdraw>
cargo run -p indexer --bin tonpool-indexer                          # every pool, 127.0.0.1:8787
RELAYER_ADDRESS=<wallet> cargo run -p relayer --bin tonpool-relayer   # every pool, one wallet, 127.0.0.1:8788
cargo run --release -p loadtest --bin tonpool-loadtest -- --dry-run   # testnet mass test (docs/testnet-launch.md §6)

npm run build:app && npm run serve:app   # web client on 127.0.0.1:4173 (app/dist only)
npm run test:app                         # Playwright, mocked chain
npm run check:app-repro                  # rebuild HEAD in a fresh worktree, compare SHA256SUMS

acton script scripts/deploy_pool.tolk --net testnet <denomination>   # one pool: 1000000000, 10000000000, 50000000000, 100000000000, 1000000000000
acton script scripts/testnet_config.tolk --net testnet   # read-only: testnet prices vs the emulator
```

## Development rules

- **Security and anonymity come before features, speed and gas.** Fail closed: on any doubt, reject. Check everything, then write state, then send messages.
- **Attack before feature.** Every handler, gadget or client function first gets its abuse cases in the threat model, then negative tests, then code. Every new test is checked by a mutation.
- **No silent assumptions.** Every assumption about TON behaviour is covered by a test or listed as an open question.
- **Secrets** (notes, `nullifier`, `secret`, witnesses) come only from a CSPRNG, are never logged or sent anywhere, and never leave the user's device.
- **The generated verifier is never edited by hand**; it is regenerated from the verification key.
- No code is copied or adapted from other mixer projects.
