// Notes made on this page, kept in memory only for the life of the page (FE4: never in
// localStorage, sessionStorage, IndexedDB or a URL). A reload forgets them; the downloaded file
// is the copy that lasts.
import type { PoolChoice } from './config';

export interface SessionNote {
    note: string;
    choice: PoolChoice;
    createdAt: number;
    /** Set once the deposit was sent. */
    sent: boolean;
}

export const session = $state({ notes: [] as SessionNote[] });

export function forget(note: string): void {
    session.notes = session.notes.filter((n) => n.note !== note);
}
