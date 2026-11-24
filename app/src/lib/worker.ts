// Web Worker: all WASM runs here (notes, history checks, proofs), off the UI thread. Same origin
// only; receives the note from the page and never sends it anywhere else (FE4).
import init, * as wasm from '../../../crates/prover/pkg-web/prover.js';
// The active key set (keys/ACTIVE, the same as prover::KEY_SET; a Playwright-free check in
// scripts/check_repo.sh keeps them equal).
import keyUrl from '../../../keys/insecure-test/withdraw_pk.bin?url';

export type Progress = { phase: 'sync' | 'key' | 'check' | 'prove'; loaded?: number; total?: number };
export type Request = { id: number; method: string; args: unknown[] };
export type Reply = { id: number; ok?: string; error?: string; progress?: Progress };

const ctx = self as unknown as DedicatedWorkerGlobalScope;
let ready: Promise<unknown> | null = null;
let key: wasm.ProvingKey | null = null;

const CALLS: Record<string, (...a: never[]) => string> = {
    generateNote: wasm.generateNote,
    canonicalPool: wasm.canonicalPool,
    relayerFee: wasm.relayerFee,
    addressInfo: wasm.addressInfo,
    historyFromTransactions: wasm.historyFromTransactions,
    historyFromSnapshot: wasm.historyFromSnapshot,
    checkHistory: wasm.checkHistory,
    noteInfo: wasm.noteInfo,
    deprecatedPoolNotice: wasm.deprecatedPoolNotice,
    noteStatus: wasm.noteStatus,
    withdrawWarnings: wasm.withdrawWarnings,
    depositBody: wasm.depositBody,
    noteCommitment: wasm.noteCommitment,
    transferLink: wasm.transferLink,
    provingKeySha256: wasm.provingKeySha256,
};

function post(r: Reply) {
    ctx.postMessage(r);
}

/** The proving key from our own origin, accepted only if its hash is the pinned one (PV1). */
async function loadKey(id: number): Promise<wasm.ProvingKey> {
    if (key) return key;
    // same-origin: our own origin only (a fronting proxy may need its cookie; no third party gets any).
    const resp = await fetch(keyUrl, { credentials: 'same-origin', cache: 'force-cache' });
    if (!resp.ok || !resp.body) throw new Error(`proving key: HTTP ${resp.status}`);
    const total = Number(resp.headers.get('content-length') ?? 0) || undefined;
    const reader = resp.body.getReader();
    const chunks: Uint8Array[] = [];
    let loaded = 0;
    for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        chunks.push(value);
        loaded += value.length;
        post({ id, progress: { phase: 'key', loaded, total } });
    }
    const bytes = new Uint8Array(loaded);
    let off = 0;
    for (const c of chunks) {
        bytes.set(c, off);
        off += c.length;
    }
    post({ id, progress: { phase: 'check' } });
    key = new wasm.ProvingKey(bytes);
    return key;
}

ctx.onmessage = async (e: MessageEvent<Request>) => {
    const { id, method, args } = e.data;
    try {
        await (ready ??= init());
        if (method === 'proveWithdraw') {
            const k = await loadKey(id);
            post({ id, progress: { phase: 'prove' } });
            const [note, snapshot, pool, nextIndex, root, recipient] = args as string[];
            post({ id, ok: wasm.proveWithdraw(k, note!, snapshot!, pool!, nextIndex!, root!, recipient!) });
            return;
        }
        if (method === 'proveWithdrawVia') {
            const k = await loadKey(id);
            post({ id, progress: { phase: 'prove' } });
            const [note, snapshot, pool, nextIndex, root, recipient, relayer, fee] = args as string[];
            post({
                id,
                ok: wasm.proveWithdrawVia(k, note!, snapshot!, pool!, nextIndex!, root!, recipient!, relayer!, fee!),
            });
            return;
        }
        const f = CALLS[method];
        if (!f) throw new Error(`unknown method ${method}`);
        post({ id, ok: f(...(args as never[])) });
    } catch (err) {
        post({ id, error: err instanceof Error ? err.message : String(err) });
    }
};
