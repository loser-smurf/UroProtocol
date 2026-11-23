// Records every request of a page and its workers, and checks it against the allowlist
// (threat model FE1, FE4, FE6). Requests the CSP blocks never reach the network; they are
// counted as `securitypolicyviolation` events in the page.
import type { BrowserContext, Page, Request } from '@playwright/test';

export const ORIGIN = 'http://127.0.0.1:4173';
export const ALLOWED_HOSTS = new Set([
    '127.0.0.1:4173',
    'testnet.toncenter.com',
    'bridge.tonapi.io',
    'tonconnectbridge.mytonwallet.org',
    'connect.tonhubapi.com',
]);

export interface Recorded {
    url: string;
    host: string;
    body: string;
}

export function record(context: BrowserContext): Recorded[] {
    const seen: Recorded[] = [];
    const add = (r: Request) => {
        const u = new URL(r.url());
        if (u.protocol === 'data:' || u.protocol === 'blob:') return;
        seen.push({ url: r.url(), host: u.host, body: r.postData() ?? '' });
    };
    context.on('request', add);
    return seen;
}

/** Collects CSP violations reported in the page. */
export async function watchCsp(page: Page): Promise<void> {
    await page.addInitScript(() => {
        (window as unknown as { __csp: string[] }).__csp = [];
        document.addEventListener('securitypolicyviolation', (e) =>
            (window as unknown as { __csp: string[] }).__csp.push(`${e.violatedDirective} ${e.blockedURI}`),
        );
    });
}

export async function cspViolations(page: Page): Promise<string[]> {
    return page.evaluate(() => (window as unknown as { __csp: string[] }).__csp);
}

/** Every request went to an allowed host, and none carries a secret. */
export function expectClean(seen: Recorded[], secrets: string[]): string[] {
    const problems: string[] = [];
    for (const r of seen) {
        if (!ALLOWED_HOSTS.has(r.host)) problems.push(`foreign host: ${r.url}`);
        for (const s of secrets) {
            if (s && (r.url.includes(s) || r.body.includes(s))) problems.push(`secret in request: ${r.url}`);
        }
    }
    return problems;
}

/** Everything the page keeps in browser storage, as text. */
export async function storageDump(page: Page): Promise<string> {
    return page.evaluate(async () => {
        const dbs = (await indexedDB.databases?.()) ?? [];
        return JSON.stringify({
            local: { ...localStorage },
            session: { ...sessionStorage },
            idb: dbs.map((d) => d.name),
        });
    });
}

/** The secret part of a note string (its last field: nullifier || secret || checksum). */
export function noteSecret(note: string): string {
    return note.slice(note.lastIndexOf('-') + 1);
}
