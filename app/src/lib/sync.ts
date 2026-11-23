// Pool sync (12.4, 12.5): the lists from the indexer or the full history, checked in WASM against
// the pool's getters. Same rules as the CLI (spec §25): a snapshot is used only if it is current
// and complete; otherwise, or on any error, the full history from toncenter.
import { decimal, getter, hasIndexer, indexerSnapshot, poolTransactions } from './chain';
import type { PoolChoice } from './config';
import { prover } from './prover';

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
    depositFee: string;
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
    const pool = await prover.json<PoolAddress>('canonicalPool', [choice.denomination, choice.depositFee]);
    const den = decimal(await getter(pool.raw, 'getDenomination'));
    const fee = decimal(await getter(pool.raw, 'getDepositFee'));
    if (den !== choice.denomination || fee !== choice.depositFee) {
        throw new Error('the pool on chain does not match this client (not deployed, or other parameters)');
    }
    return pool;
}

async function attempt(pool: PoolAddress, choice: PoolChoice, useIndexer: boolean): Promise<Synced> {
    const snapshot = useIndexer
        ? await prover.call('historyFromSnapshot', [await indexerSnapshot(), pool.raw])
        : await prover.call('historyFromTransactions', [await poolTransactions(pool.raw), pool.raw]);
    const nextIndex = decimal(await getter(pool.raw, 'getNextIndex'));
    const root = await getter(pool.raw, 'getRoot');
    const checked = await prover.json<Checked>('checkHistory', [snapshot, pool.raw, nextIndex, root]);
    if (useIndexer && !(checked.current && checked.complete)) {
        throw new Error(
            checked.current ? 'the snapshot lists an insertion in progress' : 'the snapshot is behind the pool',
        );
    }
    return {
        pool: pool.raw,
        poolFriendly: pool.friendly,
        denomination: choice.denomination,
        depositFee: choice.depositFee,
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
