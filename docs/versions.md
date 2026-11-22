# Pinned versions

Exact versions are locked in `Cargo.lock` and `package-lock.json`. This file records the direct dependencies and tools. Update it whenever one changes.

## Toolchain (local, 2026-11-22)

| Tool                       | Version                                                                         |
| -------------------------- | ------------------------------------------------------------------------------- |
| rustc / cargo              | 1.98.1 (stable, via `rust-toolchain.toml`)                                      |
| node                       | 26.13.0                                                                         |
| npm                        | 11.20.0                                                                         |
| create-ton (scaffold only) | 0.34.0 — prints a deprecation notice pointing to acton, see `open-questions.md` |

## npm (direct, exact)

| Package                                             | Version                                                  |
| --------------------------------------------------- | -------------------------------------------------------- |
| @ton/core                                           | 0.63.1                                                   |
| @ton/blueprint                                      | 0.47.1                                                   |
| @ton/sandbox                                        | 0.45.0                                                   |
| @ton/test-utils                                     | 0.12.0                                                   |
| @ton/ton                                            | 16.3.0                                                   |
| @ton/crypto                                         | 3.3.0                                                    |
| @ton/tolk-js (Tolk compiler, reports Tolk 1.5.0)    | 1.5.0                                                    |
| @ton-community/func-js (Blueprint peer dep, unused) | 0.11.0                                                   |
| jest                                                | 30.5.2                                                   |
| ts-jest                                             | 29.4.15                                                  |
| ts-node                                             | 10.9.2                                                   |
| typescript                                          | 5.9.3 (7.x not used: ts-jest/ts-node support unverified) |
| export-ton-verifier                                 | 3.0.3                                                    |
| prettier                                            | 3.10.1                                                   |
| @types/jest                                         | 30.0.0                                                   |
| @types/node                                         | 22.20.5                                                  |

## Rust crates (direct, exact, `[workspace.dependencies]`)

| Crate         | Version |
| ------------- | ------- |
| ark-bls12-381 | 0.6.0   |
| ark-ff        | 0.6.0   |
| ark-groth16   | 0.6.0   |
| ark-r1cs-std  | 0.6.0   |
| ark-relations | 0.6.0   |
| ark-serialize | 0.6.0   |
| ark-snark     | 0.6.0   |
| ark-std       | 0.6.0   |
| serde_json    | 1.0.154 |
