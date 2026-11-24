// Developer mode: every screen shows its technical details (pool address, root, leaf numbers,
// data source, relayer address). Off by default; kept in localStorage only while on.
const KEY = 'uroprotocol-dev';

function initial(): boolean {
    try {
        return localStorage.getItem(KEY) === '1';
    } catch {
        return false;
    }
}

export const devMode = $state({ on: initial() });

export function setDevMode(on: boolean): void {
    devMode.on = on;
    try {
        if (on) localStorage.setItem(KEY, '1');
        else localStorage.removeItem(KEY);
    } catch {
        // No storage: the choice lasts until the page is closed.
    }
}
