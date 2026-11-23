// Web client build (step 12). Reproducible: no timestamps, no inlined assets, fixed hashing.
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import { csp, parseRelayers } from './csp.config.ts';

declare const process: { env: Record<string, string | undefined> };
/** Optional indexer, fixed at build time (it is part of the CSP and so of the build hash). */
const INDEXER = process.env.VITE_INDEXER_URL ?? '';
/** Relayers offered by this build (they are in the CSP and the build hash). */
const RELAYERS = parseRelayers(process.env.VITE_RELAYERS ?? '');
for (const r of RELAYERS) {
    const u = new URL(r);
    if (u.protocol !== 'https:' && !['127.0.0.1', 'localhost'].includes(u.hostname) && !u.hostname.endsWith('.onion')) {
        throw new Error(`relayer ${r}: https only (or http to this machine or a .onion address)`);
    }
}
/** Where the app is served: wallets fetch the TON Connect manifest from there. */
const APP_URL = (process.env.APP_URL ?? 'http://127.0.0.1:4173').replace(/\/$/, '');

export default defineConfig({
    root: fileURLToPath(new URL('.', import.meta.url)),
    base: './',
    publicDir: 'public',
    plugins: [
        svelte(),
        {
            // The CSP lives in index.html as a <meta> (static hosting); the local server also sends
            // it as a header with frame-ancestors (threat model FE2, FE10).
            name: 'uro-csp',
            transformIndexHtml(html) {
                return html.replace('%CSP%', csp(INDEXER, false, RELAYERS));
            },
        },
        {
            // TON Connect manifest (12.2), from APP_URL so it is part of the reproducible build.
            name: 'uro-tonconnect-manifest',
            generateBundle() {
                const manifest = { url: APP_URL, name: 'UroProtocol (testnet)', iconUrl: `${APP_URL}/icon.png` };
                this.emitFile({
                    type: 'asset',
                    fileName: 'tonconnect-manifest.json',
                    source: `${JSON.stringify(manifest, null, 4)}\n`,
                });
            },
        },
    ],
    build: {
        outDir: 'dist',
        emptyOutDir: true,
        target: 'es2022',
        // Never inline assets as data: URIs (WASM and the proving key are separate files).
        assetsInlineLimit: 0,
        // No inline polyfill script: the CSP allows scripts from 'self' only.
        modulePreload: { polyfill: false },
        sourcemap: false,
        reportCompressedSize: false,
    },
    worker: { format: 'es' },
    define: { __INDEXER__: JSON.stringify(INDEXER), __RELAYERS__: JSON.stringify(RELAYERS) },
    server: { fs: { allow: ['..'] } },
});
