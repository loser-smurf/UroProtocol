// Step 10.4: a withdraw proof made by the WASM prover (crates/prover, `wasm-pack --target
// nodejs`) for the end-to-end vectors, written for the Acton test tests/e2e.test.tolk.
// INSECURE setup, FAKE note. Also prints how long loading the key and proving take.
//
//   npm run gen:wasm-proof

import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const prover = require('../../crates/prover/pkg-node/prover.js');

const ART = 'circuits/withdraw/artifacts';
const e2e = JSON.parse(readFileSync(`${ART}/e2e.json`, 'utf8'));
// The active testnet key set: keys/ACTIVE names one set per network ("<network> <set>" lines),
// and the Acton tests run on the testnet verifier.
const keySet = readFileSync('keys/ACTIVE', 'utf8')
    .split('\n')
    .map((line) => line.trim().split(/\s+/))
    .find(([network]) => network === 'testnet')?.[1];
if (!keySet) throw new Error('keys/ACTIVE names no testnet key set');
const keyBytes = new Uint8Array(readFileSync(`keys/${keySet}/withdraw_pk.bin`));

// Fresh recipient and relayer, used nowhere else in the tests.
const recipient = '0:' + 'e3'.repeat(32);
const relayer = '0:' + 'e4'.repeat(32);
const fee = '100000000';

let t = performance.now();
const key = new prover.ProvingKey('testnet', keyBytes);
const loadMs = performance.now() - t;

// The tree from the WASM side must equal Rust's.
const root = prover.buildTree(e2e.commitments);
if (root !== e2e.root) throw new Error(`root mismatch: ${root} vs ${e2e.root}`);

t = performance.now();
const out = JSON.parse(prover.prove(key, e2e.withdrawn_note_FAKE, e2e.commitments, recipient, relayer, fee));
const proveMs = performance.now() - t;
if (out.root !== e2e.root || out.leaf !== e2e.withdrawn_deposit) throw new Error('unexpected proof output');

// A key that is not the pinned one is refused.
const tampered = keyBytes.slice();
tampered[tampered.length >> 1] ^= 1;
try {
    new prover.ProvingKey('testnet', tampered);
    throw new Error('a tampered key was accepted');
} catch (e) {
    if (!String(e.message ?? e).includes('hash mismatch')) throw e;
}

const boc = Buffer.from(out.body, 'base64');
writeFileSync(`${ART}/wasm_withdraw.boc`, boc);
writeFileSync(
    `${ART}/wasm_withdraw.json`,
    JSON.stringify(
        {
            warning: 'INSECURE setup, FAKE note. Proof made by the WASM prover for the e2e vectors.',
            pool: e2e.pool,
            recipient,
            relayer,
            fee,
            root: out.root,
            nullifier_hash: out.nullifierHash,
            leaf: out.leaf,
        },
        null,
        2,
    ) + '\n',
);
console.log(
    `node ${process.version}: key load ${loadMs.toFixed(0)} ms, prove ${proveMs.toFixed(0)} ms, body ${boc.length} bytes`,
);
