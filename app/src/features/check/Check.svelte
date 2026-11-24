<script lang="ts">
    // 12.5: is a note deposited, still inserting, spent? From the full pool lists only.
    import { pickNote } from '../../lib/pickNote';
    import type { Nav } from '../pool/actions';
    import { t } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import FilePick from '../../ui/FilePick.svelte';
    import SyncProgress from '../../ui/SyncProgress.svelte';
    import { noteStatus, syncPool, type NoteStatus } from '../../lib/sync';

    // Every action gets `nav` (pool/actions.ts); this one does not need it.
    let { nav: _nav }: { nav: Nav } = $props();

    let status: NoteStatus | null = $state(null);
    let busy = $state(false);
    let error = $state('');

    async function onFile(e: Event) {
        const input = e.currentTarget as HTMLInputElement;
        const file = input.files?.[0];
        if (!file) return;
        busy = true;
        error = '';
        status = null;
        try {
            const { note, choice } = await pickNote(file);
            const synced = await syncPool(choice);
            status = (await noteStatus(note, choice, synced)).status;
        } catch (err) {
            error = err instanceof Error ? err.message : String(err);
        } finally {
            busy = false;
            input.value = '';
        }
    }
</script>

<section class="card check">
    <h2>{t('check.title')}</h2>
    <p class="muted">{t('check.intro')}</p>
    <FilePick onchange={onFile} testid="check-file" />
    {#if busy}<SyncProgress />{/if}
    {#if error}<p class="error" data-testid="check-error">{error}</p>{/if}
    {#if status}
        <div data-testid="check-result">
            {#if !status.deposited}
                <p data-testid="status-deposited">{t('check.notDeposited')}</p>
            {:else}
                <p data-testid="status-deposited">{devMode.on ? t('check.deposited', { leaf: status.leaf ?? '' }) : t('check.depositedSimple')}</p>
                {#if status.copies > 1}<p class="warn">{t('check.copies', { n: status.copies })}</p>{/if}
                {#if status.pending}<p class="warn" data-testid="status-pending">{t('check.pending')}</p>{/if}
            {/if}
            <p data-testid="status-spent">{status.spent ? t('check.spent') : t('check.notSpent')}</p>
            <p class="muted">{t('check.set', { deposits: status.anonymitySet, withdrawn: status.withdrawn })}</p>
        </div>
    {/if}
</section>

<style>
    .check {
        text-align: center;
    }
    .check :global(.warn) {
        text-align: left;
    }
</style>
