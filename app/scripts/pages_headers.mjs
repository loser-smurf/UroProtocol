// Writes app/dist/_headers for Cloudflare Pages: the same headers app/scripts/serve.mjs sends
// (threat model FE2, FE10), so a static host gets frame-ancestors, nosniff and no-referrer too.
// Run after `npm run build:app`. The file is host configuration, not part of the app: it is not
// listed in SHA256SUMS and does not change the build hash.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../dist/', import.meta.url));
const html = readFileSync(join(dist, 'index.html'), 'utf8');
const meta = /http-equiv="Content-Security-Policy" content="([^"]+)"/.exec(html);
if (!meta) throw new Error('index.html has no CSP');
const csp = `${meta[1]}; frame-ancestors 'none'`;
if (csp.includes('\n') || csp.length > 1900) throw new Error('CSP does not fit one _headers line');

const headers = [
    '/*',
    `  Content-Security-Policy: ${csp}`,
    '  X-Content-Type-Options: nosniff',
    '  Referrer-Policy: no-referrer',
    '  Cross-Origin-Opener-Policy: same-origin',
    '  Cache-Control: no-cache',
    '',
].join('\n');
writeFileSync(join(dist, '_headers'), headers);
console.log('app/dist/_headers written');
