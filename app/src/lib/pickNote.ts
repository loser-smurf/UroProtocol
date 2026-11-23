// A note file -> its pool choice (only pools this client offers, at their canonical address).
import { POOLS, type PoolChoice } from './config';
import { readNote } from './notefile';
import { prover } from './prover';

export async function pickNote(file: File): Promise<{ note: string; choice: PoolChoice; pool: string }> {
    const note = await readNote(file);
    const info = await prover.json<{ pool: string; denomination: string }>('noteInfo', [note]);
    for (const choice of POOLS) {
        if (choice.denomination !== info.denomination) continue;
        const p = await prover.json<{ raw: string }>('canonicalPool', [choice.denomination, choice.depositFee]);
        if (p.raw === info.pool) return { note, choice, pool: p.raw };
    }
    throw new Error('this note is for a pool this client does not accept');
}
