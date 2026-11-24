// Notes kept in this browser, encrypted (owner's decision 2026-11-24, threat model FE4, FE14-FE17).
//
// - One AES-GCM 256 key per origin, made here with `extractable: false`: page scripts can use it
//   but never read its bytes. It sits in the same IndexedDB as the notes, so this protects a copied
//   storage folder or a stray backup, not a person or program that runs this browser profile.
// - Each record is `{ id, iv, data }`: a random id, a fresh 96-bit IV, and the ciphertext of
//   `{ note, denomination, createdAt, sent }`. Nothing else is stored in the clear, not even the
//   pool. The id is bound as additional data, so records cannot be swapped.
// - The note file stays the copy that lasts: clearing site data or another origin loses this one.
// - A withdrawn note is deleted (a kept note links its deposit to its withdrawal).

const DB_NAME = 'uroprotocol-vault';
const DB_VERSION = 1;
const KEYS = 'keys';
const NOTES = 'notes';
const KEY_ID = 'main';
const AAD_PREFIX = 'uroprotocol-note-v1:';

export interface VaultNote {
    id: string;
    note: string;
    denomination: string;
    createdAt: number;
    sent: boolean;
}

interface StoredRecord {
    id: string;
    iv: Uint8Array<ArrayBuffer>;
    data: ArrayBuffer;
}

interface Payload {
    note: string;
    denomination: string;
    createdAt: number;
    sent: boolean;
}

let dbPromise: Promise<IDBDatabase> | null = null;
let keyPromise: Promise<CryptoKey> | null = null;

function request<T>(r: IDBRequest<T>): Promise<T> {
    return new Promise((resolve, reject) => {
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(new Error('browser storage error'));
    });
}

function done(tx: IDBTransaction): Promise<void> {
    return new Promise((resolve, reject) => {
        tx.oncomplete = () => resolve();
        tx.onerror = () => reject(new Error('browser storage error'));
        tx.onabort = () => reject(new Error('browser storage error'));
    });
}

function open(): Promise<IDBDatabase> {
    dbPromise ??= new Promise((resolve, reject) => {
        if (typeof indexedDB === 'undefined') {
            reject(new Error('this browser has no storage for notes'));
            return;
        }
        const r = indexedDB.open(DB_NAME, DB_VERSION);
        r.onupgradeneeded = () => {
            const db = r.result;
            if (!db.objectStoreNames.contains(KEYS)) db.createObjectStore(KEYS);
            if (!db.objectStoreNames.contains(NOTES)) db.createObjectStore(NOTES, { keyPath: 'id' });
        };
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(new Error('browser storage is not available (private window?)'));
    });
    dbPromise.catch(() => (dbPromise = null));
    return dbPromise;
}

/** The origin's key: read, or made once. Two tabs racing keep the first one written. */
function key(): Promise<CryptoKey> {
    keyPromise ??= (async () => {
        const db = await open();
        const existing = await request<CryptoKey | undefined>(db.transaction(KEYS).objectStore(KEYS).get(KEY_ID));
        if (existing) return existing;
        const fresh = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
        const tx = db.transaction(KEYS, 'readwrite');
        const store = tx.objectStore(KEYS);
        let chosen = fresh;
        const get = store.get(KEY_ID);
        get.onsuccess = () => {
            if (get.result) chosen = get.result as CryptoKey;
            else store.put(fresh, KEY_ID);
        };
        await done(tx);
        return chosen;
    })();
    keyPromise.catch(() => (keyPromise = null));
    return keyPromise;
}

function aad(id: string): Uint8Array<ArrayBuffer> {
    return new TextEncoder().encode(AAD_PREFIX + id);
}

async function encrypt(id: string, p: Payload): Promise<StoredRecord> {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const plain = new TextEncoder().encode(JSON.stringify(p));
    const data = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: aad(id) }, await key(), plain);
    plain.fill(0);
    return { id, iv, data };
}

async function decrypt(r: StoredRecord): Promise<VaultNote> {
    const plain = await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: r.iv, additionalData: aad(r.id) },
        await key(),
        r.data,
    );
    const p = JSON.parse(new TextDecoder().decode(plain)) as Partial<Payload>;
    if (
        typeof p.note !== 'string' ||
        typeof p.denomination !== 'string' ||
        typeof p.createdAt !== 'number' ||
        typeof p.sent !== 'boolean'
    ) {
        throw new Error('malformed record');
    }
    return { id: r.id, note: p.note, denomination: p.denomination, createdAt: p.createdAt, sent: p.sent };
}

async function put(record: StoredRecord): Promise<void> {
    const tx = (await open()).transaction(NOTES, 'readwrite');
    tx.objectStore(NOTES).put(record);
    await done(tx);
}

/** Asks the browser not to evict this origin's storage under pressure (it may say no). */
export async function askToPersist(): Promise<boolean> {
    try {
        return (await navigator.storage?.persist?.()) ?? false;
    } catch {
        return false;
    }
}

/** Stores a new note, encrypted; returns its record id. */
export async function saveNote(note: string, denomination: string, createdAt: number): Promise<string> {
    const id = crypto.randomUUID();
    await put(await encrypt(id, { note, denomination, createdAt, sent: false }));
    return id;
}

/** Reads a record back and decrypts it: true only if it holds exactly `note`. */
export async function readBack(id: string, note: string): Promise<boolean> {
    try {
        const db = await open();
        const r = await request<StoredRecord | undefined>(db.transaction(NOTES).objectStore(NOTES).get(id));
        return r !== undefined && (await decrypt(r)).note === note;
    } catch {
        return false;
    }
}

/** Marks a stored note as sent to the pool. */
export async function markSent(v: VaultNote): Promise<void> {
    await put(await encrypt(v.id, { note: v.note, denomination: v.denomination, createdAt: v.createdAt, sent: true }));
}

/** Every stored note that decrypts and parses; `unreadable` counts the rest (kept, not shown). */
export async function loadNotes(): Promise<{ notes: VaultNote[]; unreadable: number }> {
    const db = await open();
    const records = await request<StoredRecord[]>(db.transaction(NOTES).objectStore(NOTES).getAll());
    const notes: VaultNote[] = [];
    let unreadable = 0;
    for (const r of records) {
        try {
            notes.push(await decrypt(r));
        } catch {
            unreadable += 1;
        }
    }
    notes.sort((a, b) => a.createdAt - b.createdAt);
    return { notes, unreadable };
}

/** Deletes one stored note. */
export async function removeNote(id: string): Promise<void> {
    const tx = (await open()).transaction(NOTES, 'readwrite');
    tx.objectStore(NOTES).delete(id);
    await done(tx);
}

/** Deletes every stored note (the key stays: it is useless without them). */
export async function removeAll(): Promise<void> {
    const tx = (await open()).transaction(NOTES, 'readwrite');
    tx.objectStore(NOTES).clear();
    await done(tx);
}
