// Builds web/dist: the benchmark page, the WASM prover (pkg-web), the proving key and the
// FAKE bench vectors. Only web/dist is ever served (never the repository root: .env lives there).
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';

const dist = 'web/dist';
rmSync(dist, { recursive: true, force: true });
mkdirSync(`${dist}/pkg`, { recursive: true });
for (const f of ['index.html', 'main.js', 'worker.js']) cpSync(`web/src/${f}`, `${dist}/${f}`);
for (const f of ['prover.js', 'prover_bg.wasm']) cpSync(`crates/prover/pkg-web/${f}`, `${dist}/pkg/${f}`);
// The active testnet key set: keys/ACTIVE names one set per network ("<network> <set>" lines);
// the bench vectors are the testnet e2e vectors.
const keySet = readFileSync('keys/ACTIVE', 'utf8')
    .split('\n')
    .map((line) => line.trim().split(/\s+/))
    .find(([network]) => network === 'testnet')?.[1];
if (!keySet) throw new Error('keys/ACTIVE names no testnet key set');
cpSync(`keys/${keySet}/withdraw_pk.bin`, `${dist}/withdraw_pk.bin`);
const e2e = JSON.parse(readFileSync('circuits/withdraw/artifacts/e2e.json', 'utf8'));
writeFileSync(
    `${dist}/bench.json`,
    JSON.stringify({
        warning: 'FAKE note, INSECURE setup: benchmark only',
        note: e2e.withdrawn_note_FAKE,
        commitments: e2e.commitments,
        root: e2e.root,
        recipient: '0:' + 'e3'.repeat(32),
        relayer: '0:' + 'e4'.repeat(32),
        fee: '100000000',
    }),
);
console.log(`built ${dist}`);
