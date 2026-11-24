// Chain access from the browser: toncenter testnet without an API key (a key in a web page is
// public), or the indexer's snapshot. Only whole-pool requests: all transactions of the pool,
// its getters, the snapshot. Nothing names a note, commitment, leaf or nullifier (FE6).
import { INDEXER_URL, TONCENTER_API } from './config';
import { backgroundSync, foregroundActive, syncProgress } from './progress.svelte';

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let lastCall = 0;

/** toncenter without a key allows about 1 request per second. */
async function throttle() {
    const wait = lastCall + 1100 - Date.now();
    if (wait > 0) await sleep(wait);
    lastCall = Date.now();
}

const REQUEST_TIMEOUT_MS = 12_000;
const FETCH: RequestInit = { credentials: 'omit', referrerPolicy: 'no-referrer', cache: 'no-store', redirect: 'error' };

/** `background`: a prefetch nobody waits for; it lets every foreground sync go first and shows
 * nothing in the progress. */
async function call(
    method: string,
    query: Record<string, string> | null,
    body?: unknown,
    background = false,
): Promise<unknown> {
    let last = '';
    for (let attempt = 0; attempt < 6; attempt++) {
        if (background) {
            while (foregroundActive() && !backgroundSync.stopped) await sleep(250);
            if (backgroundSync.stopped) throw new Error('background sync stopped');
        }
        if (attempt > 0 && !background) {
            // Shown to the user: toncenter asked to slow down, the next try is at this time.
            syncProgress.retryAt = Math.max(Date.now(), lastCall + 1100) + 1500 * attempt;
        }
        await throttle();
        if (attempt > 0) await sleep(1500 * attempt);
        if (!background) syncProgress.retryAt = 0;
        const url = new URL(`${TONCENTER_API}/${method}`);
        for (const [k, v] of Object.entries(query ?? {})) url.searchParams.set(k, v);
        const timer = AbortSignal.timeout(REQUEST_TIMEOUT_MS);
        // A background request is also cut when the user leaves the Pool tab.
        const signal = background ? AbortSignal.any([timer, backgroundSync.abort.signal]) : timer;
        const timeout = `toncenter ${method} timed out`;
        let resp: Response;
        try {
            resp = await fetch(url, {
                ...FETCH,
                signal,
                method: body === undefined ? 'GET' : 'POST',
                headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
                body: body === undefined ? undefined : JSON.stringify(body),
            });
        } catch (e) {
            if (signal.aborted) throw new Error(timeout);
            last = `toncenter ${method}: ${e instanceof Error ? e.message : e}`;
            continue;
        }
        const json = (await resp.json().catch(() => null)) as {
            ok?: boolean;
            result?: unknown;
            error?: string;
            code?: number;
        } | null;
        if (signal.aborted) throw new Error(timeout);
        if (json?.ok) return json.result;
        const code = json?.code ?? resp.status;
        last = `toncenter ${method}: ${json?.error ?? 'error'} (code ${code})`;
        if (code === 542 && query?.archival === 'true') break;
        if (code !== 429 && code < 500) break;
    }
    throw new Error(last);
}

interface TxJson {
    transaction_id: { lt: string; hash: string };
}

// Transactions already fetched in this tab, per pool (memory only, gone on reload). A re-sync
// fetches only the pages down to the newest one known. It is public chain data, and WASM checks
// the merged list against the pool's root like any other: a bad merge fails closed (see sync.ts).
const known = new Map<string, TxJson[]>();

/** Whether a re-sync of this pool would merge onto transactions already fetched. */
export function hasTransactions(pool: string): boolean {
    return known.has(pool);
}

/** Forgets the transactions of a pool, so the next sync fetches its whole history again. */
export function forgetTransactions(pool: string) {
    known.delete(pool);
}

