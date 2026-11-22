import { readFileSync } from 'fs';
import { join } from 'path';
import { Cell } from '@ton/core';
import { runTolkCompiler } from '@ton/tolk-js';

const ROOT = join(__dirname, '..', '..');

/**
 * Compiles a Tolk entrypoint with @ton/tolk-js.
 *
 * Blueprint 0.47.x no longer compiles Tolk (see docs/open-questions.md), so tests
 * call the compiler directly. `entrypoint` is relative to the repository root.
 */
export async function compileTolk(entrypoint: string): Promise<{ code: Cell; tolkVersion: string }> {
    const result = await runTolkCompiler({
        entrypointFileName: entrypoint,
        fsReadCallback: (path) => readFileSync(join(ROOT, path), 'utf-8'),
    });
    if (result.status === 'error') {
        throw new Error(`Tolk compilation of ${entrypoint} failed:\n${result.message}`);
    }
    return { code: Cell.fromBase64(result.codeBoc64), tolkVersion: result.tolkVersion };
}

export function loadJson<T>(pathFromRoot: string): T {
    return JSON.parse(readFileSync(join(ROOT, pathFromRoot), 'utf-8')) as T;
}
