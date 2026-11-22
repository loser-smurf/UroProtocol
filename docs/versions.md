# Pinned versions

Exact versions are locked in `Cargo.lock` and `package-lock.json`. This file records the direct dependencies and tools. Update it whenever one changes.

## Toolchain (local, 2026-11-22)

| Tool          | Version                                                                     |
| ------------- | --------------------------------------------------------------------------- |
| rustc / cargo | 1.98.1 (stable, via `rust-toolchain.toml`)                                  |
| Acton         | 1.2.1 (`[toolchain]` in `Acton.toml`; installed to `~/.acton/bin`)          |
| Tolk stdlib   | bundled with Acton 1.2.1 (`acton init` extracts it into `.acton/`, ignored) |
| node / npm    | 26.13.0 / 11.20.0 (only for `export-ton-verifier` and Prettier)             |

## npm (direct, exact)

| Package             | Version |
| ------------------- | ------- |
| export-ton-verifier | 3.0.3   |
| prettier            | 3.10.1  |

Removed on 2026-11-22 with the move to Acton: `@ton/blueprint`, `@ton/sandbox`, `@ton/test-utils`, `@ton/core`, `@ton/ton`, `@ton/crypto`, `@ton/tolk-js`, `@ton-community/func-js`, `jest`, `ts-jest`, `ts-node`, `typescript`, `@types/jest`, `@types/node`.

## Rust crates (direct, exact, `[workspace.dependencies]`)

| Crate                 | Version                                                                        |
| --------------------- | ------------------------------------------------------------------------------ |
| ark-bls12-381         | 0.6.0                                                                          |
| ark-crypto-primitives | 0.6.0 (features `std`, `sponge`; `constraints` in `circuits/withdraw`)         |
| ark-ff                | 0.6.0                                                                          |
| ark-groth16           | 0.6.0                                                                          |
| ark-r1cs-std          | 0.6.0                                                                          |
| ark-relations         | 0.6.0                                                                          |
| ark-serialize         | 0.6.0                                                                          |
| ark-snark             | 0.6.0                                                                          |
| ark-std               | 0.6.0                                                                          |
| serde_json            | 1.0.154                                                                        |
| serde                 | 1.0.229 (feature `derive`)                                                     |
| sha2                  | 0.10.9 (`extDataHash` reference; already transitive via ark-crypto-primitives) |
| getrandom             | 0.4.3 (`wasm_js` on `wasm32-unknown-unknown`)                                  |
| zeroize               | 1.9.2 (feature `alloc`)                                                        |
| proptest              | 1.11.0 (dev only; 1.12 needs Rust 1.88, above MSRV 1.85)                       |
