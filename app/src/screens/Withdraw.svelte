<script lang="ts">
    // 12.4: the note (from this page's session or a file) -> recipient address -> the warnings,
    // acknowledged -> one button: fresh sync, proof in the Worker with progress, the wallet sends
    // it, and the page follows it until the payout. A ton:// link is the alternative.
    // Relayers come with step 13.
    import { onDestroy, onMount } from 'svelte';
    import { EXPLORER, RELAYERS, type PoolChoice } from '../lib/config';
    import { submit, terms, type Terms } from '../lib/relayer';
    import PoolInfo from '../lib/PoolInfo.svelte';
    import { tonAmount } from '../lib/notefile';
    import { pickNote } from '../lib/pickNote';
    import { prover } from '../lib/prover';
    import { forget, forgetAll, session, type SessionNote } from '../lib/session.svelte';
    import { noteStatus, syncPool, type NoteStatus, type Synced } from '../lib/sync';
    import { ago, track } from '../lib/track';
    import type { Progress } from '../lib/worker';
    import { connector, send } from '../lib/wallet';

    let { initialNote = null }: { initialNote?: SessionNote | null } = $props();

    interface Warning {
        code: string;
        text: string;
    }

    let note: string | null = $state(null);
    let choice: PoolChoice | null = $state(null);
    let synced: Synced | null = $state(null);
    let syncedAt = $state(0);
    let status: NoteStatus | null = $state(null);
    let recipient = $state('');
    let recipientCheck = 0;
    let recipientInfo: { raw: string; nonBounceable: string } | null = $state(null);
    let warnings: Warning[] = $state([]);
    let acknowledged = $state(false);
    // 'wallet' = the user's own wallet sends; otherwise the URL of a relayer of this build.
    let route: string = $state('wallet');
    let relayerTerms: Terms | null = $state(null);
    let relayerError = $state('');
    let progress: Progress | null = $state(null);
    let proof: { body: string } | null = $state(null);
    let minValue = $state('');
    let link = $state('');
    let busy = $state(false);
    let sent = $state(false);
    let paid = $state(false);
    let trackError = $state('');
    let error = $state('');
    let connected = $state(connector.connected);
    let walletAddress: string | null = $state(connector.wallet?.account.address ?? null);
    const abort = new AbortController();

    // Every note of this browser (this page, or the encrypted copy); not-sent ones are marked.
    const sessionNotes = $derived(session.notes);

    onMount(() => {
        const off = connector.onStatusChange((w) => {
            connected = w !== null;
            walletAddress = w?.account.address ?? null;
        });
        const last = initialNote ?? sessionNotes.filter((n) => n.sent).at(-1);
        if (last) load(last.note, last.choice);
        return off;
    });
    onDestroy(() => abort.abort());

    function fail(e: unknown) {
        error = e instanceof Error ? e.message : String(e);
    }

    async function load(n: string, c: PoolChoice) {
        error = '';
        note = n;
        choice = c;
        status = null;
        synced = null;
        proof = null;
        link = '';
        sent = false;
        paid = false;
        await refresh();
    }

    async function onFile(e: Event) {
        const input = e.currentTarget as HTMLInputElement;
        const file = input.files?.[0];
        input.value = '';
        if (!file || busy) return;
        busy = true;
        try {
            const picked = await pickNote(file);
            await load(picked.note, picked.choice);
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
        }
    }

    async function reload() {
        if (!note || !choice) return;
        status = null;
        const r = await noteStatus(note, choice, await syncPool(choice));
        synced = r.synced;
        syncedAt = Date.now();
        status = r.status;
    }

    async function refresh() {
        busy = true;
        error = '';
        try {
            await reload();
            await checkRecipient();
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
        }
    }

    function useWallet() {
        if (!walletAddress) return;
        recipient = walletAddress;
        checkRecipient();
    }

    async function pickRoute() {
        relayerTerms = null;
        relayerError = '';
        if (route !== 'wallet' && synced) {
            try {
                relayerTerms = await terms(route, synced.pool, synced.relayerFee);
            } catch (err) {
                relayerError = err instanceof Error ? err.message : String(err);
            }
        }
        await checkRecipient();
    }

    const viaRelayer = $derived(route !== 'wallet');
    function payoutOf(s: Synced | null, t: Terms | null, via: boolean): string {
        if (!s) return '0';
        return (BigInt(s.denomination) - BigInt(via && t ? t.fee : '0')).toString();
    }
    const payout = $derived(payoutOf(synced, relayerTerms, viaRelayer));

    async function checkRecipient() {
        const check = ++recipientCheck;
        link = '';
        warnings = [];
        acknowledged = false;
        proof = null;
        recipientInfo = null;
        if (!note || !synced || !recipient.trim()) return;
        try {
            error = '';
            const address = await prover.json<{ raw: string; nonBounceable: string }>('addressInfo', [recipient.trim()]);
            const w = await prover.json<Warning[]>('withdrawWarnings', [
                note,
                synced.snapshot,
                synced.pool,
                synced.nextIndex,
                synced.root,
                address.raw,
                !viaRelayer,
                Math.floor(Date.now() / 1000),
            ]);
            if (viaRelayer) {
                w.unshift({
                    code: 'relayer-sees-ip',
                    text: 'The relayer sees your IP address and when you withdraw (not your deposit). Reach it through Tor if that matters.',
                });
            } else if (walletAddress) {
                const own = await prover.json<{ raw: string }>('addressInfo', [walletAddress]);
                if (own.raw === address.raw) {
                    w.push({
                        code: 'recipient-is-sender',
                        text: 'The recipient is the wallet that sends the withdrawal: anyone can see the payout land where the withdrawal came from. Fine for a test, never for privacy.',
                    });
                }
            }
            if (check !== recipientCheck) return;
            warnings = w;
            recipientInfo = address;
        } catch (err) {
            if (check === recipientCheck) fail(err);
        }
    }

    /** Proof for the current recipient, against a fresh sync (current root only). */
    async function prove(): Promise<{ body: string }> {
        if (!note || !choice || !recipientInfo) throw new Error('pick a note and a recipient');
        progress = { phase: 'sync' };
        synced = await syncPool(choice);
        syncedAt = Date.now();
        // The fee follows gas prices (spec §30): the terms are checked again against this sync,
        // so the proof binds the fee the relayer asks right now.
        if (viaRelayer && relayerTerms) relayerTerms = await terms(relayerTerms.url, synced.pool, synced.relayerFee);
        minValue = synced.withdrawMinValue;
        const base = [note, synced.snapshot, synced.pool, synced.nextIndex, synced.root, recipientInfo.raw];
        const p =
            viaRelayer && relayerTerms
                ? await prover.json<{ body: string }>(
                      'proveWithdrawVia',
                      [...base, relayerTerms.relayer, relayerTerms.fee],
                      (x) => (progress = x),
                  )
                : await prover.json<{ body: string }>('proveWithdraw', base, (x) => (progress = x));
        return p;
    }

    async function withdraw() {
        if (busy || sent || !acknowledged || !synced || !recipientInfo) return;
        busy = true;
        error = '';
        try {
            if (viaRelayer && !relayerTerms) throw new Error('the relayer is not available');
            proof = await prove();
            progress = null;
            if (viaRelayer && relayerTerms) await submit(relayerTerms.url, proof.body);
            else await send(synced.poolFriendly, minValue, proof.body);
            follow();
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
            progress = null;
        }
    }

    async function useLink() {
        if (busy || sent || !acknowledged || !synced || !recipientInfo) return;
        busy = true;
        error = '';
        try {
            proof = await prove();
            link = await prover.call('transferLink', [synced.poolFriendly, minValue, proof.body]);
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
            progress = null;
        }
    }

    async function follow() {
        if (!note || !choice || sent) return;
        sent = true;
        const n = note;
        const t = await track(
            n,
            choice,
            (s) => s.spent,
            (t, e) => {
                trackError = e ?? '';
                if (t) {
                    status = t.status;
                    synced = t.synced;
                    syncedAt = Date.now();
                }
            },
            abort.signal,
        );
        if (t) {
            paid = true;
            // A kept note links this withdrawal to its deposit (FE14): gone from memory and storage.
            void forget(n);
            note = null;
        }
    }

    const DELETE_WARNING =
        'Without its file, a deleted note can never be withdrawn. Anyone who gets this device could otherwise ' +
        'see which deposit is yours.';

    async function removeSaved(n: SessionNote) {
        if (!confirm(`Delete the ${n.choice.label} note from this browser?\n\n${DELETE_WARNING}`)) return;
        if (n.note === note) note = null;
        await forget(n.note);
    }

    async function removeAllSaved() {
        if (!confirm(`Delete all ${session.notes.length} notes from this browser?\n\n${DELETE_WARNING}`)) return;
        note = null;
        await forgetAll();
    }

    function progressText(p: Progress): string {
        if (p.phase === 'key') {
            const mb = (n: number) => (n / 1e6).toFixed(1);
            return p.total
                ? `Downloading the proving key: ${mb(p.loaded ?? 0)} / ${mb(p.total)} MB`
                : 'Downloading the proving key…';
        }
        if (p.phase === 'sync') return 'Syncing the pool (the whole deposit list)…';
        return p.phase === 'check' ? 'Checking the proving key against the pinned hash…' : 'Making the proof (a few seconds)…';
    }
