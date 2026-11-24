<script lang="ts">
    // The Pool tab: deposit, withdraw and check a note, chosen with a segmented switch (UroIndex
    // .trade-mode). Switching keeps nothing secret anywhere but in the session.
    import { t } from '../../i18n/index.svelte';
    import type { SessionNote } from '../../lib/session.svelte';
    import { ACTIONS, type Nav } from './actions';

    let action = $state(ACTIONS[0]!.id);
    let selectedNote: SessionNote | null = $state(null);
    const Screen = $derived(ACTIONS.find((a) => a.id === action)!.component);

    const nav: Nav = {
        get initialNote() {
            return selectedNote;
        },
        toWithdraw(note) {
            selectedNote = note;
            action = 'withdraw';
        },
    };

    function pick(id: string) {
        selectedNote = null;
        action = id;
    }
</script>

<div class="segmented actions" role="group" aria-label={t('pool.actions')}>
    {#each ACTIONS as a (a.id)}
        <button aria-pressed={action === a.id} onclick={() => pick(a.id)} data-testid={`tab-${a.id}`}>
            <span class="icon" aria-hidden="true">{a.icon}</span><span>{t(a.label)}</span>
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
        gap: 0.45rem;
        min-width: 0;
        padding: 0.75rem 0.5rem;
        font-size: 1rem;
    }
    @media (max-width: 560px) {
        .actions button {
            flex-direction: column;
            gap: 0.15rem;
            font-size: 0.85rem;
            line-height: 1.2;
            text-align: center;
        }
        .icon {
            font-size: 1.15rem;
        }
    }
</style>
