// What a pool sync is waiting for right now, so a slow toncenter does not look like a hang.
// Only the stage of the whole-pool requests is kept: nothing about a note (FE6).

export type Stage = 'pool' | 'history' | 'state' | 'verify' | 'terms';
export const STAGES: readonly Stage[] = ['pool', 'history', 'state', 'verify', 'terms'];

export const syncProgress = $state<{
    stage: Stage | null;
    source: 'indexer' | 'direct';
    /** History pages received from toncenter in this attempt. */
    page: number;
    /** When toncenter asked to slow down (429/5xx): the time of the next try, else 0. */
    retryAt: number;
}>({ stage: null, source: 'direct', page: 0, retryAt: 0 });

let active = 0;

export function stage(s: Stage, source?: 'indexer' | 'direct') {
    syncProgress.stage = s;
    if (source) syncProgress.source = source;
    syncProgress.page = 0;
    syncProgress.retryAt = 0;
}

/** Background syncs stop at their next request once this is set (the user left the Pool tab). */
export const backgroundSync = { stopped: false, abort: new AbortController() };

/** A sync the user waits for is running: background syncs hold their requests until it ends. */
export function foregroundActive(): boolean {
    return active > 0;
}

/** Runs one sync; the progress clears when the last running sync ends. */
export async function tracked<T>(run: () => Promise<T>): Promise<T> {
    active++;
    try {
        return await run();
    } finally {
        if (--active === 0) {
            syncProgress.stage = null;
            syncProgress.retryAt = 0;
        }
    }
}