</script>

<section class="card">
    <h2>Withdraw</h2>
    {#if sessionNotes.length > 0}
        <p class="muted">Notes kept in this browser (encrypted):</p>
        <div class="row">
            {#each sessionNotes as n, i (n.createdAt)}
                <span class="saved">
                    <button onclick={() => load(n.note, n.choice)} disabled={busy || (sent && !paid)} class:active={n.note === note} data-testid={`session-note-${i}`}
                        >{n.choice.label} · {new Date(n.createdAt).toLocaleString()}{n.sent ? '' : ' · not sent?'}</button
                    >
                    <button class="small" onclick={() => removeSaved(n)} disabled={busy || (sent && !paid)} title="Delete from this browser" data-testid={`forget-note-${i}`}>✕</button>
                </span>
            {/each}
        </div>
        <button class="small" onclick={removeAllSaved} disabled={busy || (sent && !paid)} data-testid="forget-all">Delete all notes from this browser</button>
    {/if}
    {#if session.unreadable > 0}
        <p class="warn" data-testid="unreadable-notes">
            {session.unreadable} stored note(s) could not be read here. Use the note file.
        </p>
    {/if}
    <p class="muted">
        {sessionNotes.length > 0 ? 'Or pick a saved note file:' : 'Pick the note file you saved when depositing:'}
    </p>
    <input type="file" accept=".note,text/plain" onchange={onFile} disabled={busy || (sent && !paid)} data-testid="withdraw-file" />
    {#if busy && !status && !sent}
        <p class="muted" role="status" data-testid="withdraw-sync">
            {note ? 'Checking pool history and deposit status…' : 'Reading the note file…'}
        </p>
    {/if}
    {#if synced}<PoolInfo {synced} {syncedAt} {busy} onRefresh={refresh} />{/if}

    {#if status && synced && !sent}
        {#if !status.deposited}
            <p class="error" data-testid="withdraw-status">This note is not deposited (or not on chain yet).</p>
        {:else if status.spent}
            <p class="error" data-testid="withdraw-status">This note is already withdrawn.</p>
        {:else if status.pending}
            <p class="warn" data-testid="withdraw-status">The deposit is still being inserted; press Refresh in a minute.</p>
        {:else}
            <p data-testid="withdraw-status">
                Deposited as leaf {status.leaf} {ago(status.depositUtime)}; {tonAmount(synced.denomination)} TON can be
                withdrawn.
            </p>
            <label for="recipient">Recipient wallet address</label>
            <div class="row">
                <input
                    id="recipient"
                    type="text"
                    placeholder="0Q… / kQ… / 0:…"
                    bind:value={recipient}
                    disabled={busy}
                    oninput={checkRecipient}
                    data-testid="recipient"
                />
                {#if walletAddress}
                    <button onclick={useWallet} disabled={busy} data-testid="use-wallet">My connected wallet</button>
                {/if}
            </div>
            {#if recipient.trim() && !recipientInfo && !error}<p class="muted">Checking the address…</p>{/if}
            {#if recipientInfo}
                <p data-testid="payout">
                    <strong>{tonAmount(payout)} TON</strong> goes to
                    <span class="mono">{recipientInfo.nonBounceable}</span>.
                    {#if viaRelayer && relayerTerms}
                        The relayer keeps {tonAmount(relayerTerms.fee)} TON and pays the gas; your wallet is not involved.
                    {:else}
                        Your wallet pays about {minValue ? tonAmount(minValue) : '0.043'} TON for the withdrawal; what it does
                        not use comes back.
                    {/if}
                </p>
                {#if warnings.length > 0}
                    <div class="warn">
                        <ul>
                            {#each warnings as w (w.code)}
                                <li data-testid={`warning-${w.code}`}>{w.text}</li>
                            {/each}
                        </ul>
                        <label class="check">
                            <input type="checkbox" bind:checked={acknowledged} data-testid="acknowledge" />
                            I read these warnings and want to withdraw anyway.
                        </label>
                    </div>
                {/if}
                <fieldset>
                    <legend>Sent by</legend>
                    <label class="check"
                        ><input type="radio" value="wallet" bind:group={route} onchange={pickRoute} disabled={busy} /> My connected
                        wallet</label
                    >
                    {#each RELAYERS as url (url)}
                        <label class="check"
                            ><input
                                type="radio"
                                value={url}
                                bind:group={route}
                                onchange={pickRoute}
                                disabled={busy}
                                data-testid="route-relayer"
                            />
                            Relayer {new URL(url).host} (a fresh, empty address can receive)</label
                        >
                    {/each}
                    {#if RELAYERS.length === 0}
                        <p class="muted">No relayer in this build (set VITE_RELAYERS when building).</p>
                    {/if}
                    {#if viaRelayer && relayerTerms}
                        <p class="muted" data-testid="relayer-terms">
                            Fee {tonAmount(relayerTerms.fee)} TON, relayer wallet
                            <span class="mono">{relayerTerms.relayerFriendly}</span>
                        </p>
                    {/if}
                    {#if relayerError}<p class="error" data-testid="relayer-error">{relayerError}</p>{/if}
                </fieldset>
                <div class="row">
                    <button
                        class="primary big"
                        onclick={withdraw}
                        disabled={busy || !acknowledged || (viaRelayer ? !relayerTerms : !connected)}
                        data-testid="withdraw">{busy ? 'Working…' : `Withdraw ${tonAmount(payout)} TON`}</button
                    >
                    {#if !viaRelayer}
                        <button onclick={useLink} disabled={busy || !acknowledged} data-testid="withdraw-link"
                            >Without a wallet: ton:// link</button
                        >
                    {/if}
                </div>
                {#if !viaRelayer && !connected}<p class="muted">
                        Connect a testnet wallet (top right) to withdraw with one button, or pick a relayer.
                    </p>{/if}
                {#if progress}<p data-testid="progress">{progressText(progress)}</p>{/if}
                {#if proof && !progress}<p class="ok" data-testid="proof-ready">Proof made and checked in this browser.</p>{/if}
                {#if link}
                    <p class="mono">{link}</p>
                    <button onclick={follow} disabled={busy}>I sent it with the link: follow the withdrawal</button>
                {/if}
            {/if}
        {/if}
    {/if}
    {#if sent}
        <div class="track" data-testid="withdraw-track">
            <p class="ok" data-testid="withdraw-sent">Sent to the pool.</p>
            {#if paid}
                <p class="ok" data-testid="withdraw-paid">
                    Paid: the pool marked the note spent and sent {tonAmount(synced?.denomination ?? '0')} TON to
                    <span class="mono">{recipientInfo?.nonBounceable}</span>.
                </p>
                {#if recipientInfo}
                    <a href={`${EXPLORER}/${recipientInfo.nonBounceable}`} target="_blank" rel="noreferrer noopener"
                        >Recipient in the explorer</a
                    >
                    <span class="muted">(the explorer learns your IP and this address)</span>
                {/if}
            {:else}
                <p data-testid="withdraw-waiting">
                    Waiting for the pool: proof check, nullifier, payout (usually under a minute)…
                </p>
            {/if}
            {#if trackError}<p class="muted">toncenter: {trackError} (retrying)</p>{/if}
        </div>
    {/if}
    {#if error}
        <p class="error" role="alert" data-testid="withdraw-error">{error}</p>
        {#if note && !synced}
            <button onclick={refresh} disabled={busy} data-testid="retry-withdraw-sync">Retry sync</button>
        {/if}
    {/if}
</section>

<style>
    .saved {
        display: inline-flex;
        gap: 0.25rem;
    }
    button.small {
        font-size: 0.85rem;
        padding: 0.2rem 0.5rem;
    }
    fieldset {
        border: 1px solid var(--line);
        border-radius: 8px;
        margin: 0.75rem 0;
    }
    .track {
        border-left: 3px solid var(--accent);
        padding-left: 0.75rem;
        margin-top: 1rem;
    }
    button.big {
        font-size: 1.1rem;
        padding: 0.7rem 1.4rem;
    }
    button.active {
        border-color: var(--accent);
        color: var(--accent);
    }
    .row input {
        flex: 1 1 260px;
    }
</style>
