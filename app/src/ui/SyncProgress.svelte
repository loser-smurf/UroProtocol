<script lang="ts">
    // "Step 2 of 5: downloading the pool history, page 3", and a countdown when toncenter asks
    // to slow down. A native <progress>: no inline styles under the CSP.
    import { onMount } from 'svelte';
    import { STAGES, syncProgress, type Stage } from '../lib/progress.svelte';
    import { t, type Key } from '../i18n/index.svelte';

    const TEXT: Record<Stage, Key> = {
        pool: 'sync.pool',
        history: 'sync.history',
        state: 'sync.state',
        verify: 'sync.verify',
        terms: 'sync.terms',
    };

    let now = $state(Date.now());
    onMount(() => {
        const tick = setInterval(() => (now = Date.now()), 250);
        return () => clearInterval(tick);
    });

    const step = $derived(syncProgress.stage ? STAGES.indexOf(syncProgress.stage) + 1 : 0);
    const wait = $derived(syncProgress.retryAt ? Math.max(1, Math.ceil((syncProgress.retryAt - now) / 1000)) : 0);

    function text(s: Stage): string {
        if (s === 'history' && syncProgress.source === 'indexer') return t('sync.historyIndexer');
        if (s === 'history' && syncProgress.page > 0) return t('sync.historyPage', { page: syncProgress.page + 1 });
        return t(TEXT[s]);
    }
</script>

{#if syncProgress.stage}
    <div class="sync" role="status" data-testid="sync-progress">
        <div class="head">
            <strong data-testid="sync-step">{t('sync.step', { n: step, total: STAGES.length })}</strong>
            <span>{text(syncProgress.stage)}</span>
        </div>
        <progress max={STAGES.length} value={step - 0.5}></progress>
        {#if wait > 0}<p class="muted small" data-testid="sync-wait">{t('sync.wait', { s: wait })}</p>{/if}
    </div>
{/if}

<style>
    .sync {
        display: grid;
        gap: 8px;
        margin: 0.75rem 0;
        padding: 12px 14px;
        border: 1px solid var(--line);
        border-radius: 14px;
        background: var(--accent-softer);
    }
    .head {
        display: flex;
        flex-wrap: wrap;
        gap: 4px 10px;
        align-items: baseline;
    }
    .head strong {
        color: var(--accent-ink);
        white-space: nowrap;
    }
    progress {
        width: 100%;
        height: 6px;
        border: 0;
        border-radius: 3px;
        appearance: none;
        background: var(--track);
        overflow: hidden;
    }
    progress::-webkit-progress-bar {
        background: var(--track);
    }
    progress::-webkit-progress-value {
        background: var(--accent);
        border-radius: 3px;
        transition: width 0.3s;
    }
    progress::-moz-progress-bar {
        background: var(--accent);
        border-radius: 3px;
    }
    .small {
        margin: 0;
        font-size: 0.85rem;
    }
</style>
