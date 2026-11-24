// Pool sync (12.4, 12.5): the lists from the indexer or the full history, checked in WASM against
// the pool's getters. Same rules as the CLI (spec §25): a snapshot is used only if it is current
// and complete; otherwise, or on any error, the full history from toncenter.
import { decimal, getter, hasIndexer, indexerSnapshot, poolTransactions } from './chain';
import { MAX_DEPOSIT_GAS, type PoolChoice } from './config';
import { prover } from './prover';
import { stage, tracked } from './progress.svelte';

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

/** The canonical pool for a choice; its getters must agree with the parameters. */
export async function canonicalPool(choice: PoolChoice): Promise<PoolAddress> {
    stage('pool');
    const pool = await prover.json<PoolAddress>('canonicalPool', [choice.denomination]);
    const den = decimal(await getter(pool.raw, 'getDenomination'));
    if (den !== choice.denomination) {
        throw new Error('the pool on chain does not match this client (not deployed, or other parameters)');
    }
    return pool;
}

/** `getDepositValue` now, refused unless it is above the denomination by at most the bound. */
async function depositValue(pool: string, denomination: string): Promise<string> {
    const v = decimal(await getter(pool, 'getDepositValue'));
    const gas = BigInt(v) - BigInt(denomination);
    if (gas <= 0n || gas > MAX_DEPOSIT_GAS) throw new Error("the pool's deposit value is outside the expected range");
    return v;
}

/** `getWithdrawMinValue` now and the relayer fee at it; WASM refuses a minimum out of range. */
async function withdrawTerms(pool: string, denomination: string): Promise<[string, string]> {
    const min = decimal(await getter(pool, 'getWithdrawMinValue'));
    return [min, await prover.call('relayerFee', [denomination, min])];
}

async function attempt(pool: PoolAddress, choice: PoolChoice, useIndexer: boolean): Promise<Synced> {
    stage('history', useIndexer ? 'indexer' : 'direct');
    const snapshot = useIndexer
        ? await prover.call('historyFromSnapshot', [await indexerSnapshot(), pool.raw])
        : await prover.call('historyFromTransactions', [await poolTransactions(pool.raw), pool.raw]);
    stage('state');
    const nextIndex = decimal(await getter(pool.raw, 'getNextIndex'));
    const root = await getter(pool.raw, 'getRoot');
    stage('verify');
    const checked = await prover.json<Checked>('checkHistory', [snapshot, pool.raw, nextIndex, root]);
    if (useIndexer && !(checked.current && checked.complete)) {
        throw new Error(
            checked.current ? 'the snapshot lists an insertion in progress' : 'the snapshot is behind the pool',
        );
    }
    stage('terms');
    const [withdrawMinValue, relayerFee] = await withdrawTerms(pool.raw, choice.denomination);
    return {
        pool: pool.raw,
        poolFriendly: pool.friendly,
        denomination: choice.denomination,
        depositValue: await depositValue(pool.raw, choice.denomination),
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
    return tracked(() => sync(choice, direct));
}

async function sync(choice: PoolChoice, direct: boolean): Promise<Synced> {
    const pool = await canonicalPool(choice);
    let indexerProblem: string | null = null;
    if (hasIndexer && !direct) {
        try {
            return await attempt(pool, choice, true);
        } catch (e) {
            indexerProblem = e instanceof Error ? e.message : String(e);
        }
    }
    let last: unknown = null;
    for (let i = 0; i < 3; i++) {
        try {
            return { ...(await attempt(pool, choice, false)), indexerProblem };
        } catch (e) {
            last = e;
            // A deposit landed between the history and the getters: fetch again.
            if (!(e instanceof Error && /behind the pool/.test(e.message))) break;
        }
    }
    throw last instanceof Error ? last : new Error(String(last));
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
