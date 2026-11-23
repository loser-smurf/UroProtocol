// The only places the web client may talk to (threat model FE1). Changing this list is a
// security change: update docs/spec.md §27 and the Playwright allowlist test with it.
export const TONCENTER = 'https://testnet.toncenter.com';
/** TON Connect bridges of the wallets in public/wallets.json (FE7). */
export const BRIDGES = [
    'https://bridge.tonapi.io',
    'https://tonconnectbridge.mytonwallet.org',
    'https://connect.tonhubapi.com',
];
/** Sources for connect-src. `indexer`: optional indexer URL (step 11), fixed at build time. */
export function connectSources(indexer: string): string[] {
    return ["'self'", TONCENTER, ...BRIDGES, ...(indexer ? [new URL(indexer).origin] : [])];
}

/** The policy. `header` adds what only an HTTP header can carry (frame-ancestors). */
export function csp(indexer: string, header: boolean): string {
    const rules = [
        "default-src 'none'",
        "script-src 'self' 'wasm-unsafe-eval'",
        "worker-src 'self'",
        `connect-src ${connectSources(indexer).join(' ')}`,
        "img-src 'self'",
        "style-src 'self'",
        "font-src 'none'",
        "manifest-src 'self'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'none'",
    ];
    if (header) rules.push("frame-ancestors 'none'");
    return rules.join('; ');
}
