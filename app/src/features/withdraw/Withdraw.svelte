<script lang="ts">
    // 12.4: the note (from this page's session or a file) -> recipient address -> the warnings,
    // acknowledged -> one button: fresh sync, proof in the Worker with progress, the wallet sends
    // it, and the page follows it until the payout. A ton:// link is the alternative.
    // Relayers come with step 13.
    import { onDestroy, onMount, untrack } from 'svelte';
    import { EXPLORER, RELAYERS, type PoolChoice } from '../../lib/config';
    import { submit, terms, type Terms } from '../../lib/relayer';
    import FilePick from '../../ui/FilePick.svelte';
    import PoolInfo from '../../ui/PoolInfo.svelte';
    import SyncProgress from '../../ui/SyncProgress.svelte';
    import { tonAmount } from '../../lib/notefile';
    import { pickNote } from '../../lib/pickNote';
    import { prover } from '../../lib/prover';
    import { forget, forgetAll, session, type SessionNote } from '../../lib/session.svelte';
    import { lastSync, noteStatus, syncPool, type NoteStatus, type Synced } from '../../lib/sync';
    import type { Nav } from '../pool/actions';
    import { ago, t, type Key } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import { track } from '../../lib/track';
    import { coins, dateTime } from '../../ui/format';
    import type { Progress } from '../../lib/worker';
    import { connector, send } from '../../lib/wallet';

    let { nav }: { nav: Nav } = $props();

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
        const last = nav.initialNote ?? sessionNotes.filter((n) => n.sent).at(-1);
        if (last) void load(last.note, last.choice);
        return off;
    });

    // What each saved note is good for, worked out in this browser from the whole-pool sync
    // (nothing names a note, FE6).
    type Badge = 'checking' | 'ready' | 'pending' | 'notDeposited' | 'notSent' | 'spent' | 'unknown';
    const BADGE: Record<Badge, Key> = {
        checking: 'withdraw.badgeChecking',
        ready: 'withdraw.badgeReady',
        pending: 'withdraw.badgePending',
        notDeposited: 'withdraw.badgeNotDeposited',
        notSent: 'withdraw.badgeNotSent',
        spent: 'withdraw.badgeSpent',
        unknown: 'withdraw.badgeUnknown',
    };
    let badges: Record<number, Badge> = $state({});
    let checkRun = 0;
    // Again whenever the list changes (the encrypted notes load after the screen, a deposit adds one).
    $effect(() => {
        void session.notes.length;
        untrack(() => void checkNotes());
    });

    function badgeOf(n: SessionNote, st: NoteStatus): Badge {
        if (st.spent) return 'spent';
        if (!st.deposited) return n.sent ? 'notDeposited' : 'notSent';
        return st.pending ? 'pending' : 'ready';
    }

    async function checkNotes() {
        const run = ++checkRun;
        const list = [...session.notes];
        for (const n of list) if (!badges[n.createdAt]) badges[n.createdAt] = 'checking';
        const pools = new Map<string, SessionNote[]>();
        for (const n of list) pools.set(n.choice.denomination, [...(pools.get(n.choice.denomination) ?? []), n]);
        for (const notes of pools.values()) {
            const c = notes[0]!.choice;
            let s: Synced;
            try {
                const cached = lastSync(c);
                s = cached && Date.now() - cached.at < 60_000 ? cached.synced : await syncPool(c);
            } catch {
                for (const n of notes) badges[n.createdAt] = 'unknown';
                continue;
            }
            for (const n of notes) {
                if (run !== checkRun) return;
                try {
                    badges[n.createdAt] = badgeOf(n, (await noteStatus(n.note, c, s)).status);
                } catch {
                    badges[n.createdAt] = 'unknown';
                }
            }
        }
    }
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
                w.unshift({ code: 'relayer-sees-ip', text: t('warn.relayer-sees-ip') });
            } else if (walletAddress) {
                const own = await prover.json<{ raw: string }>('addressInfo', [walletAddress]);
                if (own.raw === address.raw) {
                    w.push({ code: 'recipient-is-sender', text: t('warn.recipient-is-sender') });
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
        if (!note || !choice || !recipientInfo) throw new Error(t('withdraw.errPick'));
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
            if (viaRelayer && !relayerTerms) throw new Error(t('withdraw.errRelayer'));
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
            void checkNotes();
        }
    }

    const WARNINGS = new Set([
        'own-wallet',
        'recipient-is-depositor',
        'recent-deposit',
        'small-set',
        'relayer-sees-ip',
        'recipient-is-sender',
    ]);

    /** A warning in the page's language (the Rust text stays as the fallback for unknown codes). */
    function warningText(w: Warning): string {
        if (!WARNINGS.has(w.code)) return w.text;
        return t(`warn.${w.code}` as Key, { n: synced?.checked.deposits ?? '' });
    }

    // Deleting asks on the page itself, not with window.confirm(): a browser that blocks the
    // page's dialogs, or a wallet's in-app browser without them, answers "no" at once, and the
    // button seemed dead.
    let askDelete: number | null = $state(null);
    let askDeleteAll = $state(false);

    /** A note being withdrawn right now cannot be deleted; any other can, also during a sync. */
    function locked(n: SessionNote): boolean {
        return sent && !paid && n.note === note;
    }

    async function removeSaved(n: SessionNote) {
        askDelete = null;
        if (n.note === note) note = null;
        await forget(n.note);
    }

    async function removeAllSaved() {
        askDeleteAll = false;
        note = null;
        await forgetAll();
    }

    function progressText(p: Progress): string {
        if (p.phase === 'key') {
            const mb = (n: number) => (n / 1e6).toFixed(1);
            return p.total
                ? t('withdraw.progressKey', { loaded: mb(p.loaded ?? 0), total: mb(p.total) })
                : t('withdraw.progressKeyNoTotal');
        }
        if (p.phase === 'sync') return t('withdraw.progressSync');
        return p.phase === 'check' ? t('withdraw.progressCheck') : t('withdraw.progressProve');
    }
