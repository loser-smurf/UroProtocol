<script lang="ts">
    // Deposit, one screen: amount, privacy of that pool, what it costs, save the note, deposit.
    // After sending, the same place follows the deposit until it is in the pool. Developer mode
    // adds the exact amounts, the pool, the commitment, the payload and raw errors.
    import { onDestroy, onMount } from 'svelte';
    import {
        DEPOSIT_REFUND_ABOUT,
        EXPLORER,
        POOLS,
        PRIVACY_GOOD,
        PRIVACY_LOW,
        SMALL_SET,
    } from '../../lib/config';
    import PoolInfo from '../../ui/PoolInfo.svelte';
    import SyncProgress from '../../ui/SyncProgress.svelte';
    import { downloadNote } from '../../lib/notefile';
    import { prover } from '../../lib/prover';
    import { addNote, markNoteSent, session, type SessionNote } from '../../lib/session.svelte';
    import { lastSync, syncPool, type NoteStatus, type Synced } from '../../lib/sync';
    import { COIN, plural, t, type Key } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import { track } from '../../lib/track';
    import { approx, coins } from '../../ui/format';
    import type { Nav } from '../pool/actions';
    import { connector, send } from '../../lib/wallet';

    let { nav }: { nav: Nav } = $props();

    let choiceIndex = $state(0);
    const choice = $derived(POOLS[choiceIndex]!);
    let synced: Synced | null = $state(null);
    let syncedAt = $state(0);
    let syncing = $state(false);
    /** A failed pool sync, raw (shown as is in developer mode only). */
    let syncError = $state('');
    /** A failed deposit, raw; the user sees `sendError` in plain words. */
    let sendErrorRaw = $state('');
    let sendError = $state('');
    let saved = $state(false);
    let downloaded = $state(false);
    let current: SessionNote | null = $state(null);
    let commitment = $state('');
    let link = $state('');
    let body = $state('');
    let preparing = $state(false);
    let sending = $state(false);
    let sent = $state(false);
    let tracked: NoteStatus | null = $state(null);
    let trackError = $state('');
    let ready = $state(false);
    let connected = $state(connector.connected);
    const abort = new AbortController();

    // Read from the pool at the last sync (spec §30); deposit() re-syncs before sending.
    const amount = $derived(valueOf(synced));
    const gas = $derived(BigInt(amount) - BigInt(choice.denomination));
    const cost = $derived(BigInt(amount) - DEPOSIT_REFUND_ABOUT);
    const deposits = $derived(depositsOf(synced));
    const privacy = $derived(deposits < PRIVACY_LOW ? 'low' : deposits < PRIVACY_GOOD ? 'medium' : 'good');
    const PRIVACY_TITLE: Record<'low' | 'medium' | 'good', Key> = {
        low: 'dep.privLowTitle',
        medium: 'dep.privMediumTitle',
        good: 'dep.privGoodTitle',
    };
    const PRIVACY_TEXT: Record<'low' | 'medium' | 'good', Key> = {
        low: 'dep.privLowText',
        medium: 'dep.privMediumText',
        good: 'dep.privGoodText',
    };

    onMount(() => {
        const off = connector.onStatusChange((w) => (connected = w !== null));
        show();
        return off;
    });
    onDestroy(() => abort.abort());

    function valueOf(s: Synced | null): string {
        return s ? s.depositValue : '0';
    }
    function depositsOf(s: Synced | null): number {
        return s ? s.checked.deposits : 0;
    }
    function keptOf(c: SessionNote | null, file: boolean): boolean {
        return c !== null && (c.vaultId !== null || file);
    }

    /** A sync this recent is shown without a new one; deposit() re-checks before sending anyway. */
    const FRESH_MS = 30_000;

    /** The chosen pool: its last sync in this tab at once, re-synced if older than FRESH_MS. */
    function show() {
        const c = lastSync(choice);
        synced = c?.synced ?? null;
        syncedAt = c?.at ?? 0;
        syncError = '';
        if (!c || Date.now() - c.at > FRESH_MS) void refresh();
    }

    /** Re-syncs the pool; false (and the error kept) if that failed. */
    async function refresh(): Promise<boolean> {
        const asked = choice;
        syncing = true;
        syncError = '';
        try {
            const s = await syncPool(asked);
            // The user may have picked another pool meanwhile: never show this one under it.
            if (asked !== choice) return false;
            synced = s;
            syncedAt = Date.now();
            return true;
        } catch (e) {
            if (asked === choice) syncError = e instanceof Error ? e.message : String(e);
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

    /** The note of this deposit, made on the first save action and kept encrypted in this
     * browser; without a verified browser copy its file is saved at once (FE3, FE16). */
    async function ensureNote(): Promise<SessionNote | null> {
        if (current) return current;
        if (!synced || preparing) return null;
        preparing = true;
        try {
            const note = await prover.call('generateNote', [synced.pool, choice.denomination]);
            const n = await addNote(note, choice);
            current = n;
            if (!n.vaultId) saveFile(n);
            if (devMode.on) commitment = await prover.call('noteCommitment', [n.note]);
            return n;
        } catch (e) {
            fail(e);
            return null;
        } finally {
            preparing = false;
        }
    }

    function saveFile(n: SessionNote) {
        downloadNote(n.note, n.choice.label);
        downloaded = true;
        saved = true;
    }

    // Copy (owner's decision 2026-11-24, after the risk was explained): only on a click; the page
    // then says the clipboard can be read by other apps and synced between devices (FE19).
    let noteCopied = $state(false);
    let copiedOnce = $state(false);
    let copyFailed = $state(false);
    async function copyNote() {
        const n = await ensureNote();
        if (!n) return;
        copyFailed = false;
        try {
            await navigator.clipboard.writeText(n.note);
            noteCopied = true;
            copiedOnce = true;
            saved = true;
            setTimeout(() => (noteCopied = false), 2000);
        } catch {
            copyFailed = true;
        }
    }

    async function download() {
        const n = await ensureNote();
        if (n) saveFile(n);
    }

    /** "I saved the note": ticking it makes the note (kept in this browser) if there is none. */
    async function tick(e: Event) {
        const box = e.currentTarget as HTMLInputElement;
        if (!box.checked) {
            saved = false;
            return;
        }
        const n = await ensureNote();
        saved = n !== null;
        box.checked = saved;
    }

    /** At least one copy of the note exists besides this page's memory. */
    const kept = $derived(keptOf(current, downloaded));

    function fail(e: unknown) {
        const raw = e instanceof Error ? e.message : String(e);
        sendErrorRaw = raw;
        sendError = plain(raw);
    }

    /** Errors in plain words; the raw text stays for developer mode. */
    function plain(raw: string): string {
        if (/reject|declin|cancel/i.test(raw)) return t('dep.errRejected');
        if (/insufficient|not enough|balance/i.test(raw)) return t('dep.errBalance', { need: approx(amount) });
        if (/timed out|timeout/i.test(raw)) return t('dep.errTimeout');
        if (raw === t('deposit.errInserting')) return raw;
        return t('dep.errGeneric');
    }

    async function deposit() {
        if (!synced || !current || !kept || !saved || sending || sent) return;
        sendError = '';
        sendErrorRaw = '';
        sending = true;
        try {
            // The pool inserts one deposit at a time and refuses (bounces) a deposit sent while
            // another insertion runs (open question 58). Check a fresh state before signing.
            // A failed re-sync must not fall back to the old state: its deposit value may be
            // stale (spec §30) and the pool may be inserting another deposit.
            if (!synced.checked.complete || Date.now() - syncedAt > 60_000) {
                if (!(await refresh())) throw new Error(t('deposit.errRecheck', { error: syncError }));
            }
            if (!synced?.checked.complete) {
                throw new Error(t('deposit.errInserting'));
            }
            body = await prover.call('depositBody', [current.note]);
            await send(synced.poolFriendly, amount, body);
            follow();
        } catch (e) {
            fail(e);
        } finally {
            sending = false;
        }
    }

    async function useLink() {
        if (!synced || !current || !kept || !saved || sending || sent) return;
        sendError = '';
        try {
            body = await prover.call('depositBody', [current.note]);
            link = await prover.call('transferLink', [synced.poolFriendly, amount, body]);
        } catch (e) {
            fail(e);
        }
    }

    async function follow() {
        if (!current || sent) return;
        void markNoteSent(current);
        sent = true;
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
        commitment = '';
        sent = false;
        ready = false;
        tracked = null;
        link = '';
        body = '';
        saved = false;
        downloaded = false;
        copiedOnce = false;
        sendError = '';
        sendErrorRaw = '';
    }
</script>

<section class="card deposit">

    {#if !sent}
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
        {#if syncError}
            <p class="error" role="alert" data-testid="deposit-error">{t('dep.errSync')}</p>
            {#if devMode.on}<p class="raw mono" data-testid="deposit-error-raw">{syncError}</p>{/if}
            <button onclick={refresh} disabled={syncing} data-testid="retry-sync">{t('deposit.retrySync')}</button>
        {/if}

        {#if synced}
            <PoolInfo {synced} {syncedAt} busy={syncing} onRefresh={refresh} />
            <div class={`privacy ${privacy}`} data-testid="anonymity-set">
                <svg viewBox="0 0 24 24" aria-hidden="true">
                    {#if privacy === 'good'}<path d="M5 12l5 5 9-10" />{:else}<path d="M12 3l10 18H2z" /><path
                            d="M12 10v5M12 18v.5"
                        />{/if}
                </svg>
                <div>
                    <strong>{t(PRIVACY_TITLE[privacy])}</strong>
                    <span class="why" data-testid={privacy === 'low' ? 'small-set' : undefined}
                        >{t(PRIVACY_TEXT[privacy], { n: deposits, word: plural(deposits, ['dep.d1', 'dep.d2', 'dep.d5']) })}</span
                    >
                </div>
            </div>

            <div class="cost" data-testid="deposit-cost">
                <span>{t('dep.costLabel')}</span>
                <strong>≈ {approx(cost)} {COIN}</strong>
            </div>
            <p class="muted cost-note" data-testid="deposit-asks">
                {t('dep.costNote', {
                    pool: approx(choice.denomination),
                    fee: approx(gas - DEPOSIT_REFUND_ABOUT),
                    amount: approx(amount),
                })}
            </p>
            <details class="more" open={devMode.on} data-testid="deposit-details">
                <summary>{t('dep.more')}</summary>
                <dl>
                    <dt>{t('deposit.summaryPool')}</dt>
                    <dd>{coins(choice.denomination)}</dd>
                    <dt>{t('deposit.summaryGas')}</dt>
                    <dd>{coins(gas.toString())}</dd>
                    <dt>{t('deposit.summaryRefund')}</dt>
                    <dd>≈ {coins(DEPOSIT_REFUND_ABOUT.toString())}</dd>
                    <dt>{t('deposit.summarySends')}</dt>
                    <dd data-testid="deposit-amount">{coins(amount)}</dd>
                    <dt>{t('deposit.summaryCost')}</dt>
                    <dd>≈ {coins(cost.toString())}</dd>
                </dl>
                <p class="muted small">{t('deposit.summaryNote')}</p>
            </details>

            <div class="note-card" data-testid="note-card">
                <div class="note-head">
                    <svg class="key" viewBox="0 0 24 24" aria-hidden="true">
                        <circle cx="8" cy="15" r="4" />
                        <path d="M11 12l8-8M16 7l2 2M14 9l2 2" />
                    </svg>
                    <h3>{t('dep.saveTitle')}</h3>
                </div>
                <p>{t('dep.saveText')}</p>
                <div class="row">
                    <button
                        class="primary"
                        onclick={download}
                        disabled={preparing || sending}
                        data-testid="download-note">{downloaded ? t('dep.downloadAgain') : t('dep.download')}</button
                    >
                    <button class="soft" onclick={copyNote} disabled={preparing || sending} data-testid="copy-note"
                        >{noteCopied ? `✓ ${t('dep.copied')}` : t('dep.copy')}</button
                    >
                </div>
                {#if copyFailed}<p class="error small">{t('dep.copyFailed')}</p>{/if}
                {#if copiedOnce}<p class="muted small" data-testid="copy-warning">{t('dep.copyWarn')}</p>{/if}
                <label class="check">
                    <input
                        type="checkbox"
                        checked={saved}
                        onchange={tick}
                        disabled={preparing || sending || !synced}
                        data-testid="confirm-saved"
                    />
                    {t('dep.savedCheck')}
                </label>
                {#if saved}<p class="saved-ok" data-testid="note-saved-ok">✓ {t('dep.savedOk')}</p>{/if}
                {#if current?.vaultId}
                    <p class="muted small" data-testid="note-saved">{t('dep.alsoInBrowser')}</p>
                {:else if current && !session.stored}
                    <p class="warn" data-testid="no-browser-copy">{t('deposit.noBrowserCopy')}</p>
                {/if}
            </div>

            <div class="go">
                <button
                    class="primary deposit-button"
                    onclick={deposit}
                    disabled={!kept || !saved || !connected || sending || syncing}
                    title={!saved ? t('dep.saveFirst') : !connected ? t('deposit.connectHint') : undefined}
                    data-testid="deposit"
                >
                    {sending ? t('deposit.confirmInWallet') : t('deposit.button', { pool: coins(choice.denomination) })}
                </button>
                {#if !saved}
                    <p class="muted small hint" data-testid="deposit-hint">{t('dep.saveFirst')}</p>
                {:else if !connected}
                    <p class="muted small hint" data-testid="deposit-hint">{t('deposit.connectHint')}</p>
                {/if}
            </div>
            {#if sendError}
                <p class="error" role="alert" data-testid="deposit-send-error">{sendError}</p>
                {#if devMode.on}<p class="raw mono">{sendErrorRaw}</p>{/if}
            {/if}
        {/if}
    {:else}
        <div class="status" data-testid="deposit-track">
            {#if ready && tracked}
                <p class="done" data-testid="deposit-ready">✓ {t('dep.added')}</p>
                <p class="done small" data-testid="deposit-refund">✓ {t('dep.refunded', { refund: approx(DEPOSIT_REFUND_ABOUT) })}</p>
            {:else}
                <p class="waiting" data-testid="deposit-sent">
                    <span class="spinner" aria-hidden="true"></span>
                    {tracked?.deposited ? t('dep.adding') : t('dep.waiting')}
                </p>
                <p class="muted small" data-testid="deposit-refund">
                    {t('dep.refundLater', { refund: approx(DEPOSIT_REFUND_ABOUT) })}
                </p>
            {/if}
            {#if trackError && devMode.on}<p class="raw mono">{trackError}</p>{/if}
            {#if synced}
                <a href={`${EXPLORER}/${synced.poolFriendly}`} target="_blank" rel="noreferrer noopener"
                    >{t('dep.explorer')}</a
                >
            {/if}
            {#if ready}<p class="muted small">{t('deposit.privacyHint')}</p>{/if}
            <div class="row">
                {#if current}
                    <button onclick={() => current && saveFile(current)} data-testid="download-again"
                        >{t('dep.downloadAgain')}</button
                    >
                {/if}
                <button class="primary" onclick={again} data-testid="deposit-again">{t('dep.newDeposit')}</button>
                {#if ready && current}
                    <button onclick={() => current && nav.toWithdraw(current)} data-testid="withdraw-deposit"
                        >{t('deposit.withdrawThis')}</button
                    >
                {/if}
            </div>
        </div>
    {/if}

    {#if devMode.on && synced}
        <div class="dev" data-testid="deposit-dev">
            <h3>{t('dev.title')}</h3>
            <dl>
                <dt>{t('dep.devValue')}</dt>
                <dd class="mono">{amount}</dd>
                <dt>{t('dep.devDenomination')}</dt>
                <dd class="mono">{choice.denomination}</dd>
                <dt>{t('dep.devGas')}</dt>
                <dd class="mono">{gas.toString()}</dd>
                <dt>{t('dep.devRefund')}</dt>
                <dd class="mono">≈ {DEPOSIT_REFUND_ABOUT.toString()}</dd>
                <dt>{t('dep.devThresholds')}</dt>
                <dd class="mono">{PRIVACY_LOW} / {PRIVACY_GOOD} · {SMALL_SET}</dd>
                {#if commitment}
                    <dt>{t('dep.devCommitment')}</dt>
                    <dd class="mono" data-testid="dev-commitment">{commitment}</dd>
                {/if}
                {#if body}
                    <dt>{t('dep.devPayload')}</dt>
                    <dd class="mono">{body}</dd>
                {/if}
            </dl>
            {#if !sent && current}
                <button onclick={useLink} disabled={!kept || !saved || sending || syncing} data-testid="show-link"
                    >{t('deposit.link')}</button
                >
            {/if}
            {#if link}
                <p class="mono" data-testid="ton-link">{link}</p>
                <button onclick={follow} disabled={sending} data-testid="follow">{t('deposit.follow')}</button>
            {/if}
        </div>
    {/if}
</section>

<style>
    /* One column as wide as the card allows, read left to right. */
    .deposit {
        padding: 24px;
        text-align: left;
    }
    .pools {
        margin: 0 0 12px;
    }
    .pools button {
        min-height: 46px;
        font-size: 1.02rem;
    }
    .pools button {
        white-space: nowrap;
    }
    /* Desktop: the five amounts in one row; narrower screens wrap or use the grid below. */
    @media (min-width: 640px) {
        .pools {
            flex-wrap: nowrap;
        }
    }
    .privacy {
        display: flex;
        gap: 10px;
        align-items: flex-start;
        margin: 12px 0 0;
        padding: 12px 14px;
        border-radius: 12px;
        text-align: left;
    }
    .privacy svg {
        flex-shrink: 0;
        width: 18px;
        height: 18px;
        margin-top: 2px;
        fill: none;
        stroke: currentColor;
        stroke-width: 2;
        stroke-linecap: round;
        stroke-linejoin: round;
    }
    .privacy strong {
        display: block;
    }
    .privacy .why {
        font-size: 0.875rem;
    }
    .privacy.low {
        background: #fdf1e5;
        color: #8a4300;
    }
    .privacy.medium {
        background: var(--warn-bg);
        color: var(--warn-fg);
    }
    .privacy.good {
        background: var(--ok-bg);
        color: var(--ok);
    }
    .cost {
        display: flex;
        justify-content: space-between;
        align-items: baseline;
        gap: 12px;
        margin: 16px 0 2px;
        font-size: 1.05rem;
    }
    .cost strong {
        white-space: nowrap;
        font-size: 1.15rem;
    }
    .cost-note {
        margin: 0;
        font-size: 0.8125rem;
    }
    .small {
        font-size: 0.85rem;
    }
    .more {
        margin: 6px 0 0;
    }
    .more summary {
        cursor: pointer;
        color: var(--accent-ink);
        font-size: 0.875rem;
        font-weight: 650;
    }
    dl {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        gap: 4px 16px;
        margin: 0.6rem 0;
    }
    dd {
        margin: 0;
        text-align: right;
        font-variant-numeric: tabular-nums;
    }
    /* Same width, radius and padding as the privacy block; a light accent border. */
    .note-card {
        margin: 16px 0;
        padding: 12px 14px;
        border: 1.5px solid color-mix(in srgb, var(--accent) 40%, transparent);
        border-radius: 12px;
        background: var(--accent-softer);
        text-align: left;
    }
    .note-card p {
        margin: 0.4rem 0 0.8rem;
    }
    .note-head {
        display: flex;
        align-items: center;
        gap: 8px;
    }
    .note-head h3 {
        margin: 0;
        font-size: 1.1rem;
    }
    .key {
        width: 24px;
        height: 24px;
        fill: none;
        stroke: var(--accent);
        stroke-width: 2;
        stroke-linecap: round;
    }
    .note-card :global(.row),
    .note-card :global(label.check) {
        justify-content: flex-start;
        font-weight: 600;
    }
    .note-card :global(.row button) {
        min-height: 44px;
    }
    .note-card :global(label.check) {
        margin-bottom: 0;
    }
    .saved-ok {
        margin: 2px 0 0 1.6rem;
        color: var(--ok);
        font-size: 0.85rem;
        font-weight: 650;
    }
    .go {
        margin: 16px 0 0;
        text-align: center;
    }
    button.soft {
        border-color: transparent;
        background: var(--accent-soft);
        color: var(--accent-ink);
    }
    button.soft:hover:not(:disabled) {
        background: #e4d8fd;
    }
    .deposit-button {
        width: 100%;
        min-height: 52px;
        font-size: 1.1rem;
    }
    .hint {
        margin: 6px 0 0;
    }
    .note-card .warn {
        text-align: left;
    }
    .status {
        display: grid;
        gap: 8px;
        justify-items: center;
        padding: 18px;
        border: 1px solid var(--line);
        border-radius: 18px;
        background: var(--accent-softer);
    }
    .status p {
        margin: 0;
    }
    .done {
        color: var(--ok);
        font-weight: 650;
    }
    .waiting {
        display: inline-flex;
        align-items: center;
        gap: 10px;
        font-weight: 650;
    }
    .spinner {
        width: 18px;
        height: 18px;
        border: 3px solid var(--track);
        border-top-color: var(--accent);
        border-radius: 50%;
        animation: spin 0.9s linear infinite;
    }
    @keyframes spin {
        to {
            rotate: 360deg;
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .spinner {
            animation-duration: 3s;
        }
    }
    .raw {
        color: var(--muted);
        font-size: 0.8rem;
    }
    .dev {
        margin-top: 1.2rem;
        padding: 14px 16px;
        border: 1px dashed var(--line);
        border-radius: 14px;
        text-align: left;
    }
    .dev h3 {
        margin: 0 0 0.4rem;
        font-size: 0.95rem;
    }
    .dev dd {
        word-break: break-all;
    }
    /* Phone: a 3-column amount grid, a tighter card and a sticky Deposit button. */
    @media (max-width: 479px) {
        .deposit {
            padding: 16px;
        }
        .pools {
            display: grid;
            grid-template-columns: repeat(3, minmax(0, 1fr));
            gap: 8px;
            margin-bottom: 12px;
        }
        .pools button {
            min-height: 44px;
            padding: 0 4px;
            font-size: 0.9375rem;
            letter-spacing: 0;
        }
    }
    /* The narrowest phones: "1000 Gram" must fit in a third of the card even in a wide fallback
       font (Linux ships DejaVu Sans, not Inter or San Francisco). */
    @media (max-width: 379px) {
        .pools {
            gap: 6px;
        }
        .pools button {
            padding: 0 2px;
            font-size: 0.875rem;
        }
    }
    @media (max-width: 479px) {
        .go {
            position: sticky;
            bottom: 0;
            z-index: 5;
            margin: 16px -16px -16px;
            padding: 12px 16px calc(12px + env(safe-area-inset-bottom));
            border-radius: 0 0 20px 20px;
            background: var(--bg);
            box-shadow: 0 -6px 16px #2317441a;
        }
        dl {
            grid-template-columns: minmax(0, 1fr);
            gap: 0;
        }
        dd {
            margin-bottom: 6px;
            text-align: left;
        }
    }
    /* Very narrow screens: the note buttons one under the other, full width. */
    @media (max-width: 359px) {
        .note-card :global(.row button) {
            width: 100%;
        }
    }
</style>
