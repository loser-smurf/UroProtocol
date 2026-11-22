# AGENTS.md

Privacy pool for native TON (Tornado Cash-style), written from scratch. The task itself is in `TASK_PROMPT.md`. This file holds the stack, the repository layout, the working rules and the invariants. If a design choice conflicts with an invariant below, stop and ask.

## Repository layout

| Path            | What                                                              |
| --------------- | ----------------------------------------------------------------- |
| `contracts/`    | Tolk sources (pool, nullifier shards, generated verifier)         |
| `wrappers/`     | TypeScript wrappers and `*.compile.ts` (Blueprint)                |
| `tests/`        | Blueprint / `@ton/sandbox` tests (`*.spec.ts`)                    |
| `scripts/`      | Blueprint scripts (testnet only)                                  |
| `crates/common` | Hash, Merkle tree, note format, shared JSON test vectors          |
| `crates/prover` | Proving and client logic; must build for `wasm32-unknown-unknown` |
| `circuits/`     | arkworks circuits, one crate per circuit                          |
| `docs/`         | `spec.md`, `threat-model.md`, `open-questions.md`, `versions.md`  |

## Stack

- Contracts: Tolk (current stable compiler via `@ton/tolk-js`), Blueprint, `@ton/sandbox`, `@ton/core`, `@ton/ton`.
- Verifier: generated with `export-ton-verifier` (Tolk, Groth16, BLS12-381). Never edit the generated file by hand; regenerate it from the verification key.
- Circuits and crypto: Rust stable, arkworks (`ark-groth16`, `ark-bls12-381`, `ark-ff`, `ark-ec`, `ark-relations`, `ark-r1cs-std`, `ark-serialize`), `proptest`.
- Prover: `wasm-pack` + `wasm-bindgen`, no OS-specific dependencies.
- Indexer and relayer: `tokio`, `serde`, `axum`; chain access behind a small trait.
- Quality: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `cargo audit`, `cargo deny`; Prettier, ESLint, Jest. CI on GitHub Actions.
- Exact versions are pinned in `Cargo.lock` / `package-lock.json` and recorded in `docs/versions.md`.

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run gen:toy          # regenerate toy artifacts + verifier (INSECURE setup)
npx blueprint test       # = jest; Tolk is compiled via @ton/tolk-js, see open-questions #5
npx prettier --check .
```

## Working rules

- Plan first: no contracts or circuits for the pool before `docs/spec.md` is approved.
- Small steps. After each change run `cargo test --workspace` and `npx blueprint test` and report the real output.
- Check TON and Tolk behaviour against docs.ton.org and the installed compiler, not from memory. If unsure, say so.
- Never claim something works without a test that shows it. List what is untested at the end of every step.
- Ask before adding dependencies, changing the curve, hash or proof system, deploying anywhere, or using real keys.
- Testnet only. Endpoints and keys live in `.env` (git-ignored); `.env.example` holds no secrets.
- Do not copy or adapt code from other mixer projects.
- Record anything uncertain in `docs/open-questions.md`.

## Invariants (draft — to be confirmed in `docs/spec.md`)

1. **Conservation.** The pool pays out at most one denomination per accepted deposit. Its balance never drops below `denomination × (deposits − withdrawals)` plus the storage reserve.
2. **Single spend.** A nullifier hash is accepted at most once, including under concurrent or reordered messages and bounces.
3. **No payout without proof.** Funds leave the pool only after a valid Groth16 proof for a root from the pool's own history and an unspent nullifier.
4. **Binding.** `recipient`, `relayer` and `fee` are public inputs; changing any of them invalidates the proof. `fee ≤ denomination`.
5. **Exact deposits.** A deposit is accepted only with the exact denomination plus the documented gas/storage part; anything else is rejected and returned.
6. **No privileged roles.** No admin, owner, upgrade or withdrawal-of-funds path besides the proof-based withdraw.
7. **Generated verifier.** The verifier code equals the output of `export-ton-verifier` for the committed verification key.
8. **Bounce safety.** Every outgoing message has a defined bounce handler that restores a consistent state.
