// Reproducible build of the web client (12.7): the same commit gives the same bytes, whoever
// builds it and wherever the checkout lives. Writes app/dist and app/dist/SHA256SUMS, and prints
// the build hash (SHA-256 of SHA256SUMS). Inputs that affect the hash: the commit, Cargo.lock,
// package-lock.json, rust-toolchain.toml, wasm-pack, and VITE_INDEXER_URL / APP_URL.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const repo = fileURLToPath(new URL('../..', import.meta.url)).replace(/\/$/, '');
const app = join(repo, 'app');
const dist = join(app, 'dist');

// 1. The prover as WASM. Absolute paths (the checkout, ~/.cargo, ~/.rustup) are mapped to
//    fixed names so they do not end up in the binary; its own target dir keeps the flags apart.
const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
const rustupHome = process.env.RUSTUP_HOME ?? join(homedir(), '.rustup');
const rustflags = [
    `--remap-path-prefix=${repo}=/uro`,
    `--remap-path-prefix=${cargoHome}=/cargo`,
    `--remap-path-prefix=${rustupHome}=/rustup`,
].join(' ');
execFileSync(
    'wasm-pack',
    ['build', 'crates/prover', '--release', '--target', 'web', '--out-dir', 'pkg-web', '--no-pack'],
    {
        cwd: repo,
        stdio: 'inherit',
        env: {
            ...process.env,
            RUSTFLAGS: rustflags,
            CARGO_TARGET_DIR: join(repo, 'target', 'app-wasm'),
            SOURCE_DATE_EPOCH: '0',
        },
    },
);

// 2. The page.
await build({ configFile: join(app, 'vite.config.ts'), logLevel: 'warn' });

// 3. Hashes of every file, sorted, with paths relative to dist.
function files(dir) {
    return readdirSync(dir)
        .sort()
        .flatMap((name) => {
            const p = join(dir, name);
            return statSync(p).isDirectory() ? files(p) : [p];
        });
}
const lines = files(dist)
    .filter((p) => !p.endsWith('SHA256SUMS'))
    .map(
        (p) =>
            `${createHash('sha256').update(readFileSync(p)).digest('hex')}  ${relative(dist, p).split(sep).join('/')}`,
    );
const sums = `${lines.join('\n')}\n`;
writeFileSync(join(dist, 'SHA256SUMS'), sums);
console.log(sums.trimEnd());
console.log(`build hash: ${createHash('sha256').update(sums).digest('hex')}`);
