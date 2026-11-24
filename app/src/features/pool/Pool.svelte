<script lang="ts">
    // The Pool tab: deposit, withdraw and check a note, chosen with a segmented switch (UroIndex
    // .trade-mode). Switching keeps nothing secret anywhere but in the session.
    import { onMount } from 'svelte';
    import { t } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import { POOLS } from '../../lib/config';
    import { prefetchPools, stopPrefetch } from '../../lib/sync';
    import type { SessionNote } from '../../lib/session.svelte';
    import { ACTIONS, type Nav } from './actions';

    let action = $state(ACTIONS[0]!.id);
    let selectedNote: SessionNote | null = $state(null);
    // Developer-only actions (Check a note) leave the switch in the user view.
    const shown = $derived(ACTIONS.filter((a) => !a.dev || devMode.on));
    const Screen = $derived((shown.find((a) => a.id === action) ?? shown[0]!).component);

    const nav: Nav = {
        get initialNote() {
            return selectedNote;
        },
        toWithdraw(note) {
            selectedNote = note;
            action = 'withdraw';
        },
    };

    // The other pools sync in the background after the one on screen (FE18).
    onMount(() => {
        void prefetchPools(POOLS);
        return stopPrefetch;
    });

    function pick(id: string) {
        selectedNote = null;
        action = id;
    }
</script>

<div class="segmented actions" role="group" aria-label={t('pool.actions')}>
    {#each shown as a (a.id)}
        <button aria-pressed={action === a.id} onclick={() => pick(a.id)} data-testid={`tab-${a.id}`}>
                {t(a.label)}
        </button>
    {/each}
</div>
{#key action}
    <Screen {nav} />
{/key}

<style>
    .actions {
        margin-top: 0.25rem;
        flex-wrap: nowrap;
    }
    .actions button {
        flex: 1 1 0;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        min-width: 0;
        padding: 0.75rem 0.5rem;
        font-size: 1rem;
    }
    @media (max-width: 560px) {
        .actions button {
            padding: 0.7rem 0.35rem;
            font-size: 0.88rem;
            line-height: 1.2;
            text-align: center;
        }
    }
</style>
