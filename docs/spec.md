# Specification

Status of the six design decisions of the project. A decision is final only when marked **Approved**. #4–#6 were approved on 2026-11-23 under the owner's instruction to decide every open question (§29).

| #   | Decision                                   | Status                                                       |
| --- | ------------------------------------------ | ------------------------------------------------------------ |
| 1   | Hash function                              | **Approved**                                                 |
| 2   | Where the Merkle tree is updated           | **Approved**                                                 |
| 3   | Verifier: separate contract or inside pool | **Approved** (inside the pool, §14)                          |
| 4   | Nullifier storage and reservation          | **Approved** (one contract per nullifier, pool flow §12–§17) |
| 5   | Deposit matching, storage and gas reserves | **Approved** (exact value §9, `depositFee` §10, refund §26)  |
| 6   | Tree depth and roots-history size          | **Approved** (depth 20, history 30, 4 levels per step; §29)  |

## Invariants

1. **Conservation.** The pool pays out at most one denomination per accepted deposit. Its balance never drops below `denomination × (deposits − withdrawals)` plus the storage reserve.
2. **Single spend.** A nullifier hash is accepted at most once, including under concurrent or reordered messages and bounces.
3. **No payout without proof.** Funds leave the pool only after a valid Groth16 proof for a root from the pool's own history and an unspent nullifier.
4. **Binding.** `recipient`, `relayer` and `fee` are public inputs; changing any of them invalidates the proof. `fee ≤ denomination`.
5. **Exact deposits.** A deposit is accepted only with the exact denomination plus the documented gas/storage part; anything else is rejected and returned.
6. **No privileged roles.** No admin, owner, upgrade or withdrawal-of-funds path besides the proof-based withdraw.
7. **Generated verifier.** The verifier code equals the output of `export-ton-verifier` for the committed verification key.
8. **Bounce safety.** Every outgoing message has a defined bounce handler that restores a consistent state.
9. **Domain separation.** A proof is valid for exactly one pool on one network: the pool address and network id are bound into the proof (directly or via a hash of public inputs). Replaying a proof on another pool, denomination or network fails.
10. **Canonical inputs.** All public inputs are reduced field elements (`< r`); encodings of addresses and amounts are injective. Non-canonical inputs are rejected before verification.
11. **Sound circuit.** Every private witness is fully constrained; for any public input, only a prover who knows a matching `(nullifier, secret)` and leaf in the tree can produce an accepted proof.
12. **Unlinkability.** Apart from what the proof reveals (`root`, `nullifierHash`, bound public inputs), nothing in deposit or withdraw messages, contract state or emitted data links a withdrawal to a specific deposit.
13. **Secrets stay client-side.** No component other than the user's own client ever receives notes, `nullifier`, `secret` or witnesses.
14. **Bounded resources.** Every handler has a documented worst-case gas cost independent of the number of deposits; no user can make another user's operation fail by growing state.

Every invariant is referenced by number in this spec, the threat model and the tests.

## Anonymity rules

The question for every change: **"Does this create a link between a deposit and a withdrawal, or shrink the anonymity set?"** If the answer is not a clear "no", the change needs its own approved spec.

- **On-chain fingerprinting.** Deposit and withdraw messages have a fixed shape: same opcode layout, same attached gas/forward amounts, no comments, no free-form fields, no `query_id` derived from user data. Clients must not be distinguishable by how they build messages.
- **Minimal on-chain data.** The pool stores and emits only what the protocol needs (commitment, leaf index, roots, nullifier hashes). No extra metadata, no sender addresses in withdraw-side state.
- **Fixed denominations.** Each pool has exactly one denomination. Do not add features (arbitrary amounts, partial withdrawals, top-ups) to a pool without a separate approved spec, because they split the anonymity set.
- **Withdraw without a funded address.** The relayer path must work for a fresh recipient with zero balance; otherwise users fund the recipient from a linked address.
- **Client is local-first.** Proofs are generated on the user's device. Notes and witnesses never leave it: not to the relayer, not to the indexer, not to any server.
- **No leaking queries.** The client downloads the full deposit list or tree (or a whole fixed-size chunk) from the indexer; it never asks for "the path for leaf N" or "the deposit with commitment X", since that request alone reveals which deposit is theirs.
- **No telemetry.** No analytics, crash reporters, CDN fonts/scripts or other third-party requests in the client or prover. Tor- and VPN-friendly by design.
- **Relayer and indexer keep no linkable logs.** No IP addresses, user agents or timing logs tied to nullifier hashes, recipients or proofs. No accounts, no sign-up.
- **Warn the user** about patterns that hurt anonymity: withdrawing shortly after depositing, a small anonymity set, reusing the deposit address as recipient, unique amounts around the pool. Show the current anonymity set size.
- **Note format** contains only what is needed to withdraw (version, network, pool, denomination, secret material). Never the deposit tx hash, depositor address or timestamps.

## 1. Hash function — Poseidon (Approved 2026-11-22)

**Choice.** Poseidon over the BLS12-381 scalar field `Fr` for every hash in the protocol: the note commitment, the nullifier hash and the Merkle tree nodes. Chosen by the project owner; the deciding criteria were privacy and security, not gas.

**Options considered.**

| Option        | Security                                                                            | Privacy impact                                                                                                      |
| ------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **Poseidon**  | Designed for SNARKs, widely analysed, used in production ZK systems                 | Small circuit: proof is generated on the user's own device (also in WASM), so notes and witnesses never leave it    |
| SHA-256 (TVM) | Most studied of the three; native opcode in TVM                                     | Circuit is roughly 300× larger, so proving in the browser becomes impractical and pushes users to outsource proving |
| MiMC          | SNARK-friendly but with a thinner security margin and more algebraic attack results | Same as Poseidon                                                                                                    |

**Why Poseidon.** SHA-256 alone is the most conservative hash, but a SHA-256 tree makes the withdraw circuit so large that users would delegate proof generation to a server. That server would see the note. This breaks the anonymity rule that secrets stay client-side. MiMC keeps the circuit small but has a weaker security margin than Poseidon. Poseidon gives a small circuit and a sound security margin.

A quick check before the measurement was cancelled gave about 240 R1CS constraints for one 2-to-1 Poseidon hash and about 74 000 for SHA-256 over 64 bytes. These numbers are indicative only; the measurement code was removed.

**Parameters (to be fixed and tested in step 2).**

- Field: BLS12-381 `Fr`.
- Width `t = 3` (rate 2, capacity 1), S-box `x^5`, `R_F = 8` full rounds, `R_P = 57` partial rounds. Target: 128-bit security.
- Round constants and MDS matrix generated with the Grain LFSR from the Poseidon paper.
- To verify in step 2: `gcd(5, r − 1) = 1` (so `x^5` is a permutation of `Fr`), and the round numbers against the paper's parameter script for this field.

**Domain separation.** Each use of the hash gets its own domain tag in the capacity element, so a value of one kind can never be accepted as another:

- `commitment = Poseidon_commit(nullifier, secret)`
- `nullifierHash = Poseidon_nullifier(nullifier)`
- `node = Poseidon_node(left, right)`

This stops, for example, an internal tree node from being presented as a leaf. The exact tags and padding are fixed in step 2 together with the test vectors.

**Implementation.**

- Rust and circuit: arkworks sponge primitives (`ark-crypto-primitives`, `sponge` + `constraints`). This dependency is listed in the task stack; it will be added in step 2.
- The Rust implementation is checked against independent test vectors; the shared vectors live in `crates/common` as JSON.
- Any on-chain Poseidon (Tolk) must match the Rust output bit for bit on the same vectors.

**Consequences.**

- TVM has no Poseidon opcode. Hashing in the contract has to be written in Tolk with 257-bit integer arithmetic, and its gas cost is unknown. This directly affects decision 2 (on-chain tree update versus off-chain insertion proof). See `open-questions.md`.
- The contract never needs SHA-256 for protocol data. TVM's native hashes stay available for addresses and message handling only.

### 1a. Implementation details (step 2)

**Status:** hash layout, domain tags, field encoding and Merkle tree **Approved 2026-11-23**. Note string format: fixed in step 9.1 (see below).

Implemented in `crates/common`. These choices are fixed by the shared vectors in `crates/common/vectors/`, so changing them later means regenerating every vector, the circuit and the contract tests.

- **Parameters checked.** arkworks' Grain LFSR output equals the reference implementation (`hadeshash`, `poseidonperm_x5_255_3.sage`): first 6 and last 3 round constants, the full MDS matrix and the permutation test vector `[0, 1, 2]`. `gcd(5, r − 1) = 1` is tested. `(R_F, R_P) = (8, 57)` satisfies every security inequality of the current reference script (`generate_params_poseidon.sage`, including the Gröbner cost bound of eprint 2023/537), M = 128, and so does its base `(6, 53)` with the reference margin removed. The reference search gives `(8, 56)` for this field; 57 is one partial round more (the original paper's value). Literature after 2022 checked on 2026-11-24: open question 14.
- **Hash layout.** One permutation per hash, tag in the capacity element, output `state[1]`: `H_d(a, b) = Poseidon([d, a, b])[1]`.
    - `commitment = H_1(nullifier, secret)`
    - `nullifierHash = H_2(nullifier, 0)`
    - `node = H_3(left, right)`
- **Field encoding.** Every field element at a boundary is 32 bytes big-endian (or `0x` + 64 lowercase hex) and must be `< r`. Decoders reject, never reduce.
- **Merkle tree.** Leaves fill left to right. Empty leaf `ZERO_LEAF = 0`; `zeros[h + 1] = node(zeros[h], zeros[h])`. Insertion updates `filledSubtrees` with exactly `depth` hashes. The root history is a ring buffer; the empty root is its first entry; slots never written are not roots. A path's index must be `< 2^depth`.
- **Note secrets.** `nullifier` and `secret` are 31 bytes each from `getrandom` (`crypto.getRandomValues` in the browser), mapped to `Fr` big-endian. 31 bytes are always `< r`, so the mapping is injective. All-zero values are rejected as a broken RNG.
- **Note string** (step 9.1, 2026-11-23). `tonpool-v1-<mainnet|testnet>-0:<pool account id, 64 hex>-<denomination, nanoton>-<hex>`, `hex = nullifier ‖ secret ‖ checksum` (31 + 31 + 4 bytes, 132 lowercase hex), `checksum = SHA-256(everything before <hex> ‖ nullifier ‖ secret)[0..4]`. Lowercase hex, no leading zeros, denomination `1 ..= 2^120 − 1`; only basechain pools (`-1` would contain the separator). The parser accepts only canonical strings and checks version, then checksum; `parse_for(network)` also rejects a note for another network (`WrongNetwork`). Every single-digit change and adjacent swap in the secret part, and any well-formed header edit, is rejected as `BadChecksum` (tested). The note holds no tx hash, depositor address or timestamp. Replaces the earlier `uro:v1:…` proposal; no note of the old form was ever issued.

### 1b. Trusted setup: the owner's solo setup for testnet v2 (owner's decision, 2026-11-24)

**Decision.** The withdraw circuit's keys for the testnet pools come from a **solo trusted setup by the project owner**, run once, locally, with operating-system randomness that nobody stores. It is **not an MPC ceremony**: users must trust the owner not to have kept the randomness. Acceptable for testnet only; mainnet needs a real ceremony (open question 68).

**Key sets** (`withdraw::keys`, folder `keys/`):

| Set             | Made by                                           | Used by                                                                                      |
| --------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `insecure-test` | fixed public seed (`npm run gen:insecure-keys`)   | Rust tests only (circuit, cross-rejection); until the switch also the active set             |
| `testnet-v2`    | the owner's `gen-keys --production-testnet`, once | the pool code (verifier), the clients, the Acton tests' proofs (FAKE notes, seeded blinding) |

