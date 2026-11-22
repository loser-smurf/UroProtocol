# Task: build a Tornado Cash-style privacy pool on TON (native TON only), from scratch

Read `AGENTS.md` first and follow it. This prompt describes the task. `AGENTS.md` holds the stack, rules and invariants.

## Goal
Write, from scratch, a privacy pool for native TON (Gram). A user deposits a fixed amount into a pool contract, keeps a secret note, and later withdraws the same amount to any address using a zero-knowledge proof. The deposit and the withdrawal cannot be linked on-chain.

Do not copy or adapt code from other mixer projects. Reading public documentation and papers to understand the approach is fine. Write your own implementation from the design.

## Scope of this task
In scope:
- One pool contract per denomination. The denomination is a deploy-time parameter.
- Deposit and withdraw. Nothing else.
- Optional relayer fee in the withdrawal.
- Testnet only.

Out of scope (do not build): jettons, internal transfers (join-split), a UI, mainnet deployment, any admin or upgrade function.

## Tech stack
Use this stack. Verify crate names, package names and versions against the registries and docs before adding them. Pin exact versions in lockfiles and record them in `docs/versions.md`.

Smart contracts
- Language: Tolk. Use the current stable compiler and record its version. Prefer structs and typed messages over manual cell packing.
- Project tooling: Acton (`Acton.toml`). Build with `acton build`, test with `acton test` (tests in Tolk, `*.test.tolk`, Acton emulator), wrappers with `acton wrapper`, testnet scripts with `acton script`. Blueprint is deprecated and no longer compiles Tolk; do not use it.
- Verifier: generated with `export-ton-verifier` (Tolk output, Groth16, BLS12-381). Never edit the generated file by hand. Regenerate it from the verification key.

Circuits and cryptography (Rust, stable toolchain)
- arkworks: `ark-groth16`, `ark-bls12-381`, `ark-ff`, `ark-ec`, `ark-relations`, `ark-r1cs-std`, `ark-serialize`. Poseidon via arkworks' sponge primitives, or your own implementation checked against test vectors.
- Property tests with `proptest`. Consider fuzzing the Merkle tree and note parsing.

Prover and client logic
- `crates/prover` compiles to WASM with `wasm-pack` and `wasm-bindgen`. Keep it free of OS-specific dependencies so the same code runs natively and in the browser.

Indexer and relayer (Rust)
- `tokio` for async, `serde` for data, `axum` for the relayer HTTP API.
- Reading the chain: an actively maintained Rust TON client crate (check `tonlib-core` and `tonlib-client`) or the HTTP API of a public TON provider. Choose one, justify it in the spec, and wrap it behind a small trait so it can be swapped.

Testing and quality
- Rust: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `cargo audit`, `cargo deny`.
- Tolk: `acton fmt --check`, `acton check`, `acton test`. Prettier for Markdown and JSON.
- CI (GitHub Actions) running all of the above on every push.
- Shared test vectors live in `crates/common` as JSON. The Tolk contract tests and the Rust tests load the same vectors. Acton tests cannot parse JSON, so the Rust side writes a binary companion file with the same data next to each JSON file (see `circuits/toy-multiply` for the layout); Tolk tests read it with `fs.readBytes`.

Network
- TON testnet only. Keep endpoints and keys in `.env` (git-ignored), with an `.env.example` that contains no secrets.

## Protocol outline (starting point, challenge it if you see a problem)
- A note is a pair `(nullifier, secret)`, chosen randomly on the client.
- `commitment = H(nullifier, secret)`. The commitment is a leaf in an incremental Merkle tree held by the pool.
- A withdrawal publishes `nullifierHash = H(nullifier)` and a Groth16 proof that:
  - the prover knows `(nullifier, secret)` for some leaf in a tree with a known root,
  - `nullifierHash` is derived from that same nullifier,
  - the proof is bound to `recipient`, `relayer` and `fee`.
- Public inputs: `root`, `nullifierHash`, `recipient`, `relayer`, `fee`.
- The pool checks the root is in its recent-roots history, the nullifier is unspent, and the proof is valid. Then it records the nullifier and pays out.
- Proof system: Groth16 over BLS12-381. Tree depth is a parameter, start with a small value for tests.

## Decisions to make, with a written trade-off
Before coding, write `docs/spec.md` and propose your choice for each item below. Give two or three sentences of trade-off per item and wait for my approval.

1. Hash function for the tree and commitments (Poseidon vs a native TVM hash), considering gas in the contract and constraint count in the circuit.
2. Where the Merkle tree is updated: computing hashes in the contract, or verifying an off-chain insertion proof.
3. Whether the verifier is a separate contract or lives inside the pool, considering TON's asynchronous messages and the double-spend window.
4. How nullifiers are stored (child shard contracts addressed by the nullifier hash) and how a withdrawal reserves a nullifier safely.
5. How deposits are matched to the denomination and how storage and gas reserves are handled.
6. Tree depth and the size of the roots history.

## Deliverables, in order
Stop after each step, show the test results and wait for my go-ahead.

1. `docs/spec.md` and `docs/threat-model.md`: protocol, message flow between contracts, invariants, attacks considered.
2. `crates/common`: hash, Merkle tree, note format and shared test vectors.
3. `circuits/withdraw`: the arkworks circuit with tests: valid witness, wrong secret, wrong root, wrong nullifier hash, wrong recipient/relayer/fee.
4. Verifier generated with `export-ton-verifier` and an Acton test with a real proof from the Rust prover. Local test setup only, clearly marked insecure.
5. Contracts in Tolk: pool and nullifier shards. Acton tests for deposit and withdraw, including these failure cases:
   - double spend of one nullifier,
   - proof for a different recipient,
   - wrong deposit amount,
   - unknown root,
   - malformed proof,
   - bounced messages on every outgoing message.
6. A short testnet script: deploy a pool, deposit, withdraw. Only after steps 1 to 5 pass.

## Working rules for this task
- Plan first. Do not write contracts or circuits before the spec is approved.
- Small steps. Run `cargo test --workspace` and `acton test` after each change and report the real output.
- Check TON and Tolk behavior against docs.ton.org and the installed compiler version, not from memory. If unsure, say so.
- Do not claim something works unless a test shows it. List what is untested at the end of every step.
- If an invariant in `AGENTS.md` conflicts with a design choice, stop and ask.
- Do not add dependencies, change the curve, hash or proof system, deploy anywhere, or use real keys without asking.
- Keep a `docs/open-questions.md` for anything uncertain, and update it as you go.

## First action
Do not write code yet. Read `AGENTS.md`, then write `docs/spec.md` with your proposal for the six decisions above, and ask me any questions you have.