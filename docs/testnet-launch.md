# Testnet launch

How to put the web client, the indexer and the relayer online for a public **testnet** test. Everything here is testnet only: the trusted setup is the INSECURE fixed-seed one (question 51), so anyone can forge proofs and drain the pools. Only test TON goes in.

## What runs where

| Part                        | Runs on                                               | Public address (example)      |
| --------------------------- | ----------------------------------------------------- | ----------------------------- |
| Web client (`app/dist`)     | any static host that can send the headers below       | `https://app.example.org`     |
| Indexer (`tonpool-indexer`) | a server, behind HTTPS                                | `https://indexer.example.org` |
| Relayer (`tonpool-relayer`) | a server with the repository, Acton and `deployer-v5` | `https://relayer.example.org` |

One indexer and one relayer serve all five pools (spec §25, §28). Run **exactly one** relayer per wallet: two processes on one wallet clash on its seqno.

## 0. Production keys (spec §1b) — once, by the owner

The pools must not run the INSECURE test keys. Before deploying:

1. Import two fresh testnet wallets into Acton (never `deployer-v5`: its mnemonic is exposed):
   `acton wallet import --name deployer-testnet-v2 --version v5r1 --local` and the same for `relayer-testnet-v2`. Fund the deployer with about 1.1 TON (five pools × 0.2 TON plus fees) and the relayer with about 0.5 TON.
2. Generate the keys, in a terminal, on your own machine (not in CI, not on a server):
   `cargo run --release -p withdraw --features production-setup --bin gen-keys -- --production-testnet`
   and type the confirmation. It writes `keys/testnet-v2/` and prints the two hashes.
3. Copy `keys/testnet-v2/withdraw_pk.bin` somewhere outside the repository as a backup.
4. Commit `keys/testnet-v2/`, then switch everything to it: `sh scripts/switch_keys.sh testnet-v2`, run `cargo test --workspace`, `acton test`, `sh scripts/check_repo.sh`, and commit. Tag the last commit before the switch `testnet-v2.1-insecure` (the CLI there can still withdraw from the old pools).
5. `sh scripts/deploy_testnet_v2.sh` (emulation, nothing sent; it checks keys → verifier → pool code → clients), then, on your explicit go-ahead, `sh scripts/deploy_testnet_v2.sh --net testnet`. It writes `deployments/testnet.json` and checks each pool's code on chain (`cargo run -p cli --bin tonpool-deployment -- verify`).
6. Rebuild and publish the web client (its pool addresses follow from the new pool code), restart the indexer and the relayer with `RELAYER_ADDRESS` = the address of `relayer-testnet-v2`.

## 1. Pools

The pool code did not change with the relayer fee (the fee is checked by clients and the relayer, not by the contract), so the deployed pools stay. As of 2026-11-24:

| Pool     | Address                                            | State        |
| -------- | -------------------------------------------------- | ------------ |
| 1 TON    | `kQCguF4ADuhr-dfDmdSpEglRhn2cQamRoxKZdCPLQGASxVfl` | deployed     |
| 10 TON   | `kQAgYv3jJ5u2cpnsG8pJUtfsREceU4FDYn4nWvP0NAqmv9J3` | deployed     |
| 50 TON   | `kQDdwdpGzDYUTShz4d0N6NkR-EQk50hvg383piENKl9TxIOo` | deployed     |
| 100 TON  | `kQDTYF2GwJW2kWo7SIFukubWAF3CRdEs3r-OIHpfmTkhhciL` | deployed     |
| 1000 TON | `kQB-BjS5jfLYZik98DrYnS8-YIErsexy1vYlp4tCaFMC73FC` | not deployed |

```bash
acton script scripts/deploy_pool.tolk --net testnet 1000000000000   # 1000 TON pool, ~0.2 TON from deployer-v5
```

## 2. Server: indexer and relayer

1. Check out the commit you build the web client from; install Rust (from `rust-toolchain.toml`) and Acton (`Acton.toml`).
2. Import the wallet: `acton wallet import --name deployer-v5 --version v5r1 --local`. **The key is then on that server**: whoever gets into the server can spend the wallet (question 63). Keep on it only what the relayer needs: about 0.05 TON per queued withdrawal, ~0.5 TON for a full queue; fees come back with every withdrawal. `chmod 600 wallets.toml`.
3. `.env` in the repository root (never committed):

    ```
    TONCENTER_TESTNET_API_KEY=<key from @tonapibot>
    RELAYER_ADDRESS=<deployer-v5 address>
    TONPOOL_INDEXER_BIND=127.0.0.1:8787
    RELAYER_BIND=127.0.0.1:8788
    ```

4. Start both **from the repository root** (the relayer runs `acton script scripts/send_to_pool.tolk` from there):

    ```bash
    cargo run --release -p indexer --bin tonpool-indexer
    cargo run --release -p relayer --bin tonpool-relayer
    ```

    Under systemd or similar, with `WorkingDirectory` = the repository root and restart on failure. Neither prints anything about requests.