</script>

<section class="card withdraw">
    <h2>{t('withdraw.title')}</h2>
    {#if sessionNotes.length > 0}
        <p class="muted">{t('withdraw.kept')}</p>
        <ul class="notes">
            {#each sessionNotes as n, i (n.createdAt)}
                {@const b = badges[n.createdAt] ?? 'checking'}
                <li class:selected={n.note === note}>
                    <button
                        class="pick"
                        onclick={() => load(n.note, n.choice)}
                        disabled={busy || (sent && !paid)}
                        aria-pressed={n.note === note}
                        data-testid={`session-note-${i}`}
                    >
                        <span class="amount">{coins(n.choice.denomination)}</span>
                        <span class="when">{dateTime(n.createdAt)}</span>
                        <span class={`badge ${b}`} data-testid={`note-badge-${i}`}>{t(BADGE[b])}</span>
                    </button>
                    <button
                        class="del"
                        onclick={() => (askDelete = askDelete === n.createdAt ? null : n.createdAt)}
                        disabled={locked(n)}
                        title={t('withdraw.deleteOne')}
                        aria-label={t('withdraw.deleteOne')}
                        aria-expanded={askDelete === n.createdAt}
                        data-testid={`forget-note-${i}`}>✕</button
                    >
                </li>
                {#if askDelete === n.createdAt}
                    <li class="ask" data-testid={`ask-delete-${i}`}>
                        <div role="alertdialog" aria-label={t('withdraw.deleteOne')}>
                        <p>
                            <strong>{t('withdraw.deleteConfirmOne', { pool: coins(n.choice.denomination) })}</strong>
                            {t('withdraw.deleteWarning')}
                        </p>
                        <div class="row">
                            <button class="danger" onclick={() => removeSaved(n)} data-testid={`confirm-delete-${i}`}
                                >{t('withdraw.deleteYes')}</button
                            >
                            <button onclick={() => (askDelete = null)} data-testid={`cancel-delete-${i}`}
                                >{t('withdraw.deleteNo')}</button
                            >
                        </div>
                    </div>
                    </li>
                {/if}
            {/each}
        </ul>
        <button class="small" onclick={() => (askDeleteAll = !askDeleteAll)} disabled={sent && !paid} data-testid="forget-all"
            >{t('withdraw.deleteAll')}</button
        >
        {#if askDeleteAll}
            <div class="ask" role="alertdialog" data-testid="ask-delete-all">
                <p>
                    <strong>{t('withdraw.deleteConfirmAll', { n: session.notes.length })}</strong>
                    {t('withdraw.deleteWarning')}
                </p>
                <div class="row">
                    <button class="danger" onclick={removeAllSaved} data-testid="confirm-delete-all"
                        >{t('withdraw.deleteYes')}</button
                    >
                    <button onclick={() => (askDeleteAll = false)}>{t('withdraw.deleteNo')}</button>
                </div>
            </div>
        {/if}
    {/if}
    {#if session.unreadable > 0}
        <p class="warn" data-testid="unreadable-notes">{t('withdraw.unreadable', { n: session.unreadable })}</p>
    {/if}
    <p class="muted">{sessionNotes.length > 0 ? t('withdraw.orPick') : t('withdraw.pick')}</p>
    <FilePick onchange={onFile} disabled={busy || (sent && !paid)} testid="withdraw-file" />
    {#if busy && !status && !sent}
        <p class="muted" role="status" data-testid="withdraw-sync">
            {note ? t('withdraw.checking') : t('withdraw.reading')}
        </p>
        <SyncProgress />
    {/if}
    {#if synced}<PoolInfo {synced} {syncedAt} {busy} onRefresh={refresh} />{/if}

    {#if status && synced && !sent}
        {#if !status.deposited}
            <p class="error" data-testid="withdraw-status">{t('withdraw.notDeposited')}</p>
            <button onclick={refresh} disabled={busy} data-testid="recheck">{t('withdraw.recheck')}</button>
        {:else if status.spent}
            <p class="error" data-testid="withdraw-status">{t('withdraw.spent')}</p>
        {:else if status.pending}
            <p class="warn" data-testid="withdraw-status">{t('withdraw.pending')}</p>
            <button onclick={refresh} disabled={busy} data-testid="recheck">{t('withdraw.recheck')}</button>
        {:else}
            <p data-testid="withdraw-status">
                {devMode.on
                    ? t('withdraw.ready', {
                          leaf: status.leaf ?? '',
                          ago: ago(status.depositUtime),
                          amount: tonAmount(synced.denomination),
                      })
                    : t('withdraw.readySimple', { ago: ago(status.depositUtime), amount: tonAmount(synced.denomination) })}
            </p>
            <label for="recipient">{t('withdraw.recipient')}</label>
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
                    <button onclick={useWallet} disabled={busy} data-testid="use-wallet">{t('withdraw.myWallet')}</button>
                {/if}
            </div>
            {#if recipient.trim() && !recipientInfo && !error}<p class="muted">{t('withdraw.checkingAddress')}</p>{/if}
            {#if recipientInfo}
                <p data-testid="payout">
                    <strong>{coins(payout)}</strong>
                    {t('withdraw.goesTo')}
                    <span class="mono">{recipientInfo.nonBounceable}</span>.
                    {#if viaRelayer && relayerTerms}
                        {t('withdraw.relayerKeeps', { fee: tonAmount(relayerTerms.fee) })}
                    {:else if devMode.on}
                        {t('withdraw.walletPays', { gas: minValue ? tonAmount(minValue) : '0.043' })}
                    {:else}
                        {t('withdraw.walletPaysShort', { gas: minValue ? tonAmount(minValue) : '0.043' })}
                    {/if}
                </p>
                {#if warnings.length > 0}
                    <div class="warn">
                        <ul>
                            {#each warnings as w (w.code)}
                                <li data-testid={`warning-${w.code}`}>{warningText(w)}</li>
                            {/each}
                        </ul>
                        <label class="check">
                            <input type="checkbox" bind:checked={acknowledged} data-testid="acknowledge" />
                            {t('withdraw.ack')}
                        </label>
                    </div>
                {/if}
                <!-- Who sends: shown when there is a choice (a relayer), or in developer mode. -->
                {#if devMode.on || RELAYERS.length > 0}<fieldset>
                    <legend>{t('withdraw.sentBy')}</legend>
                    <label class="check"
                        ><input type="radio" value="wallet" bind:group={route} onchange={pickRoute} disabled={busy} />
                        {t('withdraw.myWallet')}</label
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
                            {t('withdraw.relayerRoute', { host: new URL(url).host })}</label
                        >
                    {/each}
                    {#if RELAYERS.length === 0}
                        <p class="muted">{t('withdraw.noRelayer')}</p>
                    {/if}
                    {#if viaRelayer && relayerTerms}
                        <p class="muted" data-testid="relayer-terms">
                            {#if devMode.on}
                                {t('withdraw.relayerTerms', { fee: tonAmount(relayerTerms.fee) })}
                                <span class="mono">{relayerTerms.relayerFriendly}</span>
                            {:else}
                                {t('withdraw.relayerFee', { fee: tonAmount(relayerTerms.fee) })}
                            {/if}
                        </p>
                    {/if}
                    {#if relayerError}<p class="error" data-testid="relayer-error">{relayerError}</p>{/if}
                </fieldset>{/if}
                <div class="row">
                    <button
                        class="primary big"
                        onclick={withdraw}
                        disabled={busy || !acknowledged || (viaRelayer ? !relayerTerms : !connected)}
                        data-testid="withdraw"
                        >{busy ? t('withdraw.working') : t('withdraw.button', { amount: tonAmount(payout) })}</button
                    >
                    {#if !viaRelayer && devMode.on}
                        <button onclick={useLink} disabled={busy || !acknowledged} data-testid="withdraw-link"
                            >{t('withdraw.link')}</button
                        >
                    {/if}
                </div>
                {#if !viaRelayer && !connected}<p class="muted">{t('withdraw.connectHint')}</p>{/if}
                {#if progress}<p data-testid="progress">{progressText(progress)}</p>{/if}
                {#if progress?.phase === 'sync'}<SyncProgress />{/if}
                {#if proof && !progress}<p class="ok" data-testid="proof-ready">{t('withdraw.proofReady')}</p>{/if}
                {#if link}
                    <p class="mono">{link}</p>
                    <button onclick={follow} disabled={busy}>{t('withdraw.followLink')}</button>
                {/if}
            {/if}
        {/if}
    {/if}
    {#if sent}
        <div class="track" class:done={paid} data-testid="withdraw-track">
            <strong class="ok" data-testid="withdraw-sent">{t('withdraw.sentToPool')}</strong>
            {#if paid}
                <p class="ok" data-testid="withdraw-paid">
                    {devMode.on
                        ? t('withdraw.paid', { amount: tonAmount(synced?.denomination ?? '0') })
                        : t('withdraw.paidSimple', { amount: tonAmount(synced?.denomination ?? '0') })}
                    <span class="mono">{recipientInfo?.nonBounceable}</span>.
                </p>
                {#if recipientInfo && devMode.on}
                    <a href={`${EXPLORER}/${recipientInfo.nonBounceable}`} target="_blank" rel="noreferrer noopener"
                        >{t('withdraw.recipientExplorer')}</a
                    >
                    <span class="muted">{t('withdraw.explorerNote')}</span>
                {/if}
            {:else}
                <p class="muted" data-testid="withdraw-waiting">
                    {devMode.on ? t('withdraw.waitingPool') : t('withdraw.waitingPoolSimple')}
                </p>
                <progress aria-label={t('withdraw.waitingPoolSimple')}></progress>
            {/if}
            {#if trackError}<p class="muted">{t('common.retrying', { error: trackError })}</p>{/if}
        </div>
    {/if}
    {#if error}
        <p class="error" role="alert" data-testid="withdraw-error">{error}</p>
        {#if note && !synced}
            <button onclick={refresh} disabled={busy} data-testid="retry-withdraw-sync">{t('withdraw.retrySync')}</button>
        {/if}
    {/if}
</section>

<style>
    /* One centred column, like Deposit; lists, warnings and forms read left-aligned inside it. */
    .withdraw {
        text-align: center;
    }
    .withdraw :global(.row) {
        justify-content: center;
    }
    .withdraw :global(.warn),
    .withdraw :global(label.check),
    .withdraw fieldset {
        text-align: left;
    }
    .notes {
        display: grid;
        gap: 6px;
        max-width: 30rem;
        margin: 0.5rem auto 0.75rem;
        padding: 0;
        list-style: none;
    }
    .notes li {
        display: flex;
        gap: 6px;
    }
    .pick {
        display: grid;
        grid-template-columns: auto 1fr auto;
        align-items: center;
        gap: 4px 10px;
        flex: 1;
        min-width: 0;
        padding: 0.55rem 0.8rem;
        text-align: left;
        color: var(--fg);
        font-weight: 600;
    }
    .pick[aria-pressed='true'] {
        border-color: var(--accent);
        background: var(--accent-softer);
    }
    .when {
        color: var(--muted);
        font-weight: 500;
        font-size: 0.85rem;
        font-variant-numeric: tabular-nums;
    }
    .badge {
        padding: 2px 8px;
        border-radius: 999px;
        font-size: 0.78rem;
        font-weight: 650;
        white-space: nowrap;
        background: var(--track);
        color: var(--muted);
    }
    .badge.ready {
        background: var(--ok-bg);
        color: var(--ok);
    }
    .badge.pending {
        background: var(--warn-bg);
        color: var(--warn-fg);
    }
    .badge.notDeposited,
    .badge.unknown {
        background: #fdecee;
        color: var(--bad);
    }
    .del {
        flex: 0 0 auto;
        padding: 0 0.7rem;
    }
    .ask {
        display: block;
        padding: 12px 14px;
        border-radius: 14px;
        background: #fdecee;
        color: var(--fg);
        text-align: left;
    }
    .ask p {
        margin: 0 0 0.6rem;
    }
    .ask .row {
        justify-content: flex-start;
    }
    button.danger {
        background: var(--bad);
        border-color: var(--bad);
        color: #fff;
    }
    button.danger:hover:not(:disabled) {
        background: #8f1c13;
    }
    button.small {
        font-size: 0.85rem;
        padding: 0.3rem 0.7rem;
    }
    fieldset {
        border: 1px solid var(--line);
        border-radius: 8px;
        margin: 0.75rem 0;
    }
    .track {
        display: grid;
        gap: 6px;
        justify-items: center;
        max-width: 30rem;
        margin: 1rem auto 0;
        padding: 16px;
        border: 1px solid var(--line);
        border-radius: 16px;
        background: var(--accent-softer);
    }
    .track.done {
        background: var(--ok-bg);
    }
    .track p {
        margin: 0;
    }
    .track progress {
        width: 100%;
        height: 6px;
        appearance: none;
        border: 0;
        border-radius: 3px;
        background: var(--track);
    }
    button.big {
        font-size: 1.1rem;
        padding: 0.7rem 1.4rem;
    }
    .row input {
        flex: 1 1 260px;
    }
    /* Phone: the badge goes under the amount and the date. */
    @media (max-width: 479px) {
        .pick {
            grid-template-columns: auto 1fr;
        }
        .badge {
            grid-column: 1 / -1;
            justify-self: start;
        }
    }
</style>
