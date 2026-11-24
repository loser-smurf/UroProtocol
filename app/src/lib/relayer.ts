// Relayers (13.5): their published terms, checked against the pool, and the submission. Only
// relayers fixed at build time are reachable (CSP, FE1); the CLI accepts any by hand.
import { prover } from './prover';

export interface Terms {
    url: string;
    relayer: string;
    relayerFriendly: string;
    fee: string;
}

const FETCH: RequestInit = { credentials: 'omit', referrerPolicy: 'no-referrer', cache: 'no-store', redirect: 'error' };

/** `GET /v1/info`, accepted only for this pool on testnet with exactly the pool's relayer fee at
 * today's prices (the withdraw minimum + 15 %, the same for every pool, spec §30): a relayer asking more
 * is refused, not shown. */
export async function terms(url: string, poolRaw: string, relayerFee: string): Promise<Terms> {
    const resp = await fetch(`${url}/v1/info`, { ...FETCH, signal: AbortSignal.timeout(12_000) });
    if (!resp.ok) throw new Error(`relayer answered HTTP ${resp.status}`);
    const v = (await resp.json()) as Record<string, unknown>;
    if (v.network !== 'testnet') throw new Error('not a testnet relayer');
    if (
        typeof v.pool !== 'string' ||
        typeof v.relayer !== 'string' ||
        typeof v.fee !== 'string' ||
        !/^\d+$/.test(v.fee)
    ) {
        throw new Error('the relayer published malformed terms');
    }
    const pool = await prover.json<{ raw: string }>('addressInfo', [v.pool]);
    if (pool.raw !== poolRaw) throw new Error('this relayer serves another pool');
    if (v.fee !== relayerFee) {
        throw new Error(
            "the relayer's fee is not this pool's relayer fee at today's prices (if prices just moved, try again)",
        );
    }
    const rel = await prover.json<{ raw: string; nonBounceable: string }>('addressInfo', [v.relayer]);
    return { url, relayer: rel.raw, relayerFriendly: rel.nonBounceable, fee: v.fee };
}

/** Hands a finished withdraw body to the relayer. Resolves once it accepted and sent it. */
export async function submit(url: string, body: string): Promise<void> {
    const resp = await fetch(`${url}/v1/withdraw`, {
        ...FETCH,
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ body }),
        signal: AbortSignal.timeout(300_000),
    });
    if (resp.status === 202) return;
    const reason = ((await resp.json().catch(() => null)) as { error?: string } | null)?.error ?? 'no reason given';
    throw new Error(`the relayer refused (HTTP ${resp.status}): ${reason}`);
}
