# Open questions

Anything uncertain goes here. Each item: the question, why it matters, current status.

1. **create-ton is deprecated in favour of acton.** `create-ton@0.34.0` prints "Deprecated. Use https://ton-blockchain.github.io/acton/". `@ton/blueprint` itself is not marked deprecated on npm (last publish 2026-09-30). The task requires Blueprint, so we stay on it. Open: should we evaluate acton? _Status: staying on Blueprint unless told otherwise._
2. **`npm audit` reports 21 vulnerabilities (18 moderate, 3 high)**, transitively through `@ton/blueprint` → `@ton/ton` and others. Dev tooling only, nothing ships to the chain. _Status: not investigated in detail; revisit before the testnet script._
3. **TypeScript 7 is the latest release**, but ts-jest 29 / ts-node 10 are not verified against it, so TS is pinned to 5.9.3. _Status: open._
4. **ESLint, cargo-audit, cargo-deny, wasm-pack are not installed yet.** They are in the required stack; they will be added with CI. _Status: open._
