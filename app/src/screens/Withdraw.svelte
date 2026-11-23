<script lang="ts">
    // 12.4: note file -> sync -> warnings -> proof in the Worker with progress -> send from the
    // user's own wallet (with a warning) or a ton:// link. Relayers come with step 13.
    import { getter, decimal } from '../lib/chain';
    import type { PoolChoice } from '../lib/config';
    import { tonAmount } from '../lib/notefile';
    import { pickNote } from '../lib/pickNote';
    import { prover } from '../lib/prover';
    import { noteStatus, syncPool, type NoteStatus, type Synced } from '../lib/sync';
    import type { Progress } from '../lib/worker';
    import { connector, send } from '../lib/wallet';

    interface Warning {
        code: string;
        text: string;
    }

    // In memory only (FE4).
    let note: string | null = $state(null);
    let choice: PoolChoice | null = $state(null);
    let synced: Synced | null = $state(null);
    let status: NoteStatus | null = $state(null);
    let recipient = $state('');
    let recipientRaw: string | null = $state(null);
    let warnings: Warning[] = $state([]);
    let ticked: Record<string, boolean> = $state({});
    let progress: Progress | null = $state(null);
    let proof: { body: string; root: string } | null = $state(null);
    let minValue = $state('');
    let link = $state('');
    let busy = $state(false);
    let sent = $state(false);
    let error = $state('');
    let connected = $state(connector.connected);
    connector.onStatusChange((w) => (connected = w !== null));

    const allTicked = $derived(warnings.every((w) => ticked[w.code]));

    function fail(e: unknown) {
        error = e instanceof Error ? e.message : String(e);
    }

    async function onFile(e: Event) {
        const input = e.currentTarget as HTMLInputElement;
        const file = input.files?.[0];
        input.value = '';
        if (!file) return;
        reset();
        busy = true;
        try {
            const picked = await pickNote(file);
            note = picked.note;
            choice = picked.choice;
            const r = await noteStatus(picked.note, picked.choice, await syncPool(picked.choice));
            synced = r.synced;
            status = r.status;
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
        }
    }

    function reset() {
        error = '';
        note = null;
        synced = null;
        status = null;
        warnings = [];
        ticked = {};
        proof = null;
        progress = null;
        link = '';
        sent = false;
    }

    async function checkRecipient() {
        error = '';
        warnings = [];
        ticked = {};
        proof = null;
        recipientRaw = null;
        if (!note || !synced || !recipient.trim()) return;
        try {
            recipientRaw = (await prover.json<{ raw: string }>('addressInfo', [recipient.trim()])).raw;
            warnings = await prover.json<Warning[]>('withdrawWarnings', [
                note,
                synced.snapshot,
                synced.pool,
                synced.nextIndex,
                synced.root,
                recipientRaw,
                true,
                Math.floor(Date.now() / 1000),
            ]);
        } catch (err) {
            fail(err);
        }
    }

    async function makeProof() {
        if (!note || !choice || !recipientRaw || !allTicked) return;
        busy = true;
        error = '';
        try {
            // Fresh lists right before proving: the proof must use the pool's current root.
            progress = { phase: 'sync' };
            synced = await syncPool(choice);
            proof = await prover.json<{ body: string; root: string }>(
                'proveWithdraw',
                [note, synced.snapshot, synced.pool, synced.nextIndex, synced.root, recipientRaw],
                (p) => (progress = p),
            );
            minValue = decimal(await getter(synced.pool, 'getWithdrawMinValue'));
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
            progress = null;
        }
    }

    async function sendFromWallet() {
        if (!proof || !synced) return;
        error = '';
        try {
            await send(synced.poolFriendly, minValue, proof.body);
            sent = true;
            note = null;
        } catch (err) {
            fail(err);
        }
    }

    async function showLink() {
        if (!proof || !synced) return;
        link = await prover.call('transferLink', [synced.poolFriendly, minValue, proof.body]);
    }

    function progressText(p: Progress): string {
        if (p.phase === 'key') {
            const mb = (n: number) => (n / 1e6).toFixed(1);
            return p.total ? `Downloading the proving key: ${mb(p.loaded ?? 0)} / ${mb(p.total)} MB` : 'Downloading the proving key…';
        }
        if (p.phase === 'sync') return 'Syncing the pool (the whole deposit list)…';
        return p.phase === 'check' ? 'Checking the proving key against the pinned hash…' : 'Making the proof…';
    }
</script>

<section class="card">
    <h2>Withdraw</h2>
    <input type="file" accept=".note,text/plain" onchange={onFile} data-testid="withdraw-file" />
    {#if busy && !progress}<p class="muted">Working…</p>{/if}
    {#if status && synced}
        {#if !status.deposited}
            <p class="error" data-testid="withdraw-status">This note is not deposited (or not on chain yet).</p>
        {:else if status.spent}
            <p class="error" data-testid="withdraw-status">This note is already withdrawn.</p>
        {:else if status.pending}
            <p class="warn" data-testid="withdraw-status">The deposit is still being inserted; try again in a minute.</p>
        {:else if !sent}
            <p data-testid="withdraw-status">
                Deposited as leaf {status.leaf}; {tonAmount(synced.denomination)} TON can be withdrawn.
            </p>
            <fieldset>
                <legend>Send the withdrawal</legend>
                <label class="check"
                    ><input type="radio" disabled /> Through a relayer (a fresh address with no balance can receive): not
                    available yet (step 13).</label
                >
                <label class="check"><input type="radio" checked /> From my own wallet</label>
            </fieldset>
            <label for="recipient">Recipient address (a new address with no link to your deposit)</label>
            <input id="recipient" type="text" bind:value={recipient} onchange={checkRecipient} data-testid="recipient" />
            {#each warnings as w (w.code)}
                <label class="check warn" data-testid={`warning-${w.code}`}>
                    <input type="checkbox" bind:checked={ticked[w.code]} />
                    {w.text}
                </label>
            {/each}
            {#if recipientRaw}
                <button class="primary" onclick={makeProof} disabled={busy || !allTicked} data-testid="prove"
                    >Make the proof</button
                >
            {/if}
            {#if progress}<p data-testid="progress">{progressText(progress)}</p>{/if}
            {#if proof}
                <p class="ok" data-testid="proof-ready">Proof made and checked in this browser.</p>
                <p>Send exactly <strong>{tonAmount(minValue)} TON</strong> to the pool; the rest of it comes back.</p>
                <div class="row">
                    <button class="primary" onclick={sendFromWallet} disabled={!connected} data-testid="send-withdraw"
                        >Send from my wallet</button
                    >
                    <button onclick={showLink} data-testid="withdraw-link">Or use a ton:// link</button>
                </div>
                {#if link}<p class="mono">{link}</p>{/if}
            {/if}
        {/if}
    {/if}
    {#if sent}<p class="ok" data-testid="withdraw-sent">Sent. Check the note on the “Check a note” tab.</p>{/if}
    {#if error}<p class="error" data-testid="withdraw-error">{error}</p>{/if}
</section>

<style>
    fieldset {
        border: 1px solid var(--line);
        border-radius: 8px;
        margin: 0.75rem 0;
    }
</style>
