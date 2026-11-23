<script lang="ts">
    // Pool facts from the checked sync (12.3 "anonymity set", plus the details for a test run).
    import { EXPLORER } from './config';
    import { tonAmount } from './notefile';
    import type { Synced } from './sync';

    let { synced, syncedAt, onRefresh, busy }: { synced: Synced; syncedAt: number; onRefresh: () => void; busy: boolean } =
        $props();
</script>

<div class="info" data-testid="pool-info">
    <div><span class="muted">Pool</span> <span class="mono">{synced.poolFriendly}</span></div>
    <div class="grid">
        <div><span class="muted">Denomination</span><br /><strong>{tonAmount(synced.denomination)} TON</strong></div>
        <div>
            <span class="muted">Deposit now</span><br />{tonAmount(synced.depositValue)} TON (gas at today's prices; unspent part refunded)
        </div>
        <div><span class="muted">Relayer fee</span><br />{tonAmount(synced.relayerFee)} TON</div>
        <div><span class="muted">Deposits</span><br /><strong data-testid="pool-deposits">{synced.checked.deposits}</strong></div>
        <div><span class="muted">Withdrawn</span><br />{synced.checked.withdrawn}</div>
        <div><span class="muted">Inserted</span><br />{synced.checked.completed}{synced.checked.complete ? '' : ' (one in progress)'}</div>
        <div>
            <span class="muted">Data</span><br />{synced.source === 'indexer' ? 'indexer, checked' : 'full history (toncenter)'}
        </div>
    </div>
    <div class="muted small">
        Root <span class="mono">{synced.checked.root.slice(0, 18)}…</span> matches the pool · synced
        {new Date(syncedAt).toLocaleTimeString()}
        {#if synced.indexerProblem}· indexer not used: {synced.indexerProblem}{/if}
    </div>
    <div class="row">
        <button onclick={onRefresh} disabled={busy} data-testid="refresh">{busy ? 'Syncing…' : 'Refresh'}</button>
        <a href={`${EXPLORER}/${synced.poolFriendly}`} target="_blank" rel="noreferrer noopener">Pool in the explorer</a>
    </div>
</div>

<style>
    .info {
        border: 1px solid var(--line);
        border-radius: 8px;
        padding: 0.75rem;
        margin: 0.75rem 0;
    }
    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
        gap: 0.5rem;
        margin: 0.5rem 0;
    }
    .small {
        font-size: 0.85rem;
    }
</style>
