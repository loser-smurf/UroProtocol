// Runs the WASM prover off the main thread and measures it. INSECURE setup, FAKE note.
import init, { ProvingKey, buildTree, prove, provingKeySha256 } from './pkg/prover.js';

const log = (s) => postMessage({ log: s });
const ms = (t) => `${(performance.now() - t).toFixed(0)} ms`;

onmessage = async ({ data }) => {
    try {
        log(`device: ${navigator.userAgent}`);
        log(`logical cores: ${navigator.hardwareConcurrency ?? '?'} (the prover uses one)`);
        let t = performance.now();
        await init();
        log(`wasm init: ${ms(t)}`);

        t = performance.now();
        const keyBytes = new Uint8Array(await (await fetch('withdraw_pk.bin')).arrayBuffer());
        log(`key download: ${ms(t)} (${(keyBytes.length / 1e6).toFixed(2)} MB)`);
        t = performance.now();
        const key = new ProvingKey('testnet', keyBytes); // refuses a key whose SHA-256 is not the pinned one
        log(`key hash check + load: ${ms(t)} (pinned ${provingKeySha256('testnet').slice(0, 16)}…)`);

        const v = await (await fetch('bench.json')).json();
        t = performance.now();
        const root = buildTree(v.commitments);
        log(`tree of ${v.commitments.length} leaves: ${ms(t)}${root === v.root ? '' : ' — ROOT MISMATCH'}`);

        const times = [];
        for (let i = 0; i < data.runs; i++) {
            t = performance.now();
            const res = JSON.parse(prove(key, v.note, v.commitments, v.recipient, v.relayer, v.fee));
            times.push(performance.now() - t);
            log(`proof ${i + 1}: ${times[i].toFixed(0)} ms (leaf ${res.leaf}, verified locally)`);
        }
        times.sort((a, b) => a - b);
        log(`median proof time: ${times[times.length >> 1].toFixed(0)} ms`);
        postMessage({ done: true });
    } catch (e) {
        postMessage({ error: String(e?.message ?? e) });
    }
};
