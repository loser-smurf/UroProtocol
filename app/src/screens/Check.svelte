<script lang="ts">
    // 12.5: is a note deposited, still inserting, spent? From the full pool lists only.
    import { pickNote } from '../lib/pickNote';
    import { noteStatus, syncPool, type NoteStatus } from '../lib/sync';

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

<section class="card">
    <h2>Check a note</h2>
    <p class="muted">The page downloads the whole pool and looks the note up locally; nobody learns which note you hold.</p>
    <input type="file" accept=".note,text/plain" onchange={onFile} data-testid="check-file" />
    {#if busy}<p class="muted">Syncing the pool…</p>{/if}
    {#if error}<p class="error" data-testid="check-error">{error}</p>{/if}
    {#if status}
        <div data-testid="check-result">
            {#if !status.deposited}
                <p data-testid="status-deposited">Not deposited (or the deposit is not on chain yet).</p>
            {:else}
                <p data-testid="status-deposited">Deposited as leaf {status.leaf}.</p>
                {#if status.copies > 1}<p class="warn">Deposited {status.copies} times: only one can ever be withdrawn.</p>{/if}
                {#if status.pending}<p class="warn" data-testid="status-pending">Its insertion is still running.</p>{/if}
            {/if}
            <p data-testid="status-spent">{status.spent ? 'Spent: already withdrawn.' : 'Not spent.'}</p>
            <p class="muted">Anonymity set: {status.anonymitySet} deposits, {status.withdrawn} withdrawn.</p>
        </div>
    {/if}
</section>
