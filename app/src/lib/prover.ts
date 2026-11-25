// The page's side of the Worker: one request, one reply (plus progress for proofs).
import type { Progress, Reply, Request } from './worker';
import { NETWORK } from './network';

export class Prover {
    private worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
    private next = 1;
    private pending = new Map<
        number,
        { resolve: (v: string) => void; reject: (e: Error) => void; onProgress?: (p: Progress) => void }
    >();

    constructor() {
        this.worker.onmessage = (e: MessageEvent<Reply>) => {
            const r = e.data;
            const p = this.pending.get(r.id);
            if (!p) return;
            if (r.progress) {
                p.onProgress?.(r.progress);
                return;
            }
            this.pending.delete(r.id);
            if (r.error !== undefined) p.reject(new Error(r.error));
            else p.resolve(r.ok ?? '');
        };
    }

    call(method: string, args: unknown[], onProgress?: (p: Progress) => void): Promise<string> {
        const id = this.next++;
        return new Promise((resolve, reject) => {
            this.pending.set(id, { resolve, reject, onProgress });
            this.worker.postMessage({ id, method, args, network: NETWORK } satisfies Request);
        });
    }

    async json<T>(method: string, args: unknown[], onProgress?: (p: Progress) => void): Promise<T> {
        return JSON.parse(await this.call(method, args, onProgress)) as T;
    }
}

export const prover = new Prover();