The INSECURE setup function itself (`withdraw::insecure_setup`) is compiled only for the `withdraw` crate's tests and with the feature `insecure-test-keys` (the test generator), never into a client. Each set is `withdraw_pk.bin` (uncompressed), `withdraw_vk.json` (the input of `export-ton-verifier`) and `keys.sha256`. Reading a set checks both hashes and that the verification key is the one inside the proving key. `keys/ACTIVE` names the set the pool code and the clients use; `scripts/switch_keys.sh` switches it (three files) and regenerates the verifier, the pool code (recording the VK hash in `pool_code.keys`) and the test proofs.

**`gen-keys`** (feature `production-setup`, never compiled into a client): `getrandom` for every sampled value, no seed, no state. The setup's secret values (tau, alpha, beta, gamma, delta) exist only inside arkworks' setup function and are dropped there; arkworks does not zeroize them, so they may stay in freed memory until the process exits. Before writing, it proves a FAKE note with the new key and checks that the new VK accepts it and the test VK does not. It refuses in CI, without a terminal, without the typed confirmation, and if any key file exists.

**Deployment** (`scripts/deploy_testnet_v2.sh`): only with `testnet-v2` active and every link checked (key hashes → verifier equal to `export-ton-verifier`'s output → pool code built from that VK → clients pinning it → clean tree); from the wallet `deployer-testnet-v2`; then `deployments/testnet.json` and an on-chain check that each pool runs the embedded code (`tonpool-deployment verify`). The relayer sends from `relayer-testnet-v2`. `deployer-v5` (the v2.1 wallet) is never used again: its mnemonic is exposed.

**The v2.1 pools** (INSECURE keys) are deprecated once `testnet-v2` is active: the clients name them as such, deposits into them are closed, and this version cannot withdraw from them (the CLI of tag `testnet-v2.1-insecure` can). They held no unspent deposit on 2026-11-24.

**Status (2026-11-24):** keys generated once on the owner's machine at the owner's instruction (`gen-keys`, run through a pseudo-terminal by the owner's coding agent; OS randomness, never printed or stored), committed and active. **Deployed 2026-11-29** (below). The earlier `deployer-testnet-v2` turned out to hold the same exposed key as `deployer-v5` (same address); it was replaced by a fresh wallet under the same name (`kQAhyerHA5Dsao0D1HnZq_dFUWshsoFSifJWlWxWfO5qSD1l`, OS randomness, mnemonic only in the system keyring, funded from the faucet) before the deploy.

| File               | SHA-256                                                            |
| ------------------ | ------------------------------------------------------------------ |
| `withdraw_pk.bin`  | `a2c771653ce5d4c344bb6270c8334b5e4dd72700b365b9ed3543b185091bbfc3` |
| `withdraw_vk.json` | `4c987bdd7ea817aaf37dea0b21972177f69bf12eaa941f5744bd4495d91b0fe3` |

Pool code hash `fc54bf5aaa8279298267b6256da7013116acc03435588b8fb6917e9c7fcf1ca7`. Testnet v2 pools (deployed 2026-11-29, `deployments/testnet.json`; `tonpool-deployment verify` reports that every pool runs the embedded code):

| Pool     | Address                                            |
| -------- | -------------------------------------------------- |
| 1 TON    | `kQCUgC-USYNgOZ_FDvkU4V-r0gbqNvh81kSr_4Hma50fCEY2` |
| 10 TON   | `kQDS2hP3R4PynESJ1-jmaiMiiRDrWaJMFusemyem3tmFUTPo` |
| 50 TON   | `kQB0zBCODoIizerr2RsgotbkUUnGkhJuAqJNUoz2FOzLzKqR` |
| 100 TON  | `kQBeNkiJiUNlSnz6-oKZHJw2fT4shgtLd9GX5kct8p9sHmUa` |
| 1000 TON | `kQCmieGZECpUA2dKtXDCrq9K7UzrH8cw5mzPTsSTNyAXbKr9` |

### 1c. Mainnet v1 (owner's decision, 2026-11-25)

**Decision.** The owner launches on mainnet now, accepting the risks: no audit, keys from the owner's solo setup (no MPC ceremony, question 68), legal questions unchecked. All five pools at once; no relayer and no indexer on mainnet at first (withdrawals from the user's own wallet, history from toncenter).

**Keys** `keys/mainnet-v1`, generated once like testnet v2 (`gen-keys --production-mainnet`, on the owner's machine at the owner's instruction):

| File               | SHA-256                                                            |
| ------------------ | ------------------------------------------------------------------ |
| `withdraw_pk.bin`  | `3ba6145169d1d1cea46eafad4cc22efa6e07859aee76f4b0a10ac162137c9bf3` |
| `withdraw_vk.json` | `7d5f5c6507222a78615dd62318cb9db4f2af7ba4f908c59c6a6c59a7f9a22257` |

**One contract, two pool codes.** The pool contract is network-independent (it reads the global id from config 19 for `extDataHash`). Each network's pool code embeds its own verifier: `keys/ACTIVE` names one set per network, `scripts/gen_withdraw.sh` builds `pool_code_mainnet.boc` and `pool_code_testnet.boc` (the Acton tests run on the testnet verifier, which stays in `contracts/`; the mainnet one is kept as `artifacts/withdraw_verifier_mainnet.tolk`). Different keys, so different code and addresses: a pool, a note or a proof of one network is never accepted on the other (the note carries its network; `LoadedKey` is pinned to its network and refuses a note of the other; tested).

**Clients.** The web client has a network switch in the Mode tab, mainnet by default; switching reloads the page so nothing carries over. Per network: toncenter, the proving key (only the selected one is fetched), the TON Connect chain, the explorer, address forms (a recipient in the other network's form is refused), the note file name. The CSP allows both toncenters. The CLI, the relayer, the indexer and the mass test stay testnet-only for now.

**Deployment** `scripts/deploy_mainnet_v1.sh --net mainnet --tonconnect`: same checks as testnet (keys → verifier → pool code → clients → clean tree), with the mainnet verifier put into `contracts/` only while it runs; each deploy is approved in the owner's wallet through TON Connect, so no wallet key is on the machine. Then `deployments/mainnet.json` and `tonpool-deployment mainnet verify`.

| Pool     | Mainnet address                                    |
| -------- | -------------------------------------------------- |
| 1 TON    | `EQD-Ayhzq99f-hdGWeydWU0FHBzgnyge2fuW0uJhWZRrdYpr` |
| 10 TON   | `EQBMrTW5uDe1EP5zJuNv2ExDpv8q6o4HNC56Y4WY4WF6LSXd` |
| 50 TON   | `EQBhcdRwxK0mbQAXwRUaDadUNYAtOsd8wwcTL0I55V8JeZGR` |
| 100 TON  | `EQCoCRr7DuU410_7GTTz5QD5HuwFhudly9OtPlINvZLrWJn-` |
| 1000 TON | `EQASWmh965jtej6sKPhQVyeOVX9ig3J4jtjN6cUYwQCuWsog` |

Pool code hash `ab773ab6760aab04978ec8b99c2545727dff54e2035216bb3af874411f60050e`. **Deployed 2026-11-29** from `EQCvPYWIUjIIa5aZgAu6qJo-bxsXm7Uz_03zWQzygPInOhUa` through TON Connect; `deployments/mainnet.json`, and `tonpool-deployment mainnet verify` reports that every pool runs the embedded code.

**Stray contracts on mainnet (2026-11-29).** An earlier run of the same script deployed five pools with the **testnet-v2** pool code (`fc54bf5a…`, byte-identical to `pool_code_testnet.boc`, checked on chain) to mainnet, at the testnet-v2 addresses of §1b (`EQCUgC-U…`, `EQDS2hP3…`, `EQB0zBCO…`, `EQBeNkiJ…`, `EQCmieGZ…`). Cause: commands run in the same working tree during the deploy replaced `contracts/withdraw_verifier.tolk` while the script held the mainnet verifier there. They hold 0.2 TON each, no deposits, and no client knows them; they accept only proofs made with the testnet-v2 proving key. Do not use them. Since then `deploy_pool_mainnet.tolk` and `deploy_pool.tolk` check the code hash of the StateInit right before sending (`requirePoolCode`), and the shell script puts the testnet verifier back also when interrupted.

## 7. Withdraw circuit and proof binding (step 3, Approved 2026-11-23)

**Public inputs**, in verification-key order: `[root, nullifierHash, extDataHash]`. No refund (native TON only; the relayer is paid from `fee`).

**Statement.** The prover knows `nullifier`, `secret` and a path (`depth` siblings, `depth` boolean index bits) such that `H_1(nullifier, secret)` hashes up to `root`, and `H_2(nullifier, 0) = nullifierHash`. Tree depth is a circuit parameter until #6 is decided.

**`extDataHash`** binds network, pool, recipient, relayer and fee (invariants 4 and 9) in one public input:

```text
encoding = "uwd1" | global_id (int32) | pool | recipient | relayer | fee (uint128)
           each address = workchain (int8) + account id (32 bytes); all big-endian; 123 bytes
extDataHash = SHA-256(encoding) >> 8      (top 248 bits, always < r)
```

The contract recomputes it from the message fields with `slice.bitsHash()` (`SHA256U`) and never takes it from the message. The Rust reference and TVM agree on all vectors (`tests/common_vectors.test.tolk`).

**Trade-off accepted.** The 248-bit truncated hash is not injective in the strict sense of invariant 10; binding relies on SHA-256 second-preimage resistance (about 2^248 work to move a proof to other values, about 2^124 for an attacker who picks both sets of values). In exchange the verifier has 3 public inputs instead of about 11. The encoding before hashing is fixed-length and injective.

**`extDataHash` in the circuit.** It takes part in no computation. A dummy square constraint references it, as in Tornado. arkworks' QAP reduction binds every public input on its own: a mutation test without the square still rejected forged proofs. The square makes the binding visible at the constraint level.

**Size and speed** (`cargo run --release -p withdraw --bin withdraw-stats`, Apple M1 Pro, single thread, INSECURE setup):

| depth | constraints | prove  | verify (native) |
| ----- | ----------- | ------ | --------------- |
| 4     | 1 448       | 54 ms  | 3 ms            |
| 10    | 2 900       | 83 ms  | 3 ms            |
| 16    | 4 352       | 129 ms | 3 ms            |
| 20    | 5 320       | 137 ms | 3 ms            |
| 24    | 6 288       | 177 ms | 3 ms            |

Constraints = `480 + 242 · depth` (tested). Browser (WASM) proving time is not measured yet.

## 8. On-chain Merkle tree: measurements for decision #2 (step "tree in Tolk", 2026-11-23)

`contracts/merkle_tree.tolk` (insertion and roots history only, no funds) and `contracts/poseidon.tolk` match the Rust reference bit for bit: every Poseidon vector, all 16 insertions at depth 4 (history 5), and the first 8 insertions at depth 20 (history 30). Constants and `zeros` are generated into code (`contracts/poseidon_constants.tolk`), never taken from storage or messages.

**Gas** (Acton 1.2.1 emulator, basechain config of the emulator):

| item                                                              | gas    | fee (emulator prices) |
| ----------------------------------------------------------------- | ------ | --------------------- |
| one Poseidon hash (after loop restructuring; first version 130 k) | 94 k   | —                     |
| insert, depth 4 (max of 16)                                       | 405 k  | 0.027 TON             |
| insert, depth 20 (module run in the test VM)                      | 1.85 M | over the 1 M limit    |

Insertion costs about `37 k + 92 k · depth`. The basechain transaction limit is 1 M gas, so a single transaction fits depth ≤ 10 (about 0.96 M, too tight to be safe). Depth 20 is not possible in one transaction with this implementation; a test pins that.

Profile of one hash: the modular multiplications themselves are 828 × 26 gas ≈ 21.5 k; the rest is stack shuffling, loop control and constant loading. A hand-written TVM assembly permutation could plausibly reach 40–50 k per hash (estimate, not measured), which still gives about 1 M gas at depth 20.

**Storage** (code + data, emulator storage prices, per year): depth 4 / history 5: 113 cells, 73 190 bits, 0.0073 TON; depth 20 / history 30: 126 cells, 83 686 bits, 0.0082 TON. Code (Poseidon constants and logic) is about 108 cells and 70 k bits of that; the tree data at depth 20 / history 30 is about 18 cells and 13 k bits.

**Consequence for #2.** With the approved Poseidon tree, on-chain insertion at a useful depth (≥ 16) does not fit one transaction. Options, still to be decided:

1. Smaller tree per pool (depth ≤ 8–10) plus an optimized Poseidon; a full pool means deploying a new one (smaller anonymity set per pool).
2. Insertion split over several transactions (the pool sends itself continuation messages); deposits wait in a queue. Adds async ordering and bounce cases.
3. Off-chain insertion with a ZK proof of the update (batched), verified on chain; deposits are pending until a batch is proven.

## 2. Where the Merkle tree is updated — on chain, over several transactions (Approved 2026-11-23)

**Choice.** The pool computes the Poseidon tree itself (no off-chain insertion proof), split over several transactions because one insertion at a useful depth exceeds the 1 M gas transaction limit (§8). Chosen by the project owner over (1) a small tree per pool and (3) an off-chain insertion proof. Option 3 was rejected because it adds a second circuit and a second trusted setup whose failure lets an attacker insert leaves without a deposit.

**Design.**

- **One insertion at a time.** While an insertion is pending, a new deposit is rejected (and refunded by the pool). No queue, so no ordering problems.
- **Progress lives in storage**: the pending leaf's index, the level reached and the running hash. `filledSubtrees` are updated level by level; the roots history is touched only when the last level is done.
- **Each step processes at most `levelsPerStep` levels** (a constant of the pool), chosen so that a step stays well under the gas limit (target ≤ 50 % of 1 M, enforced by a test).
- **Continuation.** After a step, if levels remain, the contract sends itself a `ContinueInsert` message carrying the remaining value. `ContinueInsert` carries no data and is also accepted from anyone who pays the gas: it only runs the next deterministic step. So a step that failed (e.g. ran out of gas) can always be resumed, and nobody can change the result.
- **Roots.** Only completed insertions produce roots. Withdrawals during a pending insertion use the existing roots and are unaffected.
- **Gas** is paid by the depositor (attached value covers all steps); a resume is paid by whoever sends it.

**Measured** (`tests/merkle_multistep.test.tolk`, depth 20, history 30, emulator prices): with `levelsPerStep = 4` an insertion takes 5 transactions; the most expensive step uses 446 k gas (< 50 % of the limit; 5 levels per step would be 542 k, over budget). A whole insertion uses about 2.13 M gas, about 0.142 TON in gas fees plus forward fees for 4 self-messages. All 8 vector insertions match the Rust roots bit for bit.

**Risks accepted.** A pending insertion blocks new deposits until it is finished; liveness then relies on the self-continuation or on anyone sending `ContinueInsert`. Deposit cost is the full insertion gas (about 1.85 M gas at depth 20 today; less after the Poseidon optimisation).

## 9. Pool skeleton: storage, deploy and dispatch (step 6.1, 2026-11-23)

**Status:** implemented as a skeleton. The parameter values below were working assumptions; #3–#6 are now approved (§14, §29).

**Storage** (`contracts/pool.tolk`, `PoolStorage`), written only in the StateInit; no admin, setter or upgrade path:

| field           | type          | rule (checked by `Init`)                                |
| --------------- | ------------- | ------------------------------------------------------- |
| `denomination`  | `coins`       | `> 0`; `denomination + depositFee ≤ 2^120 − 1`          |
| `depositFee`    | `coins`       | not checked yet (meaning and bounds belong to #5)       |
| `depth`         | `uint8`       | `1 ..= 32`                                              |
| `historySize`   | `uint8`       | `1 ..= 255`                                             |
| `levelsPerStep` | `uint8`       | `1 ..= depth`                                           |
| `tree`          | `MerkleTree?` | `null` in the canonical StateInit; built only by `Init` |

**Deploy.** The canonical StateInit carries the parameters and `tree = null`. The deploy message carries `Init` (opcode `0x55524f49`, no payload). `Init` checks the parameters, refuses if the tree already exists, and builds the empty tree from constants in code. The pool's address is therefore `hash(code, parameters, null)`; a StateInit with a planted tree gives a different address, and clients must reject any pool whose address does not match this computation (threat model P1). A contract cannot see the StateInit of the message that deployed it, so this check cannot live on chain.

**Failed deploy.** Observed in the Acton emulator: when the deploy transaction's compute phase fails, the StateInit is still applied and the account becomes active with `tree = null`; a bounceable message gets its value back. Such a pool answers every getter with `NotInitialized` (403) and can be finished by anyone with `Init` if its parameters are valid; with bad parameters it stays unusable forever (open question 29).

**Dispatch.** The whole body is parsed strictly. Empty body (plain transfer) → 401; text comment, unknown opcode or short body → 63; `Init` with trailing data fails; second `Init` → 402. Nothing changes state before all checks pass. No `onBouncedMessage` yet: the skeleton sends no messages.

**Deposit body** (step 6.2): `op 0x55524f44 (32 bits) | commitment (uint256)`, exactly 288 bits and no refs; `commitment < r`, otherwise `CommitmentNotCanonical` (405). Fixed shape, so all deposit messages look alike (no comments, no free-form fields). Parsed by `parseDeposit`; the dispatcher applies the same rules.

**Deposit value** (step 6.3): exactly `denomination + depositFee` nanoton, no extra currencies; otherwise `WrongDepositValue` (406) or `ExtraCurrenciesNotAccepted` (407) and the message bounces. No partial refund: a refund message would carry a per-user amount. `Init` additionally requires `denomination + depositFee ≤ 2^120 − 1` (largest `coins` value). The checked value is `in.valueCoins`, the amount attached to the message; the sender's forward fee is not part of it. Whether `depositFee` covers the whole insertion gas and the storage reserve is still decision #5.

**Deposit handler** (step 6.4). Order: initialised, commitment `< r`, exact value, then `startInsert` (throws `InsertPending` 304 or `TreeFull` 301), then the first step. Nothing is written before all checks pass.

- Each step hashes `levelsPerStep` levels. If levels remain, the pool sends itself a non-bounceable `ContinueInsert` (opcode `0x55524f43`, no payload) with `SEND_MODE_CARRY_ALL_BALANCE`. `ContinueInsert` is also accepted from anyone (spec #2).
- **Gas is paid by the message, never by the pool.** Every step reserves the balance before the message (+ `denomination` for the deposit step) with `RESERVE_MODE_BOUNCE_ON_ACTION_FAIL`. If the incoming value does not cover the step, the reserve fails, the transaction is reverted and a bounceable message gets its value back. The continuation carries only what is above the reserve, so later steps run on the depositor's fee, not on pooled funds.
- After the last step the leftover of the fee stays in the pool (storage reserve; #5).
- Measured (emulator): depth 4 in one step: up to 409 717 gas per deposit; depth 20 with 4 levels per step: 5 transactions, up to 449 414 gas per step (29.8 M nanoton). A failed underfunded deposit changes the pool balance by 0.

**Deposit log** (step 6.6). Every accepted deposit emits one external out message in its `Deposit` transaction: destination `ExtOutLogBucket { topic: 0x55524f44 }` (`addr_extern`, 256 bits: `0x00` + 248-bit topic), body `commitment:uint256 | leafIndex:uint64`, exactly 320 bits, no refs, no opcode. Nothing else: no sender, amount, time or query id. A rejected or reverted deposit emits no log. Indexers rebuild the tree from these logs in `leafIndex` order.

**Full tree** (step 6.5). Tested with the production code at `depth = 3`: 8 deposits pass, the 9th throws `TreeFull` (301) and bounces; the depositor loses only the failed transaction's gas and forward fees (322 536 nanoton in the emulator), never the denomination. A full pool stays usable for withdrawals; new deposits need a new pool.

**Getters:** `getDenomination`, `getDepositFee`, `getRoot`, `getNextIndex`, `isKnownRoot(root)` (0 is never a known root).

**Gas:** `Init` at depth 20 / history 30 uses 44 808 gas (emulator).

## 10. Deposit cost, `depositFee` and storage reserve (step 6.7, 2026-11-23)

**Status:** `depositFee` fixed for the working parameters depth 20 / history 30 / 4 levels per step. It must be re-measured if #6 changes these, and re-checked against testnet prices (open question 26). Other parts of #5 stay open.

**Measured** (`tests/pool_gas.test.tolk`, Acton emulator, its bundled basechain prices: about 66.7 nanoton per gas unit). To reach any leaf without a million deposits, measurement pools are deployed with a planted `nextIndex`; Poseidon's cost does not depend on the values hashed.

| leaf index            | max step gas | total gas | total cost (gas + forward fees) |
| --------------------- | ------------ | --------- | ------------------------------- |
| 0 (all left children) | 449 414      | 2 141 972 | **0.1431 TON** (worst)          |
| 1                     | 449 414      | 2 134 151 | 0.1426 TON                      |
| 2^19                  | 439 518      | 2 134 151 | 0.1426 TON                      |
| 0x55555 / 0xAAAAA     | 431 322      | 2 061 887 | 0.1378 TON                      |
| 2^20 − 2              | 414 480      | 1 986 323 | 0.1328 TON                      |
| 2^20 − 1 (last leaf)  | 414 480      | 1 977 677 | 0.1322 TON                      |

The worst case is the **first** leaf, not the last: a left child also writes its `filledSubtrees` entry. Every deposit takes 5 transactions; the costliest step uses 449 414 gas (< 50 % of the limit).

**Storage.** The pool's state has a fixed size (139 cells, 91 791 bits at depth 20 / history 30; it does not grow with deposits) and costs about **0.009 TON per year**.

**Choice: `depositFee = 0.3 TON`** at depth 20, about 2.1 × the measured worst case. The margin covers a gas price increase of about 2× (the fee is immutable per pool, gas prices are set by the network config). What is not spent on gas and forward fees stays in the pool as its storage reserve: at least `0.3 − 0.1431 ≈ 0.157 TON` per deposit, about 17 years of storage.

**Reserve invariant (tested).** After `K` deposits the pool balance is at least `K × denomination + initial balance + K × (depositFee − 0.15 TON) − storage paid`. With 10 deposits one month apart and 1 TON initial balance: balance 102.566 TON, reserve 2.566 TON (bound 2.490 TON).

**Consequences.**

- The reserve has no owner and no withdrawal path (invariant 6). _Superseded by §26: the surplus above `DEPOSIT_STORAGE_SHARE` now goes back to the depositor; the pool keeps 0.01 TON per deposit._
- If gas prices rise above about 2× the emulator's, a deposit's continuation stops; the next depositor is blocked until anyone pays a `ContinueInsert` (S7). The deposit itself is never lost.
- The initial balance sent with `Init` pays storage until the first deposits; 1 TON covers about 100 years at current prices.

## 11. Duplicate commitments are not checked on chain (step 6.8, 2026-11-23)

**Decision** (project owner's recommendation): the pool does not check commitments for uniqueness. A second deposit with an already used commitment is accepted as a new leaf. The client guarantees uniqueness.

**Why.**

- A uniqueness check needs a set of all commitments: either storage that grows with every deposit (breaks the fixed-size state and the gas bound, invariant 14) or a separate contract per commitment with its own async messages and bounce paths. Both add attack surface for no gain to honest users.
- An honest client draws `nullifier` and `secret` (31 bytes each) from a CSPRNG and rejects all-zero values (spec 1a). Two independent notes collide with probability about 2^-248 per pair (commitment space), which is negligible.
- A duplicate harms only whoever pays for it. Both leaves share one note, hence one `nullifierHash`: the note can be withdrawn **once**; the second denomination stays locked in the pool forever. Conservation (invariant 1) still holds: the pool pays out at most one denomination per accepted deposit.

**Front-running a deposit** (an attacker copies a pending commitment and deposits it first or after): the attacker pays a full denomination for a leaf they cannot spend; the victim's deposit is still accepted and withdrawable. No gain, no loss for the victim.

**Client rules** (for the prover/client crate):

- Never reuse a note; generate a fresh one per deposit from the OS CSPRNG.
- Before depositing, the client may check its own downloaded deposit list for the commitment (it already downloads the full list for anonymity reasons; no query reveals the commitment).

**Tested now:** the second deposit is accepted, gets the next index and its own log, and the root equals the tree with the commitment at both leaves (`tests/pool_duplicate.test.tolk`). **To test in step 7:** the note withdraws once; the second withdrawal fails on the spent nullifier, whichever leaf the proof uses.

## 12. Nullifier contract (step 7.1, 2026-11-23)

**Status:** contract implemented as specified by the project owner in step 7.1. The pool side (when `MarkSpent` is sent, what the pool does with each reply, payout and bounce handling) is a later step; decision #4 is complete only then.

**Address.** One contract per nullifier hash, at `hash(code, { pool, nullifierHash, spent: false })`. The pool computes it and sends `MarkSpent` with this StateInit (deploy-or-call). A StateInit with `spent = true` or another pool lives at a different address.

**Messages** (all fixed-shape, strict parse):

| message        | opcode       | body                                         | direction        |
| -------------- | ------------ | -------------------------------------------- | ---------------- |
| `MarkSpent`    | `0x55524f4d` | `nullifierHash:uint256`, ref `payout` (§15)  | pool → nullifier |
| `SpentOk`      | `0x55524f53` | `nullifierHash:uint256`, ref `payout` echoed | nullifier → pool |
| `AlreadySpent` | `0x55524f41` | `nullifierHash:uint256`, ref `payout` echoed | nullifier → pool |

- `MarkSpent` is accepted only from `pool` (501 otherwise). Unspent → `spent = true`, reply `SpentOk`. Spent → reply `AlreadySpent`, no change.
- Replies are non-bounceable and carry the rest of the pool's value back. The pool must accept a reply only from the address computed for the `nullifierHash` in it (AGENTS.md, sender checks).
- Empty body (502), unknown opcode, trailing bits or refs: rejected before any state change.

**Storage and deletion (the TON-specific double-spend risk).** Per docs.ton.org ("Account status"): an active account whose state has changed is frozen when its storage debt exceeds 0.1 TON; a frozen account is deleted when the debt exceeds 1 TON and its balance is zero; a deleted address can be deployed again. If a spent nullifier were deleted, the canonical StateInit (`spent = false`) could be deployed again at the same address: **a double spend**. A frozen nullifier is safe: it unfreezes only with a StateInit matching its last state (`spent = true`), so the pool's canonical StateInit bounces.

- The contract keeps `NULLIFIER_RESERVE = 0.01 TON` (or its previous balance, if larger) on every `MarkSpent`; the reply carries only the rest. If the pool's value cannot fund it, the transaction fails and nothing is marked.
- Measured: 10 cells, 2 029 bits (mostly code), 0.00065 TON per year. The reserve lasts about 15 years; deletion becomes possible after about `(0.01 + 1) / 0.00065 ≈ 1 550` years at today's prices. The horizon is dominated by the 1 TON deletion threshold, not by the reserve: a 0.1 TON reserve would give only about 1 690 years.
- **Accepted risk:** a storage price rise shortens the horizon proportionally (10× → about 155 years). Shrinking the code (e.g. a library cell) would lengthen it; not done (open question 38).

**Gas:** `MarkSpent` with deploy uses a few thousand gas (printed by the test); negligible next to the Groth16 verifier.

## 13. Nullifier address in the pool and in the client (step 7.2, 2026-11-23)

**Function.** `nullifierAddressFor(pool, nullifierHash)` in `contracts/pool.tolk`: workchain of the pool, hash of the StateInit `{ code: Nullifier, data: pool | nullifierHash:uint256 | spent:0 }` (no split depth, no special flags, no libraries; StateInit bits `00110`, refs `[code, data]`). The pool embeds the nullifier code through Acton `depends` (`gen/Nullifier.code.tolk`, generated at build time). `nullifierAddress(nullifierHash)` applies it to the pool's own address.

**Client.** `crates/common/src/ton_cell.rs` computes the same address in Rust without new dependencies: representation hashes of ordinary cells, a fail-closed BOC parser and `state_init_address`. The nullifier code comes from the committed `crates/common/vectors/nullifier_code.boc` (`npm run gen:nullifier-code` rebuilds it and the vectors).

**Agreement (tested).** Rust's hash of the committed code equals Acton's `build("Nullifier")` and the code embedded in the pool (`0x5d4abe81…`). On 16 vectors (4 pools in both workchains × 4 nullifier hashes incl. `0`, `1`, `r − 1`) the Tolk function, Acton's wrapper address and the Rust client agree; a nullifier deployed with the canonical StateInit lands at the computed address. A change to the nullifier contract fails the code-hash test until the client's copy is regenerated.

**Anonymity rule: no get-method, no remote "is it spent?" query before withdrawing.** Asking a node for the account state at a specific nullifier address before withdrawing links the asker (IP, timing) to the nullifier hash, which becomes public at withdrawal. The client therefore:

- computes nullifier addresses locally (never asks a node for them; the pool has no get-method for it);
- learns whether a note is spent only from the full list of spent nullifiers (downloaded whole, like the deposit list), or after its own withdrawal, when the hash is public anyway.

## 14. Withdraw message and checks (step 7.3, 2026-11-23)

**Decisions (project owner, 2026-11-23).**

- **#3 approved: the verifier lives inside the pool.** The pool imports the generated `contracts/withdraw_verifier.tolk` (unchanged `export-ton-verifier` output, invariant 7) and calls `loadCheckedProof` + `groth16VerifyArray` synchronously, before any state change. No async verifier, so no double-spend window between pool and verifier. The generated file's own `onInternalMessage` and `get fun verify` are not active in the pool (tested: its `Verify` opcode is rejected with 63; get-method `verify` does not exist, exit 11). As a separate contract the generated verifier would not work for us anyway: it sends no reply on success.
- **Leftover gas goes to the sender** of the withdraw message (`in.senderAddress`); the body carries no `origin` field, so it has no free-form address a client could fill differently.
- **Network id from config param 19**, read at withdraw time; a pool can only accept proofs for the network it runs on.

**Body** (`Withdraw`, opcode `0x55524f57`): `proof` (ref: cell with exactly three refs `piA` 48 B, `piB` 96 B, `piC` 48 B, compressed), `root:uint256`, `nullifierHash:uint256`, `ext` (ref: `recipient | relayer | fee:uint128`). The ext fields are in a ref because the whole body does not fit one cell (1 174 bits). Both refs are parsed strictly.

**Public inputs** `[root, nullifierHash, extDataHash]`; `extDataHash` is computed by the pool from `global_id` (config 19), its own address, `recipient`, `relayer`, `fee` (encoding of §7). It is never sent.

**Order of checks** (each one throws before anything is written):

| #   | check                                                                                                                    | error                                                           |
| --- | ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- |
| 1   | opcode and strict parse                                                                                                  | 63 / parse errors                                               |
| 2   | `value ≥ withdrawMinValue(historySize)` (gas budget of the whole chain at current prices, §18)                           | 408                                                             |
| 3   | `root < r`, `nullifierHash < r`                                                                                          | 409                                                             |
| 4   | domain: pool initialised; recipient and relayer in workchain 0 or −1; `extDataHash` from this pool's address and network | 403 / 410 (a foreign pool or network shows up as 413 in step 7) |
| 5   | `fee ≤ denomination`                                                                                                     | 411                                                             |
| 6   | `isKnownRoot(root)`                                                                                                      | 412                                                             |
| 7   | Groth16 verify (the verifier also checks point encodings, subgroups and inputs `< r`)                                    | 413 / 258                                                       |

There is no explicit "domain field" to compare: the domain is bound by computing `extDataHash` from the pool's own address and the network id, so a proof for another pool or network fails the verification (tested with real proofs for both).

**Until step 7.4** a withdraw that passes every check throws `WithdrawNotImplemented` (499): nothing changes, the value bounces.

**Measured** (emulator): all checks including verification ≈ 129 000 gas; a rejection at the root check ≈ 23 700 gas; a rejection at the value check < 20 000 gas. The pool code grew to about 11.4 kB (BOC) with the verifier: storage 159 cells, 0.0103 TON per year (was 0.009). Deposit cost unchanged (0.1432 TON worst case).

**Test artifacts** (`npm run gen:withdraw`, INSECURE fixed-seed setup, FAKE notes): `circuits/withdraw/artifacts/{vk.json, pool_code.boc, withdraw_proofs.json, withdraw_proofs.bin}`. Proofs are bound to the canonical test pool's address, which depends on the pool code; a test fails until the artifacts are regenerated after any pool code change.

## 15. MarkSpent from the pool (step 7.4, 2026-11-23)

**Status:** implemented. Payout on `SpentOk`: §16. Refund on `AlreadySpent` and on a bounced `MarkSpent`: §17.

**Flow.** After every check of §14 passes, the pool writes nothing and sends exactly one message:

- to `nullifierAddressFor(pool, nullifierHash)`, with the canonical StateInit (deploy-or-call); address and StateInit come from one function, so they cannot differ;
- body `MarkSpent { nullifierHash:uint256, payout: ref }`, `payout = recipient | relayer | fee:uint128 | origin` with `origin = sender of the withdraw message` (§14). The payout is in a ref: the body would be 1 217 bits;
- bounce mode `RichBounce` (the bounced body carries the whole original body, so the pool can refund `origin` in the bounce step);
- value: everything left of the withdraw value after the pool's own fees (`CARRY_ALL_BALANCE` above a reserve of the pool's previous balance, bounce on action failure). Pooled funds never leave in this step.

**Nullifier changes.** `MarkSpent` now carries `nullifierHash` and `payout`. The nullifier rejects a hash other than its own (503) and echoes `payout` unchanged in `SpentOk` / `AlreadySpent`. The nullifier code changed, hence all nullifier addresses: `nullifier_code.boc` and the address vectors were regenerated (Rust and Acton agree again).

**Why the pool keeps no spent set.** Uniqueness comes only from the nullifier contract (inv. 2); Groth16 proofs are re-randomisable, so the pool never keys anything on proof bytes. A second withdraw of the same note sends `MarkSpent` again and receives `AlreadySpent` (tested).

**Measured:** withdraw transaction incl. verification and `MarkSpent` ≈ 132 900 gas.

## 16. Payout on SpentOk (step 7.5, 2026-11-23)

**Rule.** Once the nullifier replies `SpentOk`, the note is spent and the reply is non-bounceable: if the handler failed, the note would be burnt without a payout. So the handler has exactly one check, which only a forgery fails, and nothing after it can throw.

1. **Sender check:** `in.senderAddress == nullifierAddressFor(pool, nullifierHash from the body)`, otherwise `NotNullifier` (415) and nothing is paid. Only this pool's nullifier for that hash can send it, and only in reply to the pool's own `MarkSpent`, so the payout cell is the one the pool built from the proven fields.
2. **Reserve** `balance before the reply − denomination`: exactly one denomination leaves the pooled funds; every forward fee is paid from the reply's value (the rest of the withdraw value).
3. **Payouts, non-bounceable, empty body, fees paid separately:** `denomination − fee` to `recipient` (skipped if 0), `fee` to `relayer` (skipped if 0). Recipients need not exist: a non-bounceable message to an unused address creates it uninitialised with the value.
4. **Leftover** of the reply's value to `origin` (`CARRY_ALL_BALANCE | IGNORE_ERRORS`): if nothing is left, the payouts still go through.

`fee ≤ denomination` was checked at withdraw time, so `denomination − fee ≥ 0`. The minimum withdraw value budgets the payouts as two masterchain messages, the most expensive destination (§18).

**Measured:** withdraw 133 200 gas, nullifier 3 740, `SpentOk` handler 9 276; a full withdrawal is 6 transactions (withdraw, MarkSpent, SpentOk, recipient, relayer, origin). The pool balance drops by exactly one denomination per spent note.

## 17. AlreadySpent and bounced MarkSpent (step 7.6, 2026-11-23)

Both paths pay nothing and send the rest of the incoming value to `origin`, keeping exactly the pool's previous balance (reserve, then `CARRY_ALL_BALANCE | IGNORE_ERRORS`).

- **`AlreadySpent`** is accepted only from `nullifierAddressFor(pool, hash in the body)` (otherwise 415). Repeated withdrawals of a spent note never cost the pool.
- **Bounced `MarkSpent`** (`onBouncedMessage`, `RichBounce`): the original body is parsed from `RichBounceBody.originalBody`; the sender is checked against the nullifier address for its hash; `origin` gets the bounced value. Nothing was marked, so the note can be withdrawn again. Any other bounced message throws and stays in the pool (the pool sends no other bounceable message).

**TON behaviour found in testing (emulator).**

- **Real out-of-gas in the nullifier burns the whole value:** gas consumes everything up to the message value, so no bounce can be paid and nothing reaches `origin`. Nothing is marked and nothing paid; the note stays withdrawable. With `WITHDRAW_MIN_VALUE` this cannot happen at current prices (the nullifier needs 3 740 gas, about 0.00025 TON, and receives about 0.19 TON); it needs a gas price rise of roughly 750×. (Since step 7.7 the minimum is computed at current prices, §18: only a price change between the pool's and the nullifier's transactions could cause it.)
- **A bounce with value happens when the nullifier's computation succeeds but its action phase fails** (e.g. it cannot fund its 0.01 TON reserve). Then the pool refunds `origin` with what is left.

Both are tested for real by running the trace step by step and scaling the basechain gas price only for the nullifier's transaction (×1000 for out-of-gas; ×745 so that 0.005 TON remains, below the reserve).

**Emulator config:** `freeze_due_limit = 0.1 TON`, `delete_due_limit = 1 TON` (matches the docs, §12).

## 18. Gas budget of the withdraw chain (step 7.7, 2026-11-23)

**Rule.** The first check of a withdraw (after the strict parse) is `value ≥ withdrawMinValue(historySize)`. The minimum covers the most expensive branch of the whole chain (withdraw → `MarkSpent` → `SpentOk` → payouts), so a withdraw that passes it never fails later for lack of value. Below the minimum the pool rejects with 408 before the proof is verified (< 20 k gas), sends nothing to the nullifier, and the value bounces.

**Formula** (pool workchain `wc`, prices read from the config by `GETGASFEE` / `GETFORWARDFEE` at execution time; getter `getWithdrawMinValue()`):

```
gasFee(wc, WITHDRAW_GAS_BASE + WITHDRAW_GAS_PER_ROOT × historySize)    withdraw tx
+ fwdFee(wc, MARK_SPENT_FWD_BITS, MARK_SPENT_FWD_CELLS)                MarkSpent (StateInit + body)
+ gasFee(wc, NULLIFIER_GAS) + NULLIFIER_RESERVE                         nullifier tx
+ fwdFee(wc, REPLY_FWD_BITS, REPLY_FWD_CELLS)                          SpentOk / AlreadySpent
+ gasFee(wc, SPENT_OK_GAS)                                              SpentOk handler
+ 2 × fwdFee(masterchain, 0, 0)                                         two payouts, empty body
```

The leftover to `origin` is not budgeted: it is sent with `IGNORE_ERRORS` only if something is left. `AlreadySpent` and a bounced `MarkSpent` cost less than this branch in every transaction (tested).

**Bounds and measurements** (emulator, after this step):

| bound                       | value      | measured                                           |
| --------------------------- | ---------- | -------------------------------------------------- |
| `WITHDRAW_GAS_BASE`         | 150 000    | valid withdraw minus its roots scan                |
| `WITHDRAW_GAS_PER_ROOT`     | 700        | scan grows ≈ 550–760 gas per slot                  |
| withdraw tx, history 30     | 171 000    | 133 096 – 134 224                                  |
| withdraw tx, history 255    | 328 500    | ≤ 307 474 (bound, see below)                       |
| `NULLIFIER_GAS`             | 6 000      | 3 740 (deploy + `SpentOk`); 3 153 (`AlreadySpent`) |
| `SPENT_OK_GAS`              | 12 000     | 9 631 (two payouts); `AlreadySpent` handler 6 660  |
| `MARK_SPENT_FWD_BITS/CELLS` | 3 500 / 14 | 2 947 / 11 (without the root cell)                 |
| `REPLY_FWD_BITS/CELLS`      | 1 100 / 2  | 929 / 1                                            |

The withdraw gas depends on `historySize` (all roots are unpacked and scanned) and not on the tree depth (tested for depth 1 and 32). For each `h` in 1..=255 the test bounds a valid withdraw by `reject(h) + valid(30) − reject(30) + 30 × WITHDRAW_GAS_PER_ROOT`, where `reject(h)` is a rejection at the root check on a pool with history `h` (a full scan); the smallest margin to the budget is 11 293 gas.

**Result:** the minimum for the test pool (history 30) is **0.0431 TON** at emulator prices (it was a fixed 0.2 TON). At 3× gas prices it is 0.0683 TON. A withdraw with exactly the minimum pays out every valid case, including both payouts to the masterchain; one nanoton less is rejected first and the nullifier account is never created.

**Fixed shape.** The minimum depends only on the pool's parameters and the network config, so it is the same for every user at a given time. Clients and relayers should attach a value derived from it the same way (question 45).

## 19. Races and double spends (step 7.8, 2026-11-23)

**Why a race cannot pay twice.** The pool keeps no spent set and runs every check of §14 for each withdraw independently, so two withdrawals of one note both pass and both send `MarkSpent`. Both go to the same nullifier address (it depends only on the pool and `nullifierHash`). TON processes one account's messages one at a time, so one `MarkSpent` reaches the nullifier first: it deploys the contract (or finds it unspent) and sets `spent = true`. The other one finds `spent = true`; its StateInit is ignored on an active account. It gets `AlreadySpent` and its sender is refunded (§17). Nothing depends on the order of the pool's transactions or of the replies.

**Tested** (Acton trace cursors, two chains run step by step):

- both pool transactions before either nullifier transaction (one block on the pool's shard): the first to the nullifier is paid, the second gets the rest of its value back, the pool loses exactly one denomination;
- all 20 interleavings of the two 3-step chains (pool, nullifier, reply), for two different proofs of one note (different recipient, relayer, fee and proof bytes) and for one identical message relayed by two senders: paid exactly once in each order, each side wins in 10;
- a third attempt after the race is refused.

**Duplicate commitment (§11).** Equal commitments at two leaves open with two different Merkle paths but one note, hence one `nullifierHash` (`H(nullifier, 0)`, independent of the leaf). Withdrawing through either leaf works once; the other is refused with `AlreadySpent`, in either order and in every interleaving. The duplicate's denomination stays locked in the pool forever (as §11 says).

New proof cases: `SameNote` (note 0 with other bound fields) and two `DuplicateLeaf` cases (note 0 through leaves 0 and 2 of the tree `fake_note(0), fake_note(1), fake_note(0)`).

## 20. Balance invariant, property test (step 7.9, 2026-11-23)

`tests/pool_invariant.test.tolk` runs 12 random sequences of 50 operations (fixed seeds, reproducible) against the canonical test pool. Operations: deposit (FAKE notes first, then random commitments), deposit with a wrong value, withdraw (value = minimum, 0.2 TON or minimum − 1), repeat of a spent note, withdraw whose `MarkSpent` bounces (real action-phase failure), withdraw whose nullifier runs out of gas, two withdrawals interleaved in a random one of the 20 orders, forged `SpentOk` / `AlreadySpent` from a stranger.

A model predicts each operation's payouts (root known, value ≥ minimum, note not yet spent). Payouts are counted independently of the pool, from the balances of the payout addresses. After **every** operation:

1. `balance ≥ denomination × (deposits − withdrawals) + reserve`, with `reserve = balance after Init + deposits × (depositFee − 0.15 TON)` (§10; no storage time passes in the emulator);
2. payouts so far = nullifiers marked spent, slot by slot equal to the model: no nullifier is paid twice, and none is marked without a payout;
3. the operation paid exactly what the model predicts, and the balance dropped by at most one denomination per payout;
4. `nextIndex` = accepted deposits.

Last run: 600 operations (159 deposits, 46 rejected deposits, 143 withdrawals, 48 repeats, 57 bounces, 41 out-of-gas, 53 races, 53 forgeries). Each of these mutants breaks it: the nullifier never remembers, `AlreadySpent` pays out, a bounce pays out, a payout takes two denominations, the `SpentOk` sender check throws a different code.

**Limits.** Random sequences cover only the proofs that exist (5 withdrawable cases, 4 notes), one pool, no storage time and one gas price outside the bounce operations. It is a test, not a proof.

## 21. End-to-end test and CI (step 8, 2026-11-23)

**Rust utility** `e2e-export <out_dir> <pool_code.boc> <N> <k>` (crate `withdraw`): N FAKE deposits (`fake_note(100 + i)`), the depth-20 tree, the root, and Groth16 proofs for the note of deposit `k`, written to `circuits/withdraw/artifacts/e2e.{json,bin}`. `npm run gen:withdraw` runs it with N = 12, k = 7. Proof kinds: 0 valid for the canonical pool; 1 bound to the same pool code with denomination 20 TON; 2 with `fee = denomination + 1`; 3 bound to mainnet's global id.

**Acton test** `tests/e2e.test.tolk` makes the same N deposits, checks that the pool's root equals the Rust root, and withdraws with the Rust proofs:

| scenario                                            | result                                                                                                    |
| --------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| valid proof, value = `getWithdrawMinValue()`        | recipient (fresh address) gets `denomination − fee`, relayer `fee`; nullifier spent; pool −1 denomination |
| replay, same and other sender                       | `AlreadySpent`, refund only                                                                               |
| recipient / relayer / fee / nullifier hash replaced | 413, nothing sent to the nullifier                                                                        |
| another known root (after N − 1 deposits)           | 413                                                                                                       |
| root not in the history                             | 412                                                                                                       |
| N + 29 deposits after the root (history 30)         | still pays out                                                                                            |
| N + 30 deposits after the root                      | root overwritten in the ring: 412                                                                         |
| `fee = denomination + 1` (real proof)               | 411, before the proof                                                                                     |
| proof for the 20 TON pool                           | 413 here; pays out on the 20 TON pool after the same deposits                                             |
| proof for mainnet                                   | 413                                                                                                       |

**CI** (`.github/workflows/ci.yml`, GitHub Actions, `ubuntu-latest`): `cargo fmt --check`, `clippy -D warnings`, `cargo test`; Acton build, `fmt --check`, `check`, `test` (includes the e2e test); a job that reruns every generator (`gen:nullifier-code`, `gen:withdraw`, `gen:toy`) and fails on any diff, so the committed verifier equals the `export-ton-verifier` output for the committed key (invariant 7) and every vector is reproducible; Prettier. Actions are pinned by commit SHA: `actions/checkout` v6.0.2, `ton-blockchain/setup-acton` v1.2.0 (Acton version from `Acton.toml`), `actions/setup-node` v7.1.0. The workflow has only `contents: read`, no secrets and no deploys. A dry run of every step on a clean copy of the repository (no `.acton/`, `gen/`, `build/`, `target/`) passed locally on macOS; it has not run on GitHub yet (question 49).

## 22. Testnet pool (step 9.7, deployed 2026-11-23)

**INSECURE: the verifier uses the fixed-seed test setup; anyone can forge proofs. Testnet value only.**

**Superseded (2026-11-23):** this pool runs the code before the fee refund (§26), so it is no longer the canonical pool of the client and the indexer. It holds no unspent notes (2 deposits, 2 withdrawals). The pool with the current code is not deployed yet.

| field              | value                                                                                    |
| ------------------ | ---------------------------------------------------------------------------------------- |
| address            | `kQCYWc_g3znZ3xsbLtb-ZuLgHxeug0xlwwfYUVlCblNQoeOB`                                       |
| raw                | `0:9859cfe0df39d9df1b1b2ed6fe66e2e01f17ae834c65c307d85159426e5350a1`                     |
| code hash          | `0xfd9db0260fdf40084d6c684b1c3e0a01a15a2f91ec6f4b220f737b068b386cc7` (= `build("Pool")`) |
| parameters         | denomination 1 TON, depositFee 0.3 TON, depth 20, history 30, 4 levels per step          |
| initial balance    | 0.2 TON (Init gas 45 860; balance after Init 0.1969 TON)                                 |
| deploy transaction | lt `111571328000003`, hash `IKTi4PRAeSkt1/4gdmh3nOxQ/rYjs70cY5x9xMgFYc4=`                |

Deployed with `acton script scripts/deploy_pool.tolk --net testnet` (wallet `deployer-v5`, W5). The script refuses any network whose global id (config 19, fetched from the network) is not −3, and does nothing if the pool exists. Checked on chain with `acton rpc`: code hash, storage (empty tree), getters `getDenomination`, `getDepositFee`, `getNextIndex = 0`, `getWithdrawMinValue = 43 146 672` nanoton (the same as in the emulator: testnet prices equal the bundled config today).

**Found:** inside `acton script`, `blockchain.configParam(19)` returns the script VM's local config (−239) even with `--net testnet`; the network's config comes from `scripts.fetchConfig()`. Testnet's global id is −3 (question 42).

## 23. CLI `tonpool` (step 9, 2026-11-23)

**TESTNET ONLY, INSECURE setup.** Crate `crates/cli`, binary `tonpool`. The CLI uses blocking HTTP (`ureq`, rustls only) to toncenter v2 testnet. The key comes from `TONCENTER_TESTNET_API_KEY` in the environment, or from that one line in `./.env`. Arguments are parsed with std only.

| command                                     | what it does                                                                                                                                                                         |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `note new --pool <addr> --out <file>`       | Checks the pool is canonical, makes a note from `getrandom` and writes it to a new file (`O_EXCL`, mode 0600). Prints no secret                                                      |
| `deposit --note <file>`                     | Checks the pool and the denomination, syncs, refuses a commitment already in the pool (§11). Prints a `ton://transfer` link and the body with exactly `denomination + depositFee`    |
| `sync --pool <addr>`                        | Rebuilds the tree from every deposit log and checks it against `getRoot` / `isKnownRoot`                                                                                             |
| `status --note <file>`                      | Reports deposited, spent and the anonymity set, all from the full history                                                                                                            |
| `withdraw --note <file> --recipient <addr>` | Syncs, makes the proof locally and verifies it natively. Prints a `ton://transfer` link with `getWithdrawMinValue` and the body, with warnings. `--relayer` is refused until step 13 |

**Accepted pools.** The address must equal `pool_address(embedded pool code, {denomination, depositFee from the getters, 20, 30, 4})`. Anything else is refused (P1, CL4). The embedded code is `circuits/withdraw/artifacts/pool_code.boc`, so its verification key is the INSECURE one that `insecure_setup(20)` reproduces at run time.

**Sync.**

- **Deposit logs** are the pool's external-out messages; each body must parse exactly as `DepositLog`. Leaf indices must be exactly `0..n`.
- **Root check:**
    - `n == getNextIndex`: the root must equal `getRoot`;
    - `n == getNextIndex + 1`: the last insertion is still running, so the root of the first `n − 1` leaves must equal `getRoot`;
    - `getNextIndex > n`: newer deposits arrived after the fetch, so the rebuilt root must satisfy `isKnownRoot`;
    - anything else is an error.
- **Spent hashes** come from `SpentOk` in-messages whose sender equals the nullifier address computed locally for the hash. This answers "is this note spent" without asking about the note (§13).
- **Archival fallback.** If toncenter's archival mode is unavailable (code 542, frequent on testnet), regular nodes are used. If they lack old history, the leaf-order or root check fails.

**Network requests** are only `getTransactions(pool)` and the pool's getters. A test records every request of every command and checks that each one is about the pool (CL9).

**Self-withdrawal.** `relayer = recipient`, `fee = 0` (question 18, decided: clients only, not enforced on chain). Proof blinding comes from ChaCha (`StdRng`) seeded with 32 bytes of `getrandom`. Warnings:

- the sending wallet becomes public as the sender (origin);
- the recipient is the depositor (known from the deposit transaction);
- less than 24 hours since the deposit;
- an anonymity set under 20.

**Tests.** 18 in total:

- 4 unit tests and 14 integration tests against a fake chain;
- one regression test on the pool's real testnet history (`crates/cli/tests/fixtures`);
- 8 of 8 mutants killed: SpentOk sender check, canonical pool, duplicate deposit, root check, leaf order, file mode, overwrite, spent refusal.

**Full cycle on testnet (9.7, 2026-11-23).** The bodies were sent by `scripts/send_to_pool.tolk` from Acton wallet `deployer-v5`. The `ton://` links were not opened in a wallet app (question 50).

| step                | result                                                                                                                                                |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sync` (empty pool) | 0 deposits; root `0x20d2…ae74` = `getRoot`; three text-comment spam transfers in the history ignored                                                  |
| `note new`          | file mode 0600                                                                                                                                        |
| `deposit` + send    | 1.3 TON, 6 transactions (wallet, Deposit, 4 × ContinueInsert)                                                                                         |
| `sync` / `status`   | 1 deposit; root `0x6a41…19c9` = `getRoot`; "Deposited: leaf 0"; a second `deposit` refused                                                            |
| `withdraw` + send   | proof in 1.35 s CPU (with the setup); all four warnings shown (same wallet, recipient = depositor, < 24 h, set of 1); 0.0431 TON sent, 6 transactions |
| `status` afterwards | "Spent: yes"; a second `withdraw` refused locally                                                                                                     |
| balances            | wallet 0.5933 → 1.5720 TON; pool 0.354 TON (initial 0.197 + deposit-fee remainder)                                                                    |

## 24. WASM prover (step 10, 2026-11-23)

**INSECURE setup.** `crates/prover` builds for `wasm32-unknown-unknown` with `wasm-pack` 0.15.1 (`wasm-bindgen` 0.2.130). The same Rust core also serves the CLI.

**JavaScript API.**

- `generateNote(pool, denomination)` → note string (testnet; `crypto.getRandomValues`);
- `buildTree(commitments)` → root (`0x`-hex);
- `new ProvingKey(bytes)` refuses a key whose SHA-256 is not the pinned one;
- `prove(key, note, commitments, recipient, relayer, fee)` → JSON `{ body, root, nullifierHash, leaf }`, where `body` is the base64 `Withdraw` BOC. The proof is verified locally before it is returned.

**Proving key** (10.2). `withdraw-export pk` (part of `gen:withdraw`) writes `withdraw_pk.bin`: 3 352 368 bytes, arkworks uncompressed. It also writes `withdraw_pk.sha256` = `4dcbc545…a1830f`.

- The hash is compiled into the prover. `load_proving_key` compares the hash first and only then deserializes, without point checks (the hash fixes every byte).
- The key is deterministic, so CI regenerates it and diffs.
- A substituted key could break the proof's zero-knowledge, which is why it is pinned (PV1).

**Threads.** `ark-groth16`'s default `parallel` feature would bring rayon into the WASM build. rayon cannot build a thread pool there, so proving panics. Now `withdraw` turns on `parallel` only for native builds; the prover enables it only through its own `parallel` feature, which the CLI uses.

**Timings** (10.3, Apple M1 Pro, single-threaded WASM):

| runtime                            | key hash + load | tree (12 leaves) | proof                     |
| ---------------------------------- | --------------- | ---------------- | ------------------------- |
| Node 26.13 (V8), `--target nodejs` | 210 ms          | —                | 1 547 ms (3 runs, ±1 ms)  |
| Node 26.13, `--target web` build   | —               | —                | 1 534 ms                  |
| native, 8 threads (step 3)         | —               | —                | 137 ms                    |
| Chromium 158 headless, Web Worker  | 207 ms          | 8 ms             | 1 491 ms (3 runs, median) |
| phone, Web Worker                  | not measured    |                  |                           |

The benchmark page is built with `npm run build:web` and served with `npm run serve:web`:

- the output goes to `web/dist`, the only directory served;
- the page runs the prover in a module Web Worker on the FAKE e2e note and shows each phase.

The Chromium row was measured on 2026-11-23 with Playwright on the same page (served from `web/dist` on 127.0.0.1): the browser is as fast as Node. The phone row waits for a manual run on the owner's phone (question 21). The 32.7 s seen in the testnet E2E was the whole withdraw phase (sync through toncenter, proof, sending), not the proof.

**Test 10.4.** `npm run gen:wasm-proof` builds the Node package and proves with WASM for the e2e vectors (FAKE note of deposit 7 of 12, fresh recipient and relayer). It checks that the WASM tree root equals Rust's and that a tampered key is refused, then writes `wasm_withdraw.boc`. The Acton test `proof from the WASM prover is accepted by the pool` makes the same 12 deposits, sends that body and checks the payouts; a later withdrawal of the same note gets `AlreadySpent`. CI makes a fresh WASM proof and runs this test on every push (job `wasm`).

**CLI.** `tonpool withdraw` now calls the same prover with the pinned key embedded in the binary, instead of rebuilding the key from the seed (question 54).

## 25. Deposit data source and indexer (step 11, 2026-11-23)

**Decision (owner, 11.1):** the client takes the deposit and spent lists from an indexer snapshot and falls back to the pool's full history through the public API. The threat model is in `threat-model.md`, "Deposit data source" (IX1–IX13).

**Snapshot** (`cli::snapshot`, format `tonpool-snapshot-v1`): JSON with the pool address, every deposit in leaf order (`commitment`, `utime`, `depositor`) and every spent nullifier hash. It holds only public chain data. Parsing is strict: unknown fields, another pool, non-canonical field elements and repeated spent hashes are errors.

**Bundle** (format `tonpool-snapshot-v2`, 2026-11-24, owner's decision): what the indexer serves is `{"format":"tonpool-snapshot-v2","pools":[…]}`, one entry (`pool`, `deposits`, `spent`, as in v1) per canonical pool, so one request, the same for every user, covers every pool and does not show which pool the user looks at. A client reads the entry of the pool it syncs, but parses every entry strictly first: a bad entry anywhere, a pool listed twice, or more entries than there are canonical pools (§30) drops the whole bundle. A pool not listed (never synced by the indexer, for example not deployed) is an error for that pool only, and its sync falls back to the full history. v1 stays the form of one pool's lists inside the web worker.

**Indexer** (`crates/indexer`, binary `tonpool-indexer`, axum 0.8.9 with `http1` and `tokio` only, tokio 1.54.1):

- every 20 s rebuilds every canonical testnet pool from its full history (same code as the CLI); a pool's lists replace its previous ones only if they give the pool's current root and the pool is canonical, otherwise that pool keeps its last good lists; the bundle is published once at least one pool has lists;
- one route, `GET /v1/snapshot`, the same bytes for everyone, `Cache-Control: public, max-age=10`, `Access-Control-Allow-Origin: *` (the web client is on another origin; no credentials, 2026-11-24); no path or query parameter is read, every other path is 404, other methods 405;
- no request logging: no `tracing` feature in axum, no middleware, nothing written per request. CI checks that the HTTP stack (axum, hyper, tower, tokio) depends on no logging crate. **Operators:** a reverse proxy or TLS terminator in front must not keep access logs either;
- binds `127.0.0.1:8787` by default (`TONPOOL_INDEXER_BIND`); uses its own toncenter key.

**Client** (`TONPOOL_INDEXER=<url>`): only `https://` or `http://` to localhost. One request, `GET <url>/v1/snapshot`, no redirects, at most 256 MiB. The web client fetches the bundle once and uses it for every pool's sync that starts within 10 s (the `max-age`); a failed request is not kept. The pool's entry is then checked like any source:

1. leaves exactly `0..n`, rebuilt root equal to `getRoot` read from the contract through toncenter (11.3);
2. used only if it is current and lists exactly `getNextIndex` deposits. A deposit whose insertion is still running cannot be confirmed by the root, so a snapshot that lists one is dropped (IX13);
3. any problem (unreachable, malformed, wrong, behind, pending insertion) → the full history through the public API, and `sync` says why;
4. a "spent" claim for the user's own note is re-checked against the full history (IX3).

**Withdraw only against the current root** (IX2, applies to both sources): a list behind the contract still has a known root, but a proof against it would let whoever served the shortened list recognise the withdrawal. `withdraw` now refuses unless the rebuilt root equals `getRoot`.

Checked on testnet (2026-11-23): the indexer built a snapshot of the real pool (2 deposits, 1 spent); `tonpool sync` through it dropped the snapshot because the second deposit's insertion was still pending (question 58) and synced from the full history; the root matched the pool.

## 26. Deposit fee refund (2026-11-23, resolves question 36)

**Decision (owner):** what the insertion does not spend of `depositFee` goes back to the depositor; the pool keeps `DEPOSIT_STORAGE_SHARE` = 0.01 TON per deposit for its storage (§10: about 0.009 TON a year). Threat model RF1–RF8.

**How.**

- `ContinueInsert` carries `refundTo: address` (it was payload-free). The tree step still reads everything from storage, so the result never depends on the body (spec #2).
- The deposit transaction reserves `balance before + denomination + DEPOSIT_STORAGE_SHARE` and passes the rest on with `refundTo` = the depositor.
- Each continuation step reserves the balance before its message. If levels remain, it sends the rest to itself with the same `refundTo`. On the last step it sends the rest to `refundTo`: non-bounceable, no body, `CARRY_ALL_BALANCE | IGNORE_ERRORS`. If the refund cannot be paid (less than its forward fee), the step and the new root stand and the rest stays in the pool.
- `refundTo` is believed only in a message from the pool itself. A `ContinueInsert` from anyone else refunds that sender, from that sender's own value (resuming a stalled insertion costs the resumer only the gas).
- A `ContinueInsert` from the pool that finds nothing pending (a stranger finished the insertion first) refunds its value to its `refundTo` instead of failing, so the depositor still gets the rest. From anyone else it still fails with `NoPendingInsert` and bounces.
- `Init` requires `depositFee > DEPOSIT_STORAGE_SHARE`.

**Measured** (emulator, depth 20, leaf 0): refund 0.1465 TON, insertion cost 0.1435 TON (5 steps + log + forward fees). The depositor pays 1.1535 TON for a 1 TON note instead of 1.3 TON; the deposit message itself is still exactly `denomination + depositFee`.

**Anonymity.** The refund goes to the depositor, who is already public in the deposit transaction. Its amount depends on the leaf path (public through the log) and the network's prices, not on anything the user chooses. Nothing on the withdraw side changes.

**Consequence.** The pool code changed, so the canonical address changed: the §22 pool is superseded and needs a new deploy. The new canonical testnet pool (1 TON, fee 0.3 TON, 20/30/4) will be at `kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_` (computed by `scripts/deploy_pool.tolk` in emulation; not deployed).

## 27. Web client (step 12, 2026-11-23)

**INSECURE setup, testnet only.** A static Svelte 5 + Vite + TypeScript app in `app/`. Threat model FE1–FE13.

**What runs where.**

- All logic that decides something is Rust: `crates/poolsync` (history from toncenter JSON, snapshot parsing, root checks, note status, warnings) and `crates/prover` (notes, proofs), built to WASM and run in a module Web Worker. The page does only `fetch`, TON Connect and the UI. The CLI and the indexer use the same `poolsync` code.
- **Network:** the page's own origin; `testnet.toncenter.com` without an API key (all transactions of the pool, its getters); the indexer if built with `VITE_INDEXER_URL`; the TON Connect bridges of the three listed wallets (Tonkeeper, MyTonWallet, Tonhub). Nothing else: no CDN, fonts, analytics or images from other domains.
- **CSP** (`<meta>`, and as a header from `app/scripts/serve.mjs` with `frame-ancestors 'none'`): `default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src` the list above`; img-src 'self'; style-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'`. A real deployment must send the same header (frame-ancestors cannot be set by `<meta>`).

**TON Connect** (`@tonconnect/sdk` 5.0.0, own UI): `analytics: { mode: 'off' }` (the SDK otherwise sends telemetry to `analytics.ton.org`); `walletsListSource` = the bundled `wallets.json` (otherwise `config.ton.org`); `setConnectionNetwork(testnet)`. The manifest is generated at build time from `APP_URL`. The bridge sees the IP, the wallet address and what is signed (question 61); a `ton://` link without a bridge is always offered as well.

**Screens.**

1. **Deposit** (12.3): the pool (one: 1 TON) and its anonymity set → a fresh note (WASM, `crypto.getRandomValues`) → the note is downloaded as a file; the deposit stays disabled until the download and the "I saved it" box; the note is never shown and stays in page memory for withdrawal → exactly `denomination + depositFee` with the WASM-built body.
2. **Withdraw** (12.4): the note of a confirmed deposit or a saved note file → sync → status → recipient → the warnings, acknowledged together → fresh sync, then the proof in the Worker with progress (sync, key download, pinned-hash check, proving) → send from the user's own wallet (warned) or a `ton://` link. The relayer option is shown disabled until step 13.
3. **Check a note** (12.5): deposited, still inserting, spent; from the whole pool lists only.

**Live status and details** (2026-11-23): a pool panel (address, denomination, fee, deposits, withdrawals, inserted leaves, data source, root check, explorer link, refresh); after sending, the page follows the deposit (on chain → inserting → ready) and the withdrawal (until the payout) by re-syncing the whole pool every 15 s, nothing per note. The confirmed deposit offers a shortcut to Withdraw with its note selected. The in-memory session copy is cleared when the withdrawal is recorded or the page closes. Withdraw offers "use my connected wallet" for tests, with an extra warning (recipient = sending wallet). The wallet panel explains the desktop QR flow and wrong-network errors and links the testnet faucet bot. The page never asks toncenter about the user's wallet (no balance query: it would tie the IP to the wallet address).

**Warnings** (12.6, `poolsync::client::withdraw_warnings`, the same as the CLI): own wallet sends the withdrawal (and its bridge sees the IP); recipient = depositor; less than 24 h since the deposit; anonymity set below 20.

**Sync** follows §25: a snapshot is used only if current and complete; otherwise the full history; a list behind the pool is fetched again; a "spent" from the indexer is re-checked from the full history; proofs only against the current root.

**Reproducible build** (12.7): `npm run build:app` builds the WASM with absolute paths remapped and its own target dir, then Vite (no inlined assets, no timestamps), and writes `app/dist/SHA256SUMS` and the build hash. `npm run check:app-repro` builds the committed HEAD in a fresh worktree elsewhere (clean `npm ci`) and compares.

**Tests** (12.8, Playwright, Chromium): `npm run test:app` (mocked chain, in CI): CSP enforced; every request of every screen goes to an allowed host; no request, URL or browser storage contains the note's secret; no CSP violations; the note must be saved before depositing. `npm run test:app-testnet` (by hand): the full cycle on the canonical testnet pool through the page, with a test-only injected TON Connect bridge that hands each transaction to Acton (deployer-v5).

**Testnet pool v2** (deployed 2026-11-23 with `scripts/deploy_pool.tolk`): `kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_`, the code of §26, 1 TON, fee 0.3 TON, 20/30/4, initial balance 0.2 TON (0.1969 after Init).

**Notes kept in the browser** (owner's decision, 2026-11-24, branch `frontend`). Besides the downloaded file, each new note is stored in this browser so that a reload or a later visit finds it without the file:

- IndexedDB database `uroprotocol-vault`. One AES-GCM 256 key per origin, made with `crypto.subtle.generateKey(..., extractable: false)`, stored in the same database.
- A record is `{ id, iv, data }`: a random UUID, a fresh 96-bit IV, and the ciphertext of `{ note, denomination, createdAt, sent }`, with `uroprotocol-note-v1:<id>` as additional data. Nothing else is stored in the clear.
- On load every record is decrypted and checked like a note file (WASM parser, canonical pool of the same denomination). Records that fail are counted and left alone.
- A note is deleted from storage as soon as its withdrawal is seen on chain, and the user can delete one note or all of them.
- The file is optional (owner's decision, 2026-11-24): the deposit is enabled once the browser copy was written and read back to the same note, or the file was downloaded, and the user confirmed the matching statement. Without working storage the file is downloaded at once and required.

What this does not protect: anyone who can run this browser profile can decrypt the notes (the key is next to them), and an injected script could read every stored note (threat model FE14, FE15).

**Structure and languages** (branch `frontend`, 2026-11-24). `app/src` is split by feature: `app/` (shell, header, wallet bar, `tabs.ts`: the Pool and Docs tabs), `features/pool/` (the Pool tab: deposit, withdraw and check, picked with a switch; `actions.ts` lists them), `features/<action>/` (deposit, withdraw, check), `features/docs/` (Docs content in `content/{en,ru}.ts`), `ui/` (shared components and amount formatting), `lib/` (chain, sync, prover, vault: unchanged logic), `i18n/` (strings). A new tab is one entry in `tabs.ts`, a new pool action one entry in `actions.ts`, each with a folder in `features/`. The interface is in English or Russian (`i18n/en.ts`, `i18n/ru.ts`; the Russian table must have every English key, checked by the type checker and a test), English by default unless the browser's language is Russian. The choice is the only thing in `localStorage` (`uroprotocol-lang`): no note, nothing sent anywhere. Warnings from the Rust client are shown by their code in the chosen language; other Rust error messages stay in English. Amounts are shown in Gram (`COIN` in `i18n/index.svelte.ts`).

## 28. Relayer (step 13, 2026-11-23)

**Decisions (owner):** send through Acton (no key in the relayer); check what the pool will check, before sending; one fixed fee of 0.05 TON (since v2.1 the fee follows gas prices, §30); the web client's relayers are fixed at build time, the CLI takes any by hand. Threat model RL1–RL17, questions 62–63.

**`tonpool-relayer`** (`crates/relayer`, axum + tokio, no new crates; listens on `127.0.0.1:8788`):

- **One process, every pool** (2026-11-24): the relayer serves all canonical pools from one wallet through one send queue. Several processes on one wallet would send at the same time and clash on its seqno.
- `GET /v1/info` → `{ network: "testnet", relayer, relayerFriendly, pools: [{ pool, fee: "50000000" }, …] }`. Each `fee` is `relayer_fee` at that pool's current `getWithdrawMinValue` (§30), read at most every 30 s for this endpoint. A pool whose minimum cannot be read (not deployed, RPC down) is left out; `503` if none can be read. Clients parse every entry strictly (a malformed or repeated entry refuses the relayer) and use the entry of their pool.
- `POST /v1/withdraw` with `{ "pool": "<address>", "body": "<base64 BOC>" }`, at most 4 KiB → `202 {status: "sent"}`, or `400` (malformed, no `pool`, a pool it does not serve, wrong relayer, the proof does not verify for the named pool), `409` (unknown root, spent or in-flight nullifier), `503` (busy: no free check slot or a full queue, with `Retry-After`; or the chain cannot be asked), `502` (sending failed). Error answers carry no request data. CORS `*` (no cookies, no credentials).
- **Checks, in order** (`Relayer::check`): the named pool is one it serves (the proof is verified for exactly that pool, so naming another pool fails the proof: the pool address is bound in `extDataHash`); base64, BOC, the strict body parser `common::messages::parse_withdraw` (opcode, three points of exactly 48/96/48 bytes, canonical root and nullifier hash, the ext cell, no trailing data, workchains 0/−1); `relayer` = its own address; `prover::verify_withdraw` (compressed points with subgroup checks, Groth16 with the pinned key, public inputs `[root, nullifierHash, extDataHash(testnet, pool, recipient, relayer, fee)]`); `fee` = the fee at a fresh `getWithdrawMinValue` (409 otherwise: prices moved, the client fetches the terms again); `isKnownRoot`; the nullifier account (computed locally) is not yet created. Then one send per nullifier hash per 10 minutes (`RETRY_AFTER`; proofs are malleable, so never per proof bytes), and one send at a time. After 10 minutes the same note is sent again only if every check passes again, including "the nullifier account does not exist": the pool refused the first message (for example the minimum rose before it arrived), so the user is not locked out (RL13). A send the network did not take frees the note at once. The exact checked cell is what is sent, with the `getWithdrawMinValue` read for the fee check.
- **Send queue** (2026-11-24, owner's decision; RL14–RL17): a request that passed every check takes a place in a FIFO queue of `QUEUE_LEN = 8` (the one being sent included) and waits for its send turn; the HTTP answer still comes when the network took the message, so the clients are unchanged (the web client waits up to 300 s; a send takes tens of seconds). A full queue answers `503` with `Retry-After: 30` at once. One queued request per nullifier hash (`409` for another). In its turn the chain checks (fee at today's minimum, `isKnownRoot`, nullifier account) run again: a request that went stale while waiting is refused with `409` and nothing is sent. A client that goes away while waiting frees its place and is never sent; once its send has started it completes. The send turn is held by the blocking send itself, so a dropped request never lets two sends overlap (the wallet's seqno). Throughput is still one send at a time, a few per minute (question 63).
- **Sending:** `acton script scripts/send_to_pool.tolk --net testnet <denomination> <min> <hex>` (the denomination of the checked pool) from the repository root (wallet `deployer-v5`; `RELAYER_ADDRESS` must be its address). The script now refuses when the wallet's balance is below the amount plus 0.05 TON: a wallet without funds accepts the external message and sends nothing, which looked like a send (seen on 2026-11-23).
- **No logs:** nothing is written per request; CI checks that the HTTP stack has no logging crate. **Onion:** run it as a Tor hidden service (`HiddenServiceDir …` / `HiddenServicePort 80 127.0.0.1:8788` in `torrc`); the CLI and the web build accept `http://….onion` relayer URLs (the CLI through `torsocks`).

**Clients:**

- CLI: `tonpool withdraw --note <file> --recipient <addr> --relayer <url>`: reads the terms, refuses another pool or a fee above the denomination, proves with `relayer` and `fee` bound, submits, prints what the recipient (`denomination − fee`) and the relayer get.
- Web: `VITE_RELAYERS` (comma-separated) at build time adds each relayer to the CSP and to the Withdraw screen. Picking one reads its terms, adds the warning that the relayer sees the IP, proves through WASM `proveWithdrawVia` and submits; no wallet is needed, so a fresh empty address can receive.

**Tests:** 6 relayer tests with real proofs (INSECURE key, FAKE notes): a valid body is sent once with the pool's minimum; a second copy and a re-randomized proof of the same note are refused while in flight; a substituted recipient, a proof made for another fee, another relayer, a spent nullifier, an unknown root, an unreachable chain, malformed bodies and non-curve points are all refused and nothing is sent; the HTTP surface (413, 405, 404, 503, CORS); the CLI client against a live relayer. 7 mutations (each check removed) are caught.

## 29. Decisions of the open-questions pass (2026-11-23)

The owner's instruction: decide every open question for security and speed first, with scaling in mind. The full list is in `resolved-questions.md`. What changes the design:

- **#6 decided: depth 20, root history 30, 4 levels per step.** These are the values of both testnet pools; the reasons are in question 16. The earlier "working assumption" notes in §7, §9 and §10 now refer to these approved values.
- **Self-withdrawal is `relayer = recipient`, `fee = 0`.** The clients set it; the contract does not enforce it (question 18).
- **Measured on testnet with `scripts/testnet_config.tolk`:** gas, storage and forward prices, and the freeze and delete limits, are identical to the emulator's config (questions 26, 33, 38).
- **A delayed continuation** leaves withdrawals working and the pending insertion intact (`tests/pool_pending_insert.test.tolk`, question 58). The app re-syncs and refuses to send a deposit while an insertion runs.
- **The client refuses a note whose commitment is the empty leaf** (question 32).

**Pool v3 (queued; needs a deploy, question 65).** Both changes alter the canonical address, so they ship together:

1. `checkCommitment` also refuses `commitment == 0` (`ZERO_LEAF`), before any state is touched. New negative test: a deposit of 0 is bounced and the state is unchanged.
2. `depositFee = 0.5 TON`, about 3.5× the measured worst case (was 0.3 TON, 2.1×). Since §26 the surplus is refunded, so the margin costs nothing. It raises the gas price increase the pool survives before insertions stall.

Until v3 is deployed, the code and the app stay on v2. The client already refuses commitment 0, so v2 is safe for every deposit made through our clients.

## 30. Pool v2.1: deposit value at the network's prices (2026-11-23)

Owner's request: a deposit should carry `1 TON + gas`, with the gas computed up front, instead of a fixed `depositFee` of 0.3 TON of which half comes back. v2.1 replaces the queued v3 (§29): instead of a larger fixed margin, the deposit value follows the network's prices.

**Storage.** `depositFee` is removed: `PoolStorage = { denomination, depth, historySize, levelsPerStep, tree }`. The canonical address is `hash(code, these parameters, tree = null)`.

**Deposit value.** `depositValue()` is computed in the contract from the network's current config, the same way as `withdrawMinValue` (§18):

```
steps = ceil(depth / levelsPerStep)
depositValue = denomination
             + steps × gasFee(INSERT_STEP_GAS)                        // bound of one step, 650 000 gas
             + (steps − 1) × forwardFee(ContinueInsert)               // the pool's messages to itself
             + forwardFee(deposit log) + forwardFee(refund)
             + DEPOSIT_STORAGE_SHARE                                  // 0.01 TON
```

- `getDepositValue()` returns it. Clients read it right before sending and attach exactly that amount.
- A `Deposit` is accepted only if its value **equals** `depositValue()` at execution. If prices changed in between, the deposit is refused and bounced, never kept or partly refunded (invariant 5).
- The value depends only on the parameters and the network's prices, never on the pool's state, so every depositor attaches the same amount at the same time (anonymity rule "fixed shape").
- With today's prices at depth 20 it is about 1.227 TON for a 1 TON pool; what the insertion does not spend (about 0.074 TON) comes back as in §26.

**Storage share with a cap.** The pool keeps `DEPOSIT_STORAGE_SHARE` only for leaves `< STORAGE_SHARE_DEPOSITS` (100). That is 1 TON in total, about 100 years of the pool's storage (§10). For later leaves the share is refunded with the rest. The amount sent stays the same: only the refund differs, and the leaf index is public anyway.

**Commitment 0** (the empty leaf) is refused with `CommitmentIsEmptyLeaf` (416), before any state is touched (question 32).

**Price changes.**

- _Before a deposit:_ the value follows the prices automatically, so no admin and no stalls are needed (questions 34, 35).
- _During an insertion:_ the steps already carry the bound of 650 000 gas each, while the measured worst step is 449 414. A larger price rise in the middle of one insertion stalls it. Anyone can finish it with `ContinueInsert` (§9), and the refund still goes to whoever pays.
- _TVM repricing:_ if an upgrade makes the insertion itself cost more gas than `INSERT_STEP_GAS`, every deposit stalls for good: the pool has no admin. The bound therefore keeps 30 % headroom over the measured worst step (`pool_gas` test: `worstStep × 1.3 < INSERT_STEP_GAS`). It was 500 000 (10 %) before 2026-11-24. The headroom costs the depositor nothing, because unused gas is refunded: the deposit value rose by 0.05 TON and the refund by the same amount (DV6).

**Who can take the storage reserve.** Nobody. Only the network takes storage rent from the balance. No message moves the reserve (invariant 6).

**Levels per step are at most 4.** `Init` refuses `levelsPerStep > 4`. A test found that one step of 5 levels exceeded the old bound of 500 000 gas, so every deposit would stall; with 650 000 it would leave too little headroom (DV6).

**Pools.** There are five canonical pools: **1, 10, 50, 100 and 1000 TON** (owner's choice; 1000 added on 2026-11-24). Each is its own anonymity set, and its address is `hash(code, denomination, 20, 30, 4, null)`. Clients accept only these five (`poolsync::pool::DENOMINATIONS`). A 0.1 TON pool was dropped: the deposit gas (~0.18 TON) and the relayer fee floor would eat most of it.

| Pool     | Address (testnet, deployed 2026-11-24)                                | Deposit now (emulator = testnet prices) | Relayer fee |
| -------- | --------------------------------------------------------------------- | --------------------------------------- | ----------- |
| 1 TON    | `kQCguF4ADuhr-dfDmdSpEglRhn2cQamRoxKZdCPLQGASxVfl`                    | 1.227 TON                               | 0.05 TON    |
| 10 TON   | `kQAgYv3jJ5u2cpnsG8pJUtfsREceU4FDYn4nWvP0NAqmv9J3`                    | 10.227 TON                              | 0.05 TON    |
| 50 TON   | `kQDdwdpGzDYUTShz4d0N6NkR-EQk50hvg383piENKl9TxIOo`                    | 50.227 TON                              | 0.05 TON    |
| 100 TON  | `kQDTYF2GwJW2kWo7SIFukubWAF3CRdEs3r-OIHpfmTkhhciL`                    | 100.227 TON                             | 0.05 TON    |
| 1000 TON | `kQB-BjS5jfLYZik98DrYnS8-YIErsexy1vYlp4tCaFMC73FC` (not deployed yet) | 1000.227 TON                            | 0.05 TON    |

At depth 20 the deposit value is `denomination + 0.227201356 TON`. The insertion spends about 0.1436 TON, and about 0.0736 TON comes back. The relayer fees in the table are at today's prices.

**Relayer fee** (owner's decision; the 0.3 % share of the amount was dropped on 2026-11-24, so every pool pays the same): `relayer_fee(d, min) = min(d, floor(min))`, where `min` is the pool's current `getWithdrawMinValue` (the gas of a whole withdrawal, §18) and `floor(min) = min × 1.15` rounded up to a whole 0.01 TON. At today's prices `min` is 0.0431 TON and the floor 0.05 TON. The floor follows gas prices, so a relayer never relays at a loss (until 2026-11-24 it was a fixed 0.05 TON, which a 15 % rise would have put below the cost). The rounding keeps the fee the same for small price moves, so every withdrawal of one pool in one price period pays the same fee. A minimum of 0 or above `MAX_WITHDRAW_MIN` (0.2 TON, about 4.6 × today) is refused by the clients and by the relayer (RL12): the minimum comes from an RPC server, which must not be able to raise the fee towards the whole denomination. The CLI and the web client accept a relayer only if it asks **exactly** this fee; a relayer asking more is refused, never shown to the user. The contract is unchanged here: the fee is bound by the proof and limited by `fee ≤ denomination`.

**Services.** One indexer process serves every canonical pool in one bundle (§25), and one relayer process serves every canonical pool from one wallet (§28), both since 2026-11-24. `TONPOOL_DENOMINATION` is no longer read by either.

**Scripts.**

- `acton script scripts/deploy_pool.tolk [--net testnet] <denomination>` deploys one pool.
- `send_to_pool.tolk <denomination> <amount> <body>` accepts only a canonical pool and at most the denomination plus 0.5 TON.