async function transactionsFrom(
    pool: string,
    archival: boolean,
    have: TxJson[] = [],
    background = false,
): Promise<TxJson[]> {
    const PAGE = 50;
    const all: TxJson[] = [];
    const seen = new Set<string>();
    const old = new Set(have.map((t) => `${t.transaction_id.lt}:${t.transaction_id.hash}`));
    let reached = false;
    let cursor: { lt: string; hash: string } | null = null;
    for (;;) {
        const q: Record<string, string> = { address: pool, limit: String(PAGE), archival: String(archival) };
        if (cursor) {
            q.lt = cursor.lt;
            q.hash = cursor.hash;
        }
        const page = (await call('getTransactions', q, undefined, background)) as TxJson[];
        if (!Array.isArray(page)) throw new Error('toncenter: transactions are not a list');
        let fresh = 0;
        for (const t of page) {
            if (old.has(`${t.transaction_id.lt}:${t.transaction_id.hash}`)) {
                reached = true; // newest first: everything after this is known
                break;
            }
            if (seen.has(t.transaction_id.lt)) continue; // the page starts at the cursor
            seen.add(t.transaction_id.lt);
            all.push(t);
            fresh++;
        }
        if (!background) syncProgress.page++;
        const last = page[page.length - 1];
        if (reached) return [...all, ...have];
        if (fresh === 0 || page.length < PAGE || !last) break;
        cursor = { lt: last.transaction_id.lt, hash: last.transaction_id.hash };
    }
    return all;
}

/** Every transaction of the pool as a JSON array (any order; WASM sorts and checks). */
export async function poolTransactions(pool: string, background = false): Promise<string> {
    const fetched = known.has(pool);
    const have = known.get(pool) ?? [];
    let all: TxJson[];
    try {
        // With a known history only the newest pages are needed: a regular node has them.
        all = await transactionsFrom(pool, !fetched, have, background);
    } catch (e) {
        // Archival nodes are often busy on testnet (code 5xx); a regular node keeps only
        // recent history, and the leaf-order and root checks then fail instead of guessing.
        if (!fetched && e instanceof Error && /code 5\d\d|getTransactions timed out/.test(e.message))
            all = await transactionsFrom(pool, false, [], background);
        else throw e;
    }
    known.set(pool, all);
    return JSON.stringify(all);
}

/** A get-method returning one integer, as `0x…` hex. */
export async function getter(pool: string, method: string, background = false): Promise<string> {
    const r = (await call('runGetMethod', null, { address: pool, method, stack: [] }, background)) as {
        exit_code: number;
        stack: [string, string][];
    };
    if (r.exit_code !== 0) throw new Error(`get-method ${method} failed with exit code ${r.exit_code}`);
    const [only] = r.stack;
    if (r.stack.length !== 1 || !only || only[0] !== 'num')
        throw new Error(`get-method ${method} returned an unexpected stack`);
    return only[1];
}

/** Hex or decimal get-method number as a decimal string (non-negative only). */
export function decimal(n: string): string {
    if (n.startsWith('-')) throw new Error('negative number from a getter');
    return BigInt(n).toString();
}

export const hasIndexer = INDEXER_URL !== '';

/** The indexer's whole snapshot (step 11). */
/** How long one fetched bundle serves the syncs that start after it (the indexer's
 * `Cache-Control: max-age`). */
const SNAPSHOT_REUSE_MS = 10_000;
let shared: { at: number; text: Promise<string> } | null = null;

/** The indexer's bundle of every pool (spec §25). One request serves all the pools' syncs that
 * start within `SNAPSHOT_REUSE_MS`: the same public bytes for everyone, checked per pool against
 * the contract like any snapshot. A failed request is not kept. */
export function indexerSnapshot(): Promise<string> {
    if (shared && Date.now() - shared.at < SNAPSHOT_REUSE_MS) return shared.text;
    const text = fetchSnapshot();
    const entry = { at: Date.now(), text };
    shared = entry;
    text.catch(() => {
        if (shared === entry) shared = null;
    });
    return text;
}

async function fetchSnapshot(): Promise<string> {
    const resp = await fetch(`${INDEXER_URL.replace(/\/$/, '')}/v1/snapshot`, {
        ...FETCH,
        signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
    if (!resp.ok) throw new Error(`indexer answered HTTP ${resp.status}`);
    const text = await resp.text();
    if (text.length > 256 * 1024 * 1024) throw new Error('indexer snapshot too large');
    return text;
}
