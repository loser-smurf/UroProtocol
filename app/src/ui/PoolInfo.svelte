<script lang="ts">
    // Pool facts from the checked sync: the time and a refresh button; in developer mode every
    // detail (12.3 "anonymity set", and the details for a test run).
    import { EXPLORER } from '../lib/config';
    import { t } from '../i18n/index.svelte';
    import type { Synced } from '../lib/sync';
    import { coins } from './format';
    import { devMode } from '../lib/devmode.svelte';

    let { synced, syncedAt, onRefresh, busy }: { synced: Synced; syncedAt: number; onRefresh: () => void; busy: boolean } =
        $props();
</script>

{#if devMode.on}
<div class="info" data-testid="pool-info">
    <div><span class="muted">{t('pool.pool')}</span> <span class="mono">{synced.poolFriendly}</span></div>
    <div class="grid">
        <div><span class="muted">{t('pool.denomination')}</span><br /><strong>{coins(synced.denomination)}</strong></div>
        <div>
            <span class="muted">{t('pool.depositNow')}</span><br />{coins(synced.depositValue)}
            <span class="muted small">({t('pool.depositNowNote')})</span>
        </div>
        <div><span class="muted">{t('pool.relayerFee')}</span><br />{coins(synced.relayerFee)}</div>
        <div>
            <span class="muted">{t('pool.deposits')}</span><br /><strong data-testid="pool-deposits"
                >{synced.checked.deposits}</strong
            >
        </div>
        <div><span class="muted">{t('pool.withdrawn')}</span><br />{synced.checked.withdrawn}</div>
        <div>
            <span class="muted">{t('pool.inserted')}</span><br />{synced.checked.completed}
            {synced.checked.complete ? '' : t('pool.oneInProgress')}
        </div>
        <div>
            <span class="muted">{t('pool.data')}</span><br />{synced.source === 'indexer'
                ? t('pool.dataIndexer')
                : t('pool.dataDirect')}
        </div>
    </div>
    <div class="muted small">
        {t('pool.root')} <span class="mono">{synced.checked.root.slice(0, 18)}…</span>
        {t('pool.matches', { time: new Date(syncedAt).toLocaleTimeString() })}
        {#if synced.indexerProblem}· {t('pool.indexerNotUsed', { reason: synced.indexerProblem })}{/if}
    </div>
    <div class="row">
        <button onclick={onRefresh} disabled={busy} data-testid="refresh">{busy ? t('pool.syncing') : t('pool.refresh')}</button>
        <a href={`${EXPLORER}/${synced.poolFriendly}`} target="_blank" rel="noreferrer noopener">{t('pool.explorer')}</a>
    </div>
</div>
{:else}
    <div class="row compact" data-testid="pool-info">
        <span class="muted small">{t('pool.updated', { time: new Date(syncedAt).toLocaleTimeString() })}</span>
        <button onclick={onRefresh} disabled={busy} data-testid="refresh">{busy ? t('pool.syncing') : t('pool.refresh')}</button>
    </div>
{/if}

<style>
    .info {
        text-align: left;
        border: 1px solid var(--line);
        border-radius: 16px;
        background: #faf7ff;
        padding: 14px 16px;
        margin: 0.75rem 0;
    }
    .info strong {
        font-variant-numeric: tabular-nums;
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
    .compact {
        justify-content: center;
        gap: 12px;
        margin: 0.75rem 0;
    }
</style>
