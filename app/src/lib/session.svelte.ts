// Notes of this browser: in memory for the page, and an encrypted copy in IndexedDB that survives
// a reload (vault.ts, threat model FE4, FE14-FE17). The downloaded file stays the copy that lasts:
// clearing site data, a private window or another address of the app loses the browser copy.
import type { PoolChoice } from './config';
import { choiceOf } from './pickNote';
import * as vault from './vault';

export interface SessionNote {
    note: string;
    choice: PoolChoice;
    createdAt: number;
    /** Set once the deposit was sent. */
    sent: boolean;
    /** Its encrypted record in this browser, set only once it was stored and read back. */
    vaultId: string | null;
}

export const session = $state({
    notes: [] as SessionNote[],
    /** Whether the browser copy works here (false in some private windows). */
    stored: true,
    /** Stored records that did not decrypt or are for a pool this client does not accept. */
    unreadable: 0,
    loaded: false,
});

/** Reads the browser copy once per page. Never throws: without storage the page works as before. */
export async function loadSaved(): Promise<void> {
    if (session.loaded) return;
    session.loaded = true;
    try {
        const { notes, unreadable } = await vault.loadNotes();
        let bad = unreadable;
        const restored: SessionNote[] = [];
        for (const v of notes) {
            try {
                const { choice } = await choiceOf(v.note);
                if (choice.denomination !== v.denomination) throw new Error('pool mismatch');
                restored.push({ note: v.note, choice, createdAt: v.createdAt, sent: v.sent, vaultId: v.id });
            } catch {
                bad += 1;
            }
        }
        const known = new Set(session.notes.map((n) => n.note));
        session.notes = [...restored.filter((n) => !known.has(n.note)), ...session.notes];
        session.unreadable = bad;
    } catch {
        session.stored = false;
    }
}

/** A new note: kept in memory and, encrypted, in this browser. `vaultId` is set only if the
 * stored copy was read back and decrypted to the same note: only then may a deposit go ahead
 * without the file (owner's decision 2026-11-24, FE16). */
export async function addNote(note: string, choice: PoolChoice): Promise<SessionNote> {
    const n: SessionNote = { note, choice, createdAt: Date.now(), sent: false, vaultId: null };
    try {
        const id = await vault.saveNote(note, choice.denomination, n.createdAt);
        if (await vault.readBack(id, note)) {
            n.vaultId = id;
            void vault.askToPersist();
        } else {
            session.stored = false;
        }
    } catch {
        session.stored = false;
    }
    session.notes = [...session.notes, n];
    return n;
}

export async function markNoteSent(n: SessionNote): Promise<void> {
    n.sent = true;
    session.notes = [...session.notes];
    if (!n.vaultId) return;
    try {
        await vault.markSent({
            id: n.vaultId,
            note: n.note,
            denomination: n.choice.denomination,
            createdAt: n.createdAt,
            sent: true,
        });
    } catch {
        session.stored = false;
    }
}

/** Forgets a note here and in the browser copy (after a withdrawal, or on the user's request). */
export async function forget(note: string): Promise<void> {
    const gone = session.notes.filter((n) => n.note === note);
    session.notes = session.notes.filter((n) => n.note !== note);
    for (const n of gone) {
        if (n.vaultId) await vault.removeNote(n.vaultId).catch(() => (session.stored = false));
    }
}

/** Forgets every note of this browser (memory and storage). */
export async function forgetAll(): Promise<void> {
    session.notes = [];
    session.unreadable = 0;
    await vault.removeAll().catch(() => (session.stored = false));
}
