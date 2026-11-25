// The only places the web client may talk to (threat model FE1). Changing this list is a
// security change: update docs/spec.md §27 and the Playwright allowlist test with it.
/** toncenter of each network; the page uses the one of the selected network (spec §1b). */
export const TONCENTER_MAINNET = 'https://toncenter.com';
export const TONCENTER_TESTNET = 'https://testnet.toncenter.com';
/** TON Connect bridges of the wallets in public/wallets.json (FE7). */
export const BRIDGES = [
    'https://bridge.tonapi.io',
    'https://tonconnectbridge.mytonwallet.org',
    'https://connect.tonhubapi.com',
];
/** Relayers (step 13) from VITE_RELAYERS: comma-separated URLs, fixed at build time. */
export function parseRelayers(list: string): string[] {
    return list
        .split(',')
        .map((s) => s.trim().replace(/\/$/, ''))
        .filter(Boolean);
}

/** Sources for connect-src: the optional indexer (step 11) and relayers, fixed at build time. */
export function connectSources(indexer: string, relayers: string[] = []): string[] {
    const origins = [...(indexer ? [indexer] : []), ...relayers].map((u) => new URL(u).origin);
    return ["'self'", TONCENTER_MAINNET, TONCENTER_TESTNET, ...BRIDGES, ...origins];
}

/** The policy. `header` adds what only an HTTP header can carry (frame-ancestors). */
export function csp(indexer: string, header: boolean, relayers: string[] = []): string {
    const rules = [
        "default-src 'none'",
        "script-src 'self' 'wasm-unsafe-eval'",
        "worker-src 'self'",
        `connect-src ${connectSources(indexer, relayers).join(' ')}`,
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
