// A note -> its pool choice (only pools this client offers, at their canonical address).
import { POOLS, type PoolChoice } from './config';
import { readNote } from './notefile';
import { t } from '../i18n/index.svelte';
import { NETWORK } from './network';
import { prover } from './prover';

/** The pool choice of a note string, checked in WASM; throws for any other pool. */
export async function choiceOf(note: string): Promise<{ choice: PoolChoice; pool: string }> {
    const info = await prover.json<{ network: string; pool: string; denomination: string }>('noteInfo', [note]);
    // A note of the other network is never matched against this network's pools (spec §1b).
    if (info.network !== NETWORK) throw new Error(t('net.wrongNote', { net: info.network }));
    for (const choice of POOLS) {
        if (choice.denomination !== info.denomination) continue;
        const p = await prover.json<{ raw: string }>('canonicalPool', [choice.denomination]);
        if (p.raw === info.pool) return { choice, pool: p.raw };
    }
    // A pool of an earlier version (INSECURE setup): deposits closed, said plainly (spec §1b).
    const notice = await prover.call('deprecatedPoolNotice', [info.pool]);
    throw new Error(notice || 'this note is for a pool this client does not accept');
}

export async function pickNote(file: File): Promise<{ note: string; choice: PoolChoice; pool: string }> {
    const note = await readNote(file);
    return { note, ...(await choiceOf(note)) };
}
