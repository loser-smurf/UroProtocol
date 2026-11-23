// Reproducibility check (12.7): builds the committed HEAD in a fresh worktree at another path
// (clean npm ci, its own cargo target dir) and compares its SHA256SUMS with app/dist/SHA256SUMS
// from `npm run build:app` here. Any difference fails. Run on a clean tree.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../..', import.meta.url)).replace(/\/$/, '');
const sh = (cmd, args, cwd, extra = {}) =>
    execFileSync(cmd, args, { cwd, stdio: 'inherit', env: { ...process.env, ...extra } });

const dirty = execFileSync('git', ['status', '--porcelain', '--', ':!app/dist'], { cwd: repo }).toString().trim();
if (dirty) {
    console.error('the working tree has changes; commit them first (the check builds HEAD):\n' + dirty);
    process.exit(2);
}
const local = readFileSync(join(repo, 'app/dist/SHA256SUMS'), 'utf8');
const base = process.env.REPRO_DIR ?? tmpdir();
const work = join(mkdtempSync(join(base, 'uro-repro-')), 'checkout');
sh('git', ['worktree', 'add', '--detach', work, 'HEAD'], repo);
try {
    sh('npm', ['ci', '--ignore-scripts', '--no-audit', '--no-fund'], work);
    sh('node', ['app/scripts/build.mjs'], work);
    const other = readFileSync(join(work, 'app/dist/SHA256SUMS'), 'utf8');
    if (other !== local) {
        console.error('NOT REPRODUCIBLE. Here:\n' + local + '\nFresh checkout:\n' + other);
        process.exit(1);
    }
    console.log(`reproducible: ${local.trim().split('\n').length} files identical in ${work}`);
} finally {
    sh('git', ['worktree', 'remove', '--force', work], repo);
}
