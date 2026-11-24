// Pool sync (12.4, 12.5): the lists from the indexer or the full history, checked in WASM against
// the pool's getters. Same rules as the CLI (spec §25): a snapshot is used only if it is current
// and complete; otherwise, or on any error, the full history from toncenter.
import {
    decimal,
    forgetTransactions,
    getter,
    hasTransactions,
    hasIndexer,
    indexerSnapshot,
    poolTransactions,
} from './chain';
import { MAX_DEPOSIT_GAS, type PoolChoice } from './config';
import { prover } from './prover';
import { backgroundSync, foregroundActive, stage, tracked, type Stage } from './progress.svelte';

export interface Checked {
    completed: number;
    deposits: number;
    withdrawn: number;
    current: boolean;
    complete: boolean;
    root: string;
}

export interface Synced {
    pool: string;
    poolFriendly: string;
    denomination: string;
    /** Exactly what a deposit must carry right now (`getDepositValue`, spec §30). */
    depositValue: string;
    /** `getWithdrawMinValue` at this sync: the value a withdrawal carries (spec §18). */
    withdrawMinValue: string;
    /** This pool's relayer fee at that minimum (0.3 %, at least the minimum + 15 % rounded up to
     * 0.01 TON, spec §30), computed in WASM. */
    relayerFee: string;
    snapshot: string;
    nextIndex: string;
    root: string;
    checked: Checked;
    source: 'indexer' | 'direct';
    indexerProblem: string | null;
}

export interface PoolAddress {
    raw: string;
    friendly: string;
}

/** Progress for a sync the user waits for; a background sync shows nothing. */
function mark(background: boolean, s: Stage, source?: 'indexer' | 'direct') {
    if (!background) stage(s, source);
}

// Checked once per tab: the pool address follows from its code and parameters, so the
// denomination behind it cannot change.
const pools = new Map<string, PoolAddress>();

/** The canonical pool for a choice; its getters must agree with the parameters. */
export async function canonicalPool(choice: PoolChoice, background = false): Promise<PoolAddress> {
    const done = pools.get(choice.denomination);
    if (done) return done;
    mark(background, 'pool');
    const pool = await prover.json<PoolAddress>('canonicalPool', [choice.denomination]);
    const den = decimal(await getter(pool.raw, 'getDenomination', background));
    if (den !== choice.denomination) {
        throw new Error('the pool on chain does not match this client (not deployed, or other parameters)');
    }
    pools.set(choice.denomination, pool);
    return pool;
}

/** `getDepositValue` now, refused unless it is above the denomination by at most the bound. */
async function depositValue(pool: string, denomination: string, background: boolean): Promise<string> {
    const v = decimal(await getter(pool, 'getDepositValue', background));
    const gas = BigInt(v) - BigInt(denomination);
    if (gas <= 0n || gas > MAX_DEPOSIT_GAS) throw new Error("the pool's deposit value is outside the expected range");
    return v;
}

/** `getWithdrawMinValue` now and the relayer fee at it; WASM refuses a minimum out of range. */
async function withdrawTerms(pool: string, denomination: string, background: boolean): Promise<[string, string]> {
    const min = decimal(await getter(pool, 'getWithdrawMinValue', background));
    return [min, await prover.call('relayerFee', [denomination, min])];
}

async function attempt(
    pool: PoolAddress,
    choice: PoolChoice,
    useIndexer: boolean,
    background: boolean,
): Promise<Synced> {
    mark(background, 'history', useIndexer ? 'indexer' : 'direct');
    const snapshot = useIndexer
        ? await prover.call('historyFromSnapshot', [await indexerSnapshot(), pool.raw])
        : await prover.call('historyFromTransactions', [await poolTransactions(pool.raw, background), pool.raw]);
    mark(background, 'state');
    const nextIndex = decimal(await getter(pool.raw, 'getNextIndex', background));
    const root = await getter(pool.raw, 'getRoot', background);
    mark(background, 'verify');
    const checked = await prover.json<Checked>('checkHistory', [snapshot, pool.raw, nextIndex, root]);
    if (useIndexer && !(checked.current && checked.complete)) {
        throw new Error(
            checked.current ? 'the snapshot lists an insertion in progress' : 'the snapshot is behind the pool',
        );
    }
    mark(background, 'terms');
    const [withdrawMinValue, relayerFee] = await withdrawTerms(pool.raw, choice.denomination, background);
    return {
        pool: pool.raw,
        poolFriendly: pool.friendly,
        denomination: choice.denomination,
        depositValue: await depositValue(pool.raw, choice.denomination, background),
        withdrawMinValue,
        relayerFee,
        snapshot,
        nextIndex,
        root,
        checked,
        source: useIndexer ? 'indexer' : 'direct',
        indexerProblem: null,
    };
}

