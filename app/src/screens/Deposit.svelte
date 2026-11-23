<script lang="ts">
    // 12.3: pool choice and anonymity set -> fresh note -> mandatory save (download + confirm)
    // -> exactly denomination + depositFee from the wallet (or a ton:// link without a bridge).
    import { onMount } from 'svelte';
    import { POOLS, SMALL_SET } from '../lib/config';
    import { downloadNote, tonAmount } from '../lib/notefile';
    import { prover } from '../lib/prover';
    import { syncPool, type Synced } from '../lib/sync';
    import { connector, send } from '../lib/wallet';

    let choiceIndex = $state(0);
    const choice = $derived(POOLS[choiceIndex]!);
    let synced: Synced | null = $state(null);
    let syncing = $state(false);
    let error = $state('');
    // The note lives only in this component's memory until the deposit is sent (FE4).
    let note: string | null = $state(null);
    let downloaded = $state(false);
    let confirmed = $state(false);
    let link = $state('');
    let sent = $state(false);
    let connected = $state(connector.connected);

    const amount = $derived((BigInt(choice.denomination) + BigInt(choice.depositFee)).toString());

    onMount(() => {
        const off = connector.onStatusChange((w) => (connected = w !== null));
        refresh();
        return off;
    });

    async function refresh() {
        syncing = true;
        error = '';
        try {
            synced = await syncPool(choice);
        } catch (e) {
            synced = null;
            error = e instanceof Error ? e.message : String(e);
        } finally {
            syncing = false;
        }
    }

    async function generate() {
        if (!synced) return;
        error = '';
        note = await prover.call('generateNote', [synced.pool, choice.denomination]);
        downloaded = false;
        confirmed = false;
        sent = false;
        link = '';
    }

    function save() {
        if (!note) return;
        downloadNote(note, choice.label);
        downloaded = true;
    }

    async function showLink() {
        if (!note || !synced) return;
        const body = await prover.call('depositBody', [note]);
        link = await prover.call('transferLink', [synced.poolFriendly, amount, body]);
    }

    async function deposit() {
        if (!note || !synced || !confirmed) return;
        error = '';
        try {
            const body = await prover.call('depositBody', [note]);
            await send(synced.poolFriendly, amount, body);
            sent = true;
            note = null; // the saved file is the only copy from now on
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }
</script>

<section class="card">
    <h2>Deposit</h2>
    <div class="row">
        <span>Pool:</span>
        {#each POOLS as p, i (p.label)}
            <label class="check"
                ><input type="radio" name="pool" value={i} bind:group={choiceIndex} onchange={refresh} />
                {p.label}</label
            >
        {/each}
    </div>
    {#if syncing}
        <p class="muted">Syncing the pool…</p>
    {:else if synced}
        <p data-testid="anonymity-set">
            Anonymity set: <strong>{synced.checked.deposits}</strong> deposits, {synced.checked.withdrawn} withdrawn.
        </p>
        {#if synced.checked.deposits < SMALL_SET}
            <p class="warn" data-testid="small-set">
                Small anonymity set: with only {synced.checked.deposits} deposits, a withdrawal is easy to link to its
                deposit.
            </p>
        {/if}
        <p>
            You send exactly <strong data-testid="deposit-amount">{tonAmount(amount)} TON</strong>: {choice.label} plus
            {tonAmount(choice.depositFee)} TON for the tree insertion. What the insertion does not use comes back to you.
        </p>
    {/if}
    {#if error}<p class="error" data-testid="deposit-error">{error}</p>{/if}

    {#if synced && !sent}
        <ol>
            <li>
                <button onclick={generate} data-testid="generate">{note ? 'Generate a new note' : 'Generate a note'}</button>
            </li>
            <li>
                <button onclick={save} disabled={!note} data-testid="download">Download the note</button>
                <p class="muted">
                    Whoever has this file can withdraw the deposit; without it the deposit is lost. It is not shown or
                    kept anywhere else.
                </p>
            </li>
            <li>
                <label class="check">
                    <input type="checkbox" bind:checked={confirmed} disabled={!downloaded} data-testid="confirm-saved" />
                    I saved the note file somewhere safe and can open it.
                </label>
            </li>
            <li>
                <div class="row">
                    <button class="primary" onclick={deposit} disabled={!confirmed || !connected} data-testid="deposit">
                        Deposit {tonAmount(amount)} TON
                    </button>
                    <button onclick={showLink} disabled={!confirmed} data-testid="show-link">Or use a ton:// link</button>
                </div>
                {#if !connected}<p class="muted">Connect a testnet wallet to deposit from the page.</p>{/if}
                {#if link}<p class="mono" data-testid="ton-link">{link}</p>{/if}
            </li>
        </ol>
    {/if}
    {#if sent}
        <p class="ok" data-testid="deposit-sent">
            Sent. The pool inserts the note over a few transactions; check it on the “Check a note” tab. Withdraw later
            (at least a day), to a new address.
        </p>
    {/if}
</section>
