// The network the page works on (spec §1b): mainnet by default, testnet on request (Mode tab).
// Fixed for the page's lifetime: switching reloads the page, so nothing of one network (pools,
// synced lists, a loaded proving key, a wallet session) carries over to the other. Kept in
// localStorage and in the URL fragment (never sent to the server) for browsers without storage.
export type NetworkName = 'mainnet' | 'testnet';

const KEY = 'uroprotocol-network';

function initial(): NetworkName {
    const fromHash = /(?:^|[#&])network=(mainnet|testnet)(?:&|$)/.exec(location.hash)?.[1];
    if (fromHash === 'mainnet' || fromHash === 'testnet') return fromHash;
    try {
        const v = localStorage.getItem(KEY);
        if (v === 'mainnet' || v === 'testnet') return v;
    } catch {
        // No storage: the fragment or the default.
    }
    return 'mainnet';
}

export const NETWORK: NetworkName = initial();

/** Switches network: remembers it and reloads the page on it. */
export function setNetwork(n: NetworkName): void {
    if (n === NETWORK) return;
    try {
        localStorage.setItem(KEY, n);
    } catch {
        // No storage: the fragment carries it.
    }
    location.hash = `network=${n}`;
    location.reload();
}
