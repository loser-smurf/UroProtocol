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

## Testnet

| Item             | Value                                                                                                                                     |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Pools v2.1 (§30) | 1, 10, 50, 100 TON deployed 2026-11-24, 1000 TON not deployed yet; addresses in spec §30 (v2 `kQCd6Nadh4…` and v1 `kQCYWc_g…` superseded) |
| Deployer wallet  | Acton wallet `deployer-v5` (W5, `v5r1`), local store                                                                                      |
| API              | toncenter v2 testnet; key in `.env` as `TONCENTER_TESTNET_API_KEY`                                                                        |

Prover (`crates/prover`, step 10): `wasm-bindgen` 0.2.130 (wasm32 only); tool `wasm-pack` 0.15.1 (`cargo install --locked`), which uses `wasm-bindgen-cli` 0.2.130 (CI builds it from source with `cargo install --locked`, question 57). `ark-groth16` is used without default features; `withdraw/parallel` turns rayon on for native builds only.

Web client (`app/`, approved 2026-11-23, step 12), npm dev dependencies, exact versions, each released at least two weeks before it was added: `vite` 8.3.6, `svelte` 5.57.3, `@sveltejs/vite-plugin-svelte` 7.3.1, `typescript` 5.9.3 (not 7.x: `svelte-check` supports TypeScript up to 6), `svelte-check` 4.7.8, `@tonconnect/sdk` 5.0.0 (with `@tonconnect/protocol` 3.0.0 and its isomorphic fetch/eventsource shims), `@playwright/test` 1.65.0 (Chromium headless shell 158 for tests). `qrcode-generator` 2.0.4 (added 2026-11-24 with the owner's approval: the QR code for connecting a wallet; MIT, no dependencies, no network code, drawn as an SVG path so the CSP is unchanged). Only Svelte's runtime, `@tonconnect/sdk` and `qrcode-generator` end up in the bundle. The SDK's analytics (`analytics.ton.org`) are turned off and its wallets list (`config.ton.org`) is replaced by `app/public/wallets.json`. `npm audit`: 0 since 2026-11-23 (`npm audit fix` moved snarkjs's `bfj` to 7.0.2 within its `^7.0.2` range, which drops `jsonpath` and the vulnerable `underscore`; generated artifacts byte-identical).

Indexer (`crates/indexer`, approved 2026-11-23, step 11): `axum` 0.8.9 with `default-features = false`, features `http1` and `tokio` only (no `tracing`, `json`, `query`, `form`), and `tokio` 1.54.1 with `rt-multi-thread` and `net`. Only the indexer depends on them; the CLI, `common` and the prover do not. CI checks that the HTTP stack pulls in no logging crate.

CLI (`crates/cli`, approved 2026-11-23): `ureq` 3.5.2, `default-features = false`, `rustls` only (no gzip, no native-tls). It pulls in, among others, `rustls` 0.23.46, `ring` 0.17.14, `rustls-webpki` 0.103.17, `webpki-roots` 1.0.12, `http` 1.5.0, `httparse` 1.10.1, `ureq-proto` 0.7.1 and `base64` 0.23.1 (exact set in `Cargo.lock`). The prover and `common` do not depend on it.

Mass test (`crates/loadtest`, approved 2026-11-24, testnet only): `ed25519-dalek` 2.2.0 with `std` and `zeroize` only (no `fast` tables, no `rand_core`), for the signatures of its own W5 test wallets. It pulls in `curve25519-dalek` 4.1.3, `ed25519` 2.2.3 and `signature` 2.2.0, and uses the workspace `sha2` 0.10.9. No other crate depends on it: the prover, `common`, the CLI and the clients never sign wallet messages.

## Security tools (2026-11-23, questions 4 and 52)

| Tool        | Version | Use                                                                                                                    |
| ----------- | ------- | ---------------------------------------------------------------------------------------------------------------------- |
| cargo-audit | 0.23.0  | `cargo audit --deny warnings`; justified ignores in `.cargo/audit.toml`                                                |
| cargo-deny  | 0.22.0  | `cargo deny check` (`deny.toml`: permissive licences, crates.io only)                                                  |
| gitleaks    | 8.30.1  | whole history in CI (binary pinned by SHA-256); `scripts/hooks/pre-commit` (`git config core.hooksPath scripts/hooks`) |

ESLint is not added: `svelte-check` (strict TypeScript) and Prettier cover the app, and ESLint would add about a hundred dev packages for no security check we lack.

## CI actions (pinned by commit SHA, `.github/workflows/ci.yml`)

| Action                     | Version | Commit                                     |
| -------------------------- | ------- | ------------------------------------------ |
| actions/checkout           | v6.0.2  | `de0fac2e4500dabe0009e67214ff5f5447ce83dd` |
| ton-blockchain/setup-acton | v1.2.0  | `0f9f436843d740466cae2d7411ff59072dde942e` |
| actions/setup-node         | v7.1.0  | `949feb2413d6458794dcd2491c4babbbce0c15c1` |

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
