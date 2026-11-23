// Waits for a note to reach a state (deposited and inserted, or spent) by re-syncing the whole
// pool: the same whole-pool requests as any sync, nothing about the note (FE6).
import { TRACK_INTERVAL_MS, type PoolChoice } from './config';
import { noteStatus, syncPool, type NoteStatus, type Synced } from './sync';

export interface Tracked {
    status: NoteStatus;
    synced: Synced;
}

export async function track(
    note: string,
    choice: PoolChoice,
    done: (s: NoteStatus) => boolean,
    onUpdate: (t: Tracked | null, error: string | null) => void,
    signal: AbortSignal,
): Promise<Tracked | null> {
    while (!signal.aborted) {
        try {
            const t = await noteStatus(note, choice, await syncPool(choice));
            onUpdate(t, null);
            if (done(t.status)) return t;
        } catch (e) {
            // toncenter without a key is often busy (429/5xx): show it and keep trying.
            onUpdate(null, e instanceof Error ? e.message : String(e));
        }
        await new Promise((r) => setTimeout(r, TRACK_INTERVAL_MS));
    }
    return null;
}

export function ago(utime: number | null): string {
    if (utime === null) return '';
    const s = Math.max(0, Math.floor(Date.now() / 1000) - utime);
    if (s < 90) return `${s} s ago`;
    if (s < 5400) return `${Math.round(s / 60)} min ago`;
    return `${(s / 3600).toFixed(1)} h ago`;
}
