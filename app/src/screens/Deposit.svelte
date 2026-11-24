<script lang="ts">
    import { onDestroy, onMount } from 'svelte';
    import { EXPLORER, POOLS, SMALL_SET } from '../lib/config';
    import PoolInfo from '../lib/PoolInfo.svelte';
    import { downloadNote, tonAmount } from '../lib/notefile';
    import { prover } from '../lib/prover';
    import { addNote, markNoteSent, session, type SessionNote } from '../lib/session.svelte';
    import { syncPool, type NoteStatus, type Synced } from '../lib/sync';
    import { ago, track } from '../lib/track';
    import { connector, send } from '../lib/wallet';

    let { onWithdraw }: { onWithdraw: (note: SessionNote) => void } = $props();

    let choiceIndex = $state(0);
    const choice = $derived(POOLS[choiceIndex]!);
    let synced: Synced | null = $state(null);
    let syncedAt = $state(0);
    let syncing = $state(false);
    let error = $state('');
    let understood = $state(false);
    let downloaded = $state(false);
    let current: SessionNote | null = $state(null);
    let link = $state('');
    let preparing = $state(false);
    let sending = $state(false);
    let sent = $state(false);
    let tracked: NoteStatus | null = $state(null);
    let trackError = $state('');
    let ready = $state(false);
    let sentAt = $state(0);
    let now = $state(Date.now());
    let connected = $state(connector.connected);
    const abort = new AbortController();

    // Read from the pool at the last sync (spec §30); deposit() re-syncs before sending.
    const amount = $derived(valueOf(synced));
    const waitedMin = $derived(sent ? Math.floor((now - sentAt) / 60000) : 0);

    onMount(() => {
        const off = connector.onStatusChange((w) => (connected = w !== null));
        const tick = setInterval(() => (now = Date.now()), 10_000);
        refresh();
        return () => {
            off();
            clearInterval(tick);
        };
    });
    onDestroy(() => abort.abort());

    function valueOf(s: Synced | null): string {
        return s ? s.depositValue : '0';
    }

    /** Re-syncs the pool; false (and the error shown) if that failed. */
    async function refresh(): Promise<boolean> {
        syncing = true;
        error = '';
        try {
            synced = await syncPool(choice);
            syncedAt = Date.now();
            return true;
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
            return false;
        } finally {
            syncing = false;
        }
    }

    /** A fresh note for this deposit, kept encrypted in this browser; the file is optional. */
    async function newNote(): Promise<SessionNote> {
        if (!synced) throw new Error('the pool is not synced yet');
        const note = await prover.call('generateNote', [synced.pool, choice.denomination]);
        const n = await addNote(note, choice);
        // Without a verified browser copy the file is the only one: save it right away.
        if (!n.vaultId) saveFile(n);
        return n;
    }

    function saveFile(n: SessionNote) {
        downloadNote(n.note, n.choice.label);
        downloaded = true;
    }

    /** At least one copy of the note exists besides this page's memory (FE3, FE16). */
    const kept = $derived(keptOf(current, downloaded));
    function keptOf(c: SessionNote | null, file: boolean): boolean {
        return c !== null && (c.vaultId !== null || file);
    }

    async function prepareNote() {
        if (!synced || preparing || current) return;
        preparing = true;
        error = '';
        try {
            current = await newNote();
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        } finally {
            preparing = false;
        }
    }

    async function deposit() {
        if (!synced || !current || !kept || !understood || sending || sent) return;
        error = '';
        sending = true;
        try {
            // The pool inserts one deposit at a time and refuses (bounces) a deposit sent while
            // another insertion runs (open question 58). Check a fresh state before signing.
            // A failed re-sync must not fall back to the old state: its deposit value may be
            // stale (spec §30) and the pool may be inserting another deposit.
            if (!synced.checked.complete || Date.now() - syncedAt > 60_000) {
                if (!(await refresh())) throw new Error(`could not re-check the pool before sending: ${error}`);
            }
            if (!synced?.checked.complete) {
                throw new Error(
                    'The pool is still inserting the previous deposit. A deposit sent now would be refused and ' +
                        'returned minus gas: wait a minute and try again.',
                );
            }
            const body = await prover.call('depositBody', [current.note]);
            await send(synced.poolFriendly, amount, body);
            follow();
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        } finally {
            sending = false;
        }
    }

    async function useLink() {
        if (!synced || !current || !kept || !understood || sending || sent) return;
        error = '';
        try {
            const body = await prover.call('depositBody', [current.note]);
            link = await prover.call('transferLink', [synced.poolFriendly, amount, body]);
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }

    async function follow() {
        if (!current || sent) return;
        void markNoteSent(current);
        sent = true;
        sentAt = Date.now();
        const t = await track(
            current.note,
            choice,
            (s) => s.deposited && !s.pending,
            (t, e) => {
                trackError = e ?? '';
                if (t) {
                    tracked = t.status;
                    synced = t.synced;
                    syncedAt = Date.now();
                }
            },
            abort.signal,
        );
        if (t) ready = true;
    }

    function again() {
        current = null;
        sent = false;
        ready = false;
        tracked = null;
        link = '';
        understood = false;
        downloaded = false;
    }
</script>

<section class="card">
    <h2>Deposit</h2>
    <div class="row">
        <span>Pool:</span>
        {#each POOLS as p, i (p.label)}
            <label class="check"
                ><input type="radio" name="pool" value={i} disabled={syncing || preparing || current !== null} bind:group={choiceIndex} onchange={refresh} />
                {p.label}</label
            >
        {/each}
    </div>
    {#if syncing && !synced}
        <p class="muted">Syncing pool history…</p>
    {/if}
    {#if synced}
        <PoolInfo {synced} {syncedAt} busy={syncing} onRefresh={refresh} />
        <p data-testid="anonymity-set">
            Anonymity set: <strong>{synced.checked.deposits}</strong> deposits, {synced.checked.withdrawn} withdrawn.
        </p>
        {#if synced.checked.deposits < SMALL_SET}
            <p class="warn" data-testid="small-set">
                Small anonymity set: with only {synced.checked.deposits} deposits, a withdrawal is easy to link to its
                deposit.
            </p>
        {/if}
    {/if}
    {#if error}
        <p class="error" role="alert" data-testid="deposit-error">{error}</p>
        {#if !synced}
            <button onclick={refresh} disabled={syncing} data-testid="retry-sync">Retry sync</button>
        {/if}
    {/if}

    {#if synced && !sent}
        <p>
            The wallet sends exactly <strong data-testid="deposit-amount">{tonAmount(amount)} TON</strong>: {choice.label}
            plus {tonAmount((BigInt(amount) - BigInt(choice.denomination)).toString())} TON for the tree insertion at
            today's gas prices. About 0.07 TON of it comes back a few seconds
            later.
        </p>
        {#if !current}
            <button onclick={prepareNote} disabled={preparing || syncing} data-testid="generate">Create deposit note</button>
        {/if}
        {#if current}
            <p class="muted" data-testid="note-saved">
                {#if current.vaultId}The note is kept in this browser, encrypted.{/if}
                {#if downloaded}Note file downloaded.{/if}
                <button onclick={() => current && saveFile(current)} data-testid="download-note"
                    >{downloaded ? 'Download it again' : 'Also download the note file (recommended)'}</button
                >
            </p>
        {/if}
        <label class="check">
            <input type="checkbox" disabled={!kept || sending} bind:checked={understood} data-testid="confirm-saved" />
            {#if downloaded}
                I saved the note file. Without it (or this browser's copy) the deposit cannot be withdrawn.
            {:else}
                I understand the note is only in this browser: clearing site data, a private window or losing this
                device loses the deposit for good. A downloaded file prevents that.
            {/if}
        </label>
        <div class="row">
            <button
                class="primary big"
                onclick={deposit}
                disabled={!kept || !understood || !connected || sending || syncing}
                data-testid="deposit"
            >
                {sending ? 'Confirm in your wallet…' : `Deposit ${choice.label}`}
            </button>
            <button onclick={useLink} disabled={!kept || !understood || sending || syncing} data-testid="show-link">Without a wallet: ton:// link</button>
        </div>
        {#if !connected}<p class="muted">Connect a testnet wallet (top right) to deposit with one button.</p>{/if}
        {#if current && !session.stored}
            <p class="warn" data-testid="no-browser-copy">
                This browser cannot keep a copy of the note (private window or storage blocked): the file is the only
                copy.
            </p>
        {/if}
        {#if link}
            <p class="mono" data-testid="ton-link">{link}</p>
            <button onclick={follow} disabled={sending} data-testid="follow">I sent it with the link: follow the deposit</button>
        {/if}
    {/if}
    {#if sent}
        <div class="track" data-testid="deposit-track">
            <p class="ok" data-testid="deposit-sent">Sent to the pool.</p>
            {#if ready && tracked}
                <p class="ok" data-testid="deposit-ready">
                    Deposited as leaf {tracked.leaf} ({ago(tracked.depositUtime)}) and inserted into the tree.
                </p>
                <p class="muted">For real privacy you would wait at least a day and withdraw to a new address.</p>
                {#if current}
                    <button class="primary" onclick={() => current && onWithdraw(current)} data-testid="withdraw-deposit">
                        Withdraw this deposit
                    </button>
                {/if}
                <button onclick={again}>Make another deposit</button>
            {:else if tracked?.deposited}
                <p data-testid="deposit-inserting">
                    On chain as leaf {tracked.leaf}; the pool is inserting it into the tree (5 steps, usually seconds)…
                </p>
            {:else}
                <p data-testid="deposit-waiting">Waiting for the deposit to appear on chain… ({waitedMin} min)</p>
            {/if}
            {#if !ready && waitedMin >= 5}
                <p class="warn">
                    Taking longer than usual. Testnet sometimes delays the pool's messages (once by 34 minutes); the funds
                    are safe and the page keeps checking.
                </p>
            {/if}
            {#if trackError}<p class="muted">toncenter: {trackError} (retrying)</p>{/if}
            {#if synced}
                <a href={`${EXPLORER}/${synced.poolFriendly}`} target="_blank" rel="noreferrer noopener"
                    >Pool transactions in the explorer</a
                >
            {/if}
        </div>
    {/if}
</section>

<style>
    .track {
        border-left: 3px solid var(--accent);
        padding-left: 0.75rem;
        margin-top: 1rem;
    }
    button.big {
        font-size: 1.1rem;
        padding: 0.7rem 1.4rem;
    }
</style>