5. Check: `curl https://indexer.example.org/v1/snapshot` lists the deployed pools (`"format":"tonpool-snapshot-v2"`); `curl https://relayer.example.org/v1/info` lists every deployed pool with the same `fee` (0.05 TON at today's prices).

## 3. HTTPS in front, without logs

Both bind to `127.0.0.1`; put a TLS proxy in front. **It must not keep access logs** (threat model IX7, RL6): an IP next to a request time is what links a user's sync or withdrawal. Caddy writes no access log unless a `log` directive is set:

```
indexer.example.org {
    reverse_proxy 127.0.0.1:8787
}
relayer.example.org {
    reverse_proxy 127.0.0.1:8788
}
```

With nginx: `access_log off;` in those server blocks, and check `error_log` does not log request lines. Optionally also publish the relayer as a Tor onion service (spec §28).

## 4. Web client

Build with the public addresses (they go into the CSP, the TON Connect manifest and the build hash):

```bash
APP_URL=https://app.example.org \
VITE_INDEXER_URL=https://indexer.example.org \
VITE_RELAYERS=https://relayer.example.org \
npm run build:app
```

Publish `app/dist` as it is, with `SHA256SUMS` and the printed build hash, so anyone can check it with `npm run check:app-repro`. The host must send these headers on every response (the `<meta>` CSP cannot carry `frame-ancestors`):

| Header                       | Value                                                                                       |
| ---------------------------- | ------------------------------------------------------------------------------------------- |
| `Content-Security-Policy`    | the `content` of the CSP `<meta>` in `app/dist/index.html`, plus `; frame-ancestors 'none'` |
| `X-Content-Type-Options`     | `nosniff`                                                                                   |
| `Referrer-Policy`            | `no-referrer`                                                                               |
| `Cross-Origin-Opener-Policy` | `same-origin`                                                                               |
| `Cache-Control`              | `no-cache`                                                                                  |

and `Content-Type: application/wasm` for `.wasm`. No analytics, no CDN, no access logs on this host either. `node app/scripts/serve.mjs 4173 0.0.0.0` serves `app/dist` with exactly these headers if you put it behind the same TLS proxy.

### On Cloudflare Pages

Build here and upload the result; Pages then needs no Rust or wasm-pack:

```bash
APP_URL=https://<project>.pages.dev npm run build:app   # add VITE_INDEXER_URL / VITE_RELAYERS when they exist
npm run pages:headers                                    # app/dist/_headers: the headers above, in Pages' format
npx wrangler login
npx wrangler pages deploy app/dist --project-name <project> --branch main
```

`APP_URL` must be the address the site is served from (the TON Connect manifest names it); if the project name is taken, pick another and build again. In the Cloudflare dashboard keep **Web Analytics, Zaraz, Rocket Loader and Email Address Obfuscation off**: they inject scripts or beacons (the CSP blocks them, so the site would break rather than leak, but they must not be on). Cloudflare sees every visitor's IP and keeps its own logs; that is the same exposure as any host, and the reason to recommend Tor or a VPN.

## 5. Before announcing

- Open the site, connect a testnet wallet, deposit 1 TON, wait for the insertion, withdraw through the relayer to a fresh address. `npm run test:app-testnet` runs this cycle automatically (it spends ~1.3 TON from `deployer-v5`).
- In the browser's network panel: only the app host, `testnet.toncenter.com`, the indexer, the relayer and the TON Connect bridges; one `/v1/snapshot` request per sync round, not one per pool.
- The site, the docs and the README say **testnet** and **INSECURE setup**.

## 6. Mass test

`tonpool-loadtest` runs the whole cycle from many test wallets at once: each deposits into one pool, waits for its insertion, proves locally, withdraws through the relayer to **one** recipient and waits for the payout. It links every deposit to its withdrawal on purpose: use it only with test wallets and test TON.

1. Put the private keys of testnet **W5 (v5r1)** wallets into `loadtest/keys.txt` (the whole `loadtest/` folder is git-ignored), one per line in hex: the 32-byte seed (64 digits) or seed + public key (128 digits). Lines starting with `#` are skipped. Each wallet is the key's W5 wallet in workchain 0, subwallet 0; it is deployed by its first transfer if it is not yet.
2. Settings in `.env` or the environment:

    ```
    LOADTEST_RECIPIENT=<the one address that receives every withdrawal>
    LOADTEST_RELAYER=https://relayer.example.org     # or http://127.0.0.1:8788
    LOADTEST_DENOMINATION=1000000000                 # pool, nanoton (default 1 TON)
    LOADTEST_PARALLEL=4                              # wallets at once (1..64)
    TONPOOL_INDEXER=https://indexer.example.org      # optional: sync through the indexer
    ```

3. `cargo run --release -p loadtest --bin tonpool-loadtest -- --dry-run` prints every wallet's address and balance and whether it can pay a deposit (1 TON pool: at least ~1.28 TON). Fund the ones marked `NOT ENOUGH` (testnet faucet), then run with `--yes`.
4. The report lists, per wallet, the deposit tries and the seconds of each step (deposit, insertion, prove, relay, payout), with averages and maxima; it is also written to `loadtest/report-<time>.json` (addresses and times only).

The pool runs one insertion at a time and refuses a deposit sent during another's insertion (it bounces back, spec §2); the tool sends such a deposit again, up to 5 times, and counts it. A note is kept in `loadtest/notes/` (owner-only) from just before its deposit until its payout: after a failed run, finish it with `tonpool withdraw --note loadtest/notes/<file>`. Keys and notes are never printed or put in the report. The signatures carry testnet's wallet id, so mainnet wallets of the same keys refuse them.

## Not covered yet

- `tonpool-loadtest` is tested offline (W5 layout against a live testnet wallet's address, signatures, keys file, a dry run against testnet) but has not yet sent a real transaction: run it first with one wallet.
- No load test: 1000 visitors are estimated, not measured (indexer one request per visit; toncenter ~25 getter calls per visit in the background; relayer a few withdrawals a minute, queue of 8).
- The time of one relayer send on testnet is not measured; if it is above ~37 s, the last request in a full queue misses the web client's 300 s timeout.
- The relayer key on a server (question 63) and the INSECURE setup (question 51) make this unsuitable for real value.