/** Syncs the pool. `direct` skips the indexer (used to re-check a "spent" claim, IX3). */
export async function syncPool(choice: PoolChoice, direct = false): Promise<Synced> {
    asked.add(choice.denomination);
    const s = await tracked(() => sync(choice, direct));
    last.set(choice.denomination, { synced: s, at: Date.now() });
    return s;
}

// The last checked sync of each pool in this tab (memory only), shown at once when the user
// comes back to a pool while a fresh sync runs. Anything that sends or proves syncs again.
const last = new Map<string, { synced: Synced; at: number }>();

export function lastSync(choice: PoolChoice): { synced: Synced; at: number } | null {
    return last.get(choice.denomination) ?? null;
}

// Pools the user has synced (or tried to): the background leaves them alone, also after a
// failure, which the user's own screen reports and retries.
const asked = new Set<string>();
let generation = 0;

/** Stops the background syncs (the user left the Pool tab). */
export function stopPrefetch() {
    backgroundSync.stopped = true;
    backgroundSync.abort.abort();
    generation++;
}

/** Syncs, one by one, the pools not synced yet in this tab, so opening one later is instant.
 * Behind every sync the user waits for (their requests go first) and without progress on
 * screen. The same whole-pool requests as any sync (FE6): fetching every pool also hides which
 * one the user looks at. A failure is left to the user's own sync to report. */
export async function prefetchPools(choices: readonly PoolChoice[]): Promise<void> {
    const mine = ++generation;
    backgroundSync.stopped = false;
    backgroundSync.abort = new AbortController();
    for (const c of choices) {
        // Wait for the user's own syncs first: the pool they opened may be among these.
        while (foregroundActive() && mine === generation) await new Promise((r) => setTimeout(r, 250));
        if (mine !== generation) return;
        if (last.has(c.denomination) || asked.has(c.denomination)) continue;
        const started = Date.now();
        try {
            const s = await sync(c, false, true);
            const now = last.get(c.denomination);
            if (!now || now.at < started) last.set(c.denomination, { synced: s, at: Date.now() });
        } catch {
            // Not deployed, toncenter busy, stopped: the pool syncs when the user opens it.
        }
    }
}

async function sync(choice: PoolChoice, direct: boolean, background = false): Promise<Synced> {
    const pool = await canonicalPool(choice, background);
    let indexerProblem: string | null = null;
    if (hasIndexer && !direct) {
        try {
            return await attempt(pool, choice, true, background);
        } catch (e) {
            indexerProblem = e instanceof Error ? e.message : String(e);
        }
    }
    let failure: unknown = null;
    // Only a merged history gets a second try in full; a network error is reported as is.
    let merged = hasTransactions(pool.raw);
    for (let i = 0; i < 3; i++) {
        try {
            return { ...(await attempt(pool, choice, false, background)), indexerProblem };
        } catch (e) {
            failure = e;
            // Never keep a history that did not check: the next try fetches it whole.
            forgetTransactions(pool.raw);
            // A deposit landed between the history and the getters: fetch again. Any other
            // failure gets one more try with the whole history (the merged one may be bad).
            if (e instanceof Error && /behind the pool/.test(e.message)) continue;
            if (!merged) break;
            merged = false;
        }
    }
    throw failure instanceof Error ? failure : new Error(String(failure));
}

export interface NoteStatus {
    deposited: boolean;
    leaf: number | null;
    copies: number;
    pending: boolean;
    depositUtime: number | null;
    depositor: string | null;
    spent: boolean;
    anonymitySet: number;
    withdrawn: number;
}

/** A note's status; a "spent" from the indexer is re-checked from the full history (IX3). */
export async function noteStatus(
    note: string,
    choice: PoolChoice,
    synced: Synced,
): Promise<{ status: NoteStatus; synced: Synced }> {
    const args = (s: Synced) => [note, s.snapshot, s.pool, s.nextIndex, s.root];
    let status = await prover.json<NoteStatus>('noteStatus', args(synced));
    if (status.spent && synced.source === 'indexer') {
        synced = await syncPool(choice, true);
        status = await prover.json<NoteStatus>('noteStatus', args(synced));
    }
    return { status, synced };
}
