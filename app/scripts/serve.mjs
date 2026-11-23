// Serves app/dist only (never the repository) with the security headers a <meta> CSP cannot
// carry: frame-ancestors, nosniff, no-referrer (threat model FE2, FE10).
// Usage: node app/scripts/serve.mjs [port] [host]
import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../dist/', import.meta.url));
const port = Number(process.argv[2] ?? 4173);
const host = process.argv[3] ?? '127.0.0.1';

const html = await readFile(join(root, 'index.html'), 'utf8');
const meta = /http-equiv="Content-Security-Policy" content="([^"]+)"/.exec(html);
if (!meta) throw new Error('index.html has no CSP');
const csp = `${meta[1]}; frame-ancestors 'none'`;

const TYPES = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.json': 'application/json',
    '.wasm': 'application/wasm',
    '.bin': 'application/octet-stream',
    '.png': 'image/png',
    '.txt': 'text/plain; charset=utf-8',
};

createServer(async (req, res) => {
    const headers = {
        'Content-Security-Policy': csp,
        'X-Content-Type-Options': 'nosniff',
        'Referrer-Policy': 'no-referrer',
        'Cross-Origin-Opener-Policy': 'same-origin',
        'Cache-Control': 'no-cache',
    };
    try {
        if (req.method !== 'GET' && req.method !== 'HEAD') throw Object.assign(new Error(), { code: 405 });
        const path = decodeURIComponent(new URL(req.url ?? '/', 'http://x').pathname);
        const file = normalize(join(root, path === '/' ? 'index.html' : path));
        if (!file.startsWith(root) || file.includes(`${sep}.`)) throw Object.assign(new Error(), { code: 404 });
        if (!(await stat(file)).isFile()) throw Object.assign(new Error(), { code: 404 });
        const body = await readFile(file);
        res.writeHead(200, {
            ...headers,
            'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream',
            'Content-Length': body.length,
        });
        res.end(req.method === 'HEAD' ? undefined : body);
    } catch (e) {
        const code = e?.code === 405 ? 405 : 404;
        res.writeHead(code, { ...headers, 'Content-Type': 'text/plain' });
        res.end(code === 405 ? 'method not allowed' : 'not found');
    }
    // No access log: nothing about requests is written (same rule as the indexer, IX7).
}).listen(port, host, () => process.stderr.write(`serving app/dist on http://${host}:${port}\n`));
