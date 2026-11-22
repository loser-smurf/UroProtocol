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
| @ton/tolk-js (Tolk compiler)                        | 1.5.0                                                    |
| @ton-community/func-js (Blueprint peer dep, unused) | 0.11.0                                                   |
| jest                                                | 30.5.2                                                   |
| ts-jest                                             | 29.4.15                                                  |
| ts-node                                             | 10.9.2                                                   |
| typescript                                          | 5.9.3 (7.x not used: ts-jest/ts-node support unverified) |
| prettier                                            | 3.10.1                                                   |
| @types/jest                                         | 30.0.0                                                   |
| @types/node                                         | 22.20.5                                                  |

## Rust crates

None yet.
