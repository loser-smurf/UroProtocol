<script lang="ts">
    import { onDestroy, onMount } from 'svelte';
    import { DEPOSIT_REFUND_ABOUT, EXPLORER, POOLS, SMALL_SET } from '../../lib/config';
    import PoolInfo from '../../ui/PoolInfo.svelte';
    import SyncProgress from '../../ui/SyncProgress.svelte';
    import { downloadNote, tonAmount } from '../../lib/notefile';
    import { prover } from '../../lib/prover';
    import { addNote, markNoteSent, session, type SessionNote } from '../../lib/session.svelte';
    import { lastSync, syncPool, type NoteStatus, type Synced } from '../../lib/sync';
    import { ago, t } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import { track } from '../../lib/track';
    import { coins } from '../../ui/format';
    import type { Nav } from '../pool/actions';
    import { connector, send } from '../../lib/wallet';

    let { nav }: { nav: Nav } = $props();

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
    /** The summary before sending: deposit, gas, what comes back, the total. */
    let reviewing = $state(false);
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
        show();
        return () => {
            off();
            clearInterval(tick);
        };
    });
    onDestroy(() => abort.abort());

    function valueOf(s: Synced | null): string {
        return s ? s.depositValue : '0';
    }

    /** A sync this recent is shown without a new one; deposit() re-checks before sending anyway. */
    const FRESH_MS = 30_000;

    /** The chosen pool: its last sync in this tab at once, re-synced if older than FRESH_MS. */
    function show() {
        const c = lastSync(choice);
        synced = c?.synced ?? null;
        syncedAt = c?.at ?? 0;
        error = '';
        if (!c || Date.now() - c.at > FRESH_MS) void refresh();
    }

    /** Re-syncs the pool; false (and the error shown) if that failed. */
    async function refresh(): Promise<boolean> {
        const asked = choice;
        syncing = true;
        error = '';
        try {
            const s = await syncPool(asked);
            // The user may have picked another pool meanwhile: never show this one under it.
            if (asked !== choice) return false;
            synced = s;
            syncedAt = Date.now();
            return true;
        } catch (e) {
            if (asked === choice) error = e instanceof Error ? e.message : String(e);
            return false;
        } finally {
            if (asked === choice) syncing = false;
        }
    }

    function pickPool(i: number) {
        if (choiceIndex === i) return;
        choiceIndex = i;
        syncing = false;
        show();
    }

    /** A fresh note for this deposit, kept encrypted in this browser; the file is optional. */
    async function newNote(): Promise<SessionNote> {
        if (!synced) throw new Error(t('deposit.errNotSynced'));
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

    /** The deposit button: first the summary, then the wallet. */
    function review() {
        if (!synced || !current || !kept || !understood || sending || sent) return;
        error = '';
        reviewing = true;
    }

    const gasPart = $derived(BigInt(amount) - BigInt(choice.denomination));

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
                if (!(await refresh())) throw new Error(t('deposit.errRecheck', { error }));
            }
            if (!synced?.checked.complete) {
                throw new Error(t('deposit.errInserting'));
            }
            const body = await prover.call('depositBody', [current.note]);
            await send(synced.poolFriendly, amount, body);
            follow();
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        } finally {
            sending = false;
            reviewing = false;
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

<section class="card deposit">
    <h2>{t('deposit.title')}</h2>
    <p class="label">{t('deposit.pool')}</p>
    <div class="segmented pools" role="group" aria-label={t('deposit.pool')}>
        {#each POOLS as p, i (p.label)}
            <button
                aria-pressed={choiceIndex === i}
                disabled={preparing || current !== null}
                onclick={() => pickPool(i)}
                data-testid={`pool-${p.denomination}`}>{coins(p.denomination)}</button
            >
        {/each}
    </div>
    {#if syncing}<SyncProgress />{/if}
    {#if synced}
        <PoolInfo {synced} {syncedAt} busy={syncing} onRefresh={refresh} />
        {#if devMode.on || synced.checked.deposits >= SMALL_SET}
            <p data-testid="anonymity-set">
                {t('deposit.anonymitySet', { deposits: synced.checked.deposits, withdrawn: synced.checked.withdrawn })}
            </p>
            {#if synced.checked.deposits < SMALL_SET}
                <p class="warn" data-testid="small-set">{t('deposit.smallSet', { deposits: synced.checked.deposits })}</p>
            {/if}
        {:else}
            <!-- User view: a small set is said once, in the warning (it names the size). -->
            <p class="warn" data-testid="anonymity-set">
                <span data-testid="small-set">{t('deposit.smallSet', { deposits: synced.checked.deposits })}</span>
            </p>
        {/if}
    {/if}
    {#if error}
        <p class="error" role="alert" data-testid="deposit-error">{error}</p>
        {#if !synced}
            <button onclick={refresh} disabled={syncing} data-testid="retry-sync">{t('deposit.retrySync')}</button>
        {/if}
    {/if}

    {#if synced && !sent}
        <p>
            {t('deposit.amountBefore')} <strong data-testid="deposit-amount">{coins(amount)}</strong>{devMode.on
                ? t('deposit.amountAfter', {
                      pool: coins(choice.denomination),
                      gas: tonAmount((BigInt(amount) - BigInt(choice.denomination)).toString()),
                  })
                : t('deposit.amountAfterShort')}
        </p>
        {#if !devMode.on}
            <p class="muted" data-testid="deposit-refund">
                {t('deposit.refundLine', { refund: coins(DEPOSIT_REFUND_ABOUT.toString()) })}
            </p>
        {/if}
        {#if !current}
            <button onclick={prepareNote} disabled={preparing || syncing} data-testid="generate">{t('deposit.create')}</button>
        {/if}
        {#if current}
            <p class="muted" data-testid="note-saved">
                {#if current.vaultId}{t('deposit.kept')}{/if}
                {#if downloaded}{t('deposit.downloaded')}{/if}
                <button onclick={() => current && saveFile(current)} data-testid="download-note"
                    >{downloaded ? t('deposit.downloadAgain') : t('deposit.downloadAlso')}</button
                >
            </p>
        {/if}
        <label class="check">
            <input type="checkbox" disabled={!kept || sending} bind:checked={understood} data-testid="confirm-saved" />
            {downloaded ? t('deposit.confirmFile') : t('deposit.confirmBrowser')}
        </label>
        <div class="row">
            <button
                class="primary big"
                onclick={review}
                disabled={!kept || !understood || !connected || sending || syncing || reviewing}
                data-testid="deposit"
            >
                {t('deposit.button', { pool: coins(choice.denomination) })}
            </button>
            {#if devMode.on}
                <button onclick={useLink} disabled={!kept || !understood || sending || syncing} data-testid="show-link"
                    >{t('deposit.link')}</button
                >
            {/if}
        </div>
        {#if reviewing}
            <div class="summary" data-testid="deposit-summary">
                <h3>{t('deposit.summaryTitle')}</h3>
                <dl>
                    <dt>{t('deposit.summaryPool')}</dt>
                    <dd data-testid="summary-pool">{coins(choice.denomination)}</dd>
                    <dt>{t('deposit.summaryGas')}</dt>
                    <dd data-testid="summary-gas">{coins(gasPart.toString())}</dd>
                    <dt>{t('deposit.summaryRefund')}</dt>
                    <dd data-testid="summary-refund">≈ {coins(DEPOSIT_REFUND_ABOUT.toString())}</dd>
                    <dt class="total">{t('deposit.summarySends')}</dt>
                    <dd class="total" data-testid="summary-sends">{coins(amount)}</dd>
                    <dt>{t('deposit.summaryCost')}</dt>
                    <dd data-testid="summary-cost">≈ {coins((BigInt(amount) - DEPOSIT_REFUND_ABOUT).toString())}</dd>
                </dl>
                <p class="muted small">{t('deposit.summaryNote')}</p>
                <div class="row">
                    <button class="primary big" onclick={deposit} disabled={sending || syncing} data-testid="deposit-confirm"
                        >{sending ? t('deposit.confirmInWallet') : t('deposit.summaryConfirm')}</button
                    >
                    <button onclick={() => (reviewing = false)} disabled={sending} data-testid="deposit-back"
                        >{t('deposit.summaryBack')}</button
                    >
                </div>
            </div>
        {/if}
        {#if !connected}<p class="muted">{t('deposit.connectHint')}</p>{/if}
        {#if current && !session.stored}
            <p class="warn" data-testid="no-browser-copy">{t('deposit.noBrowserCopy')}</p>
        {/if}
        {#if link}
            <p class="mono" data-testid="ton-link">{link}</p>
            <button onclick={follow} disabled={sending} data-testid="follow">{t('deposit.follow')}</button>
        {/if}
    {/if}
    {#if sent}
        <div class="track" data-testid="deposit-track">
            <p class="ok" data-testid="deposit-sent">{t('deposit.sent')}</p>
            {#if ready && tracked}
                <p class="ok" data-testid="deposit-ready">
                    {devMode.on
                        ? t('deposit.ready', { leaf: tracked.leaf ?? '', ago: ago(tracked.depositUtime) })
                        : t('deposit.readySimple', { ago: ago(tracked.depositUtime) })}
                </p>
                <p class="muted">{t('deposit.privacyHint')}</p>
                {#if current}
                    <button class="primary" onclick={() => current && nav.toWithdraw(current)} data-testid="withdraw-deposit">
                        {t('deposit.withdrawThis')}
                    </button>
                {/if}
                <button onclick={again}>{t('deposit.another')}</button>
            {:else if tracked?.deposited}
                <p data-testid="deposit-inserting">{devMode.on
                        ? t('deposit.inserting', { leaf: tracked.leaf ?? '' })
                        : t('deposit.insertingSimple')}</p>
            {:else}
                <p data-testid="deposit-waiting">{t('deposit.waiting', { min: waitedMin })}</p>
            {/if}
            {#if !ready && waitedMin >= 5}
                <p class="warn">{t('deposit.slow')}</p>
            {/if}
            {#if trackError}<p class="muted">{t('common.retrying', { error: trackError })}</p>{/if}
            {#if synced}
                <a href={`${EXPLORER}/${synced.poolFriendly}`} target="_blank" rel="noreferrer noopener"
                    >{t('deposit.explorer')}</a
                >
            {/if}
        </div>
    {/if}
</section>

<style>
    .label {
        margin: 0 0 0.45rem;
        font-weight: 650;
    }
    .pools {
        margin-bottom: 0.75rem;
    }
    /* Centred, as one column: the texts, the buttons and the summary. */
    .deposit {
        text-align: center;
    }
    .deposit :global(.row) {
        justify-content: center;
    }
    .deposit :global(label.check) {
        justify-content: center;
        text-align: left;
        max-width: 34rem;
        margin-inline: auto;
    }
    .summary {
        margin: 1rem auto 0;
        max-width: 26rem;
        padding: 16px 18px;
        border: 1px solid var(--line);
        border-radius: 16px;
        background: var(--accent-softer);
    }
    .summary h3 {
        margin: 0 0 0.6rem;
        font-size: 1.05rem;
    }
    .summary dl {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        gap: 6px 16px;
        margin: 0 0 0.6rem;
        text-align: left;
    }
    .summary dd {
        margin: 0;
        text-align: right;
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
    }
    .summary .total {
        padding-top: 6px;
        border-top: 1px solid var(--line);
        font-weight: 700;
    }
    /* Phone: each label above its amount, so long amounts never leave the box. */
    @media (max-width: 479px) {
        .summary {
            padding: 14px;
        }
        .summary dl {
            grid-template-columns: minmax(0, 1fr);
            gap: 0;
        }
        .summary dt {
            color: var(--muted);
            font-size: 0.85rem;
        }
        .summary dd {
            margin-bottom: 8px;
            text-align: left;
            white-space: normal;
        }
        .summary dd.total {
            padding-top: 0;
            border-top: 0;
        }
    }
    .small {
        font-size: 0.85rem;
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
</style>
