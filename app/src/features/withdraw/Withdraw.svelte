<script lang="ts">
    // 12.4, in four steps: 1 the note (ready ones first; unfinished deposits folded away), 2 the
    // recipient (empty by default: a new wallet is the private choice), 3 a privacy check (one
    // card, one line per risk), 4 what arrives and one button. Then the same place follows the
    // withdrawal: proof in the Worker, the wallet, the network, paid. Developer mode adds the
    // nullifier hash, the root, the proof time, the payload, raw errors and "Delete all notes".
    import { onDestroy, onMount, untrack } from 'svelte';
    import { EXPLORER, RELAYERS, type PoolChoice } from '../../lib/config';
    import { NETWORK } from '../../lib/network';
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
    import { ago, plural, t, type Key } from '../../i18n/index.svelte';
    import { devMode } from '../../lib/devmode.svelte';
    import { shortAddress } from '../../lib/address';
    import { track } from '../../lib/track';
    import { approx, coins, dateTime } from '../../ui/format';
    import type { Progress } from '../../lib/worker';
    import { connector, send } from '../../lib/wallet';

    let { nav }: { nav: Nav } = $props();

    interface Warning {
        code: string;
        text: string;
    }
    interface Proof {
        body: string;
        root?: string;
        nullifierHash?: string;
        leaf?: number;
    }

    let note: string | null = $state(null);
    let choice: PoolChoice | null = $state(null);
    let synced: Synced | null = $state(null);
    let syncedAt = $state(0);
    let status: NoteStatus | null = $state(null);
    let recipient = $state('');
    let recipientCheck = 0;
    let recipientInfo: { raw: string; nonBounceable: string } | null = $state(null);
    let recipientProblem = $state('');
    let warnings: Warning[] = $state([]);
    let acknowledged = $state(false);
    // 'wallet' = the user's own wallet sends; otherwise the URL of a relayer of this build.
    let route: string = $state('wallet');
    let relayerTerms: Terms | null = $state(null);
    let relayerError = $state('');
    let progress: Progress | null = $state(null);
    let proof: Proof | null = $state(null);
    let proofMs = $state(0);
    /** After the proof: the wallet is asked to sign. */
    let signing = $state(false);
    let minValue = $state('');
    let link = $state('');
    let busy = $state(false);
    let sent = $state(false);
    let paid = $state(false);
    let paidTo = $state('');
    let paidAmount = $state('');
    let trackError = $state('');
    let error = $state('');
    let errorRaw = $state('');
    let copied = $state(false);
    let connected = $state(connector.connected);
    let walletAddress: string | null = $state(connector.wallet?.account.address ?? null);
    const abort = new AbortController();

    // Every note of this browser (this page, or the encrypted copy).
    const sessionNotes = $derived(session.notes);

    // Withdrawn in this tab: amount, time and recipient only, never the note (FE14), and only in
    // memory: a stored list would itself be a record of the user's withdrawals.
    let history: { amount: string; at: number; to: string }[] = $state([]);

    onMount(() => {
        const off = connector.onStatusChange((w) => {
            connected = w !== null;
            walletAddress = w?.account.address ?? null;
        });
        if (nav.initialNote) void load(nav.initialNote.note, nav.initialNote.choice);
        return off;
    });
    onDestroy(() => abort.abort());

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
    let depositedAt: Record<number, number | null> = $state({});
    let checkRun = 0;
    // Again whenever the list changes (the encrypted notes load after the screen, a deposit adds one).
    $effect(() => {
        void session.notes.length;
        untrack(() => void checkNotes());
    });

    const badgeOfNote = (n: SessionNote): Badge => badges[n.createdAt] ?? 'checking';
    const UNFINISHED: Badge[] = ['notSent', 'notDeposited'];
    const main = $derived(sessionNotes.filter((n) => !UNFINISHED.includes(badgeOfNote(n)) && badgeOfNote(n) !== 'spent'));
    const unfinished = $derived(sessionNotes.filter((n) => UNFINISHED.includes(badgeOfNote(n))));
    const spentNotes = $derived(sessionNotes.filter((n) => badgeOfNote(n) === 'spent'));
    const indexOf = (n: SessionNote) => sessionNotes.indexOf(n);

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
                    const st = (await noteStatus(n.note, c, s)).status;
                    badges[n.createdAt] = badgeOf(n, st);
                    depositedAt[n.createdAt] = st.depositUtime;
                } catch {
                    badges[n.createdAt] = 'unknown';
                }
            }
        }
        // One note ready to withdraw and none chosen: choose it.
        const ready = session.notes.filter((n) => badges[n.createdAt] === 'ready');
        if (run === checkRun && ready.length === 1 && !note && !busy && !sent) void load(ready[0]!.note, ready[0]!.choice);
    }

    function fail(e: unknown) {
        const raw = e instanceof Error ? e.message : String(e);
        errorRaw = raw;
        error = plain(raw);
    }

    /** Errors in plain words; the raw text stays for developer mode. */
    function plain(raw: string): string {
        if (/reject|declin|cancel/i.test(raw)) return t('wd.errRejected');
        if (/insufficient|not enough|balance/i.test(raw)) return t('wd.errBalance');
        if (/timed out|timeout|toncenter/i.test(raw)) return t('wd.errNetwork');
        if (/^note|not a note|unknown pool|pool/i.test(raw) && !note) return t('wd.errFile');
        return t('wd.errGeneric');
    }

    async function load(n: string, c: PoolChoice) {
        error = '';
        errorRaw = '';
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
        errorRaw = '';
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

    /** A user-friendly address made for the other network (its test-only flag does not match the
     * page's network): refused, so testnet coins never go to a mainnet form and the reverse. */
    function otherNetworkFriendly(a: string): boolean {
        if (!/^[A-Za-z0-9_+/-]{48}$/.test(a)) return false;
        const first = atob(a.slice(0, 4).replace(/-/g, '+').replace(/_/g, '/')).charCodeAt(0);
        const testOnly = (first & 0x80) !== 0;
        return testOnly !== (NETWORK === 'testnet');
    }

    async function checkRecipient() {
        const check = ++recipientCheck;
        link = '';
        warnings = [];
        acknowledged = false;
        proof = null;
        recipientInfo = null;
        recipientProblem = '';
        const r = recipient.trim();
        if (!note || !synced || !r) return;
        if (otherNetworkFriendly(r)) {
            recipientProblem = NETWORK === 'testnet' ? t('wd.mainnetAddress') : t('wd.testnetAddress');
            return;
        }
        try {
            error = '';
            const address = await prover.json<{ raw: string; nonBounceable: string }>('addressInfo', [r]);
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
        } catch {
            if (check === recipientCheck) recipientProblem = t('wd.badAddress');
        }
    }

    // Step 3: the warnings as one checklist. "Your wallet sends" and "the recipient is the sender"
    // are one risk, said once.
    type Level = 'bad' | 'warn';
    interface Item {
        code: string;
        level: Level;
        line: string;
        more: string;
    }
    const has = (code: string) => warnings.some((w) => w.code === code);
    const items = $derived(checklist(warnings, status));
    function checklist(ws: Warning[], st: NoteStatus | null): Item[] {
        const out: Item[] = [];
        const more = (code: string) => warningText(ws.find((w) => w.code === code)!);
        if (has('recipient-is-depositor'))
            out.push({
                code: 'recipient-is-depositor',
                level: 'bad',
                line: t('wd.riskDepositor'),
                more: more('recipient-is-depositor'),
            });
        if (has('own-wallet') || has('recipient-is-sender')) {
            const same = has('recipient-is-sender');
            out.push({
                code: same ? 'recipient-is-sender' : 'own-wallet',
                level: 'bad',
                line: same ? t('wd.riskSameWallet') : t('wd.riskOwnWallet'),
                more: [has('own-wallet') ? more('own-wallet') : '', same ? more('recipient-is-sender') : '']
                    .filter(Boolean)
                    .join(' '),
            });
        }
        if (has('recent-deposit')) {
            const left = st?.depositUtime ? Math.max(0, st.depositUtime + 86_400 - Math.floor(Date.now() / 1000)) : 0;
            out.push({
                code: 'recent-deposit',
                level: 'warn',
                line: t('wd.riskRecent', { h: Math.floor(left / 3600), m: Math.floor((left % 3600) / 60) }),
                more: more('recent-deposit'),
            });
        }
        if (has('small-set')) {
            const n = synced?.checked.deposits ?? 0;
            out.push({
                code: 'small-set',
                level: 'warn',
                line: t('wd.riskSmall', { n, word: plural(n, ['dep.d1', 'dep.d2', 'dep.d5']) }),
                more: t('wd.riskSmallMore'),
            });
        }
        for (const w of ws)
            if (!['recipient-is-depositor', 'own-wallet', 'recipient-is-sender', 'recent-deposit', 'small-set', 'relayer-sees-ip'].includes(w.code))
                out.push({ code: w.code, level: 'warn', line: warningText(w), more: '' });
        return out;
    }
    const red = $derived(items.some((i) => i.level === 'bad'));
    const level = $derived(red ? 'low' : items.length > 0 ? 'medium' : 'good');
    const LEVEL: Record<string, Key> = { low: 'wd.levelLow', medium: 'wd.levelMedium', good: 'wd.levelGood' };
    /** Red risks need "I understand"; none or only yellow ones do not. */
    const cleared = $derived(!red || acknowledged);
    let openItem: string | null = $state(null);

    /** Proof for the current recipient, against a fresh sync (current root only). */
    async function prove(): Promise<Proof> {
        if (!note || !choice || !recipientInfo) throw new Error(t('withdraw.errPick'));
        progress = { phase: 'sync' };
        const started = performance.now();
        synced = await syncPool(choice);
        syncedAt = Date.now();
        // The fee follows gas prices (spec §30): the terms are checked again against this sync,
        // so the proof binds the fee the relayer asks right now.
        if (viaRelayer && relayerTerms) relayerTerms = await terms(relayerTerms.url, synced.pool, synced.relayerFee);
        minValue = synced.withdrawMinValue;
        const base = [note, synced.snapshot, synced.pool, synced.nextIndex, synced.root, recipientInfo.raw];
        const p =
            viaRelayer && relayerTerms
                ? await prover.json<Proof>(
                      'proveWithdrawVia',
                      [...base, relayerTerms.relayer, relayerTerms.fee],
                      (x) => (progress = x),
                  )
                : await prover.json<Proof>('proveWithdraw', base, (x) => (progress = x));
        proofMs = Math.round(performance.now() - started);
        return p;
    }

    async function withdraw() {
        if (busy || sent || !cleared || !synced || !recipientInfo) return;
        busy = true;
        error = '';
        errorRaw = '';
        try {
            if (viaRelayer && !relayerTerms) throw new Error(t('withdraw.errRelayer'));
            proof = await prove();
            progress = null;
            signing = true;
            if (viaRelayer && relayerTerms) await submit(relayerTerms.url, synced.pool, proof.body);
            else await send(synced.poolFriendly, minValue, proof.body);
            follow();
        } catch (err) {
            fail(err);
        } finally {
            busy = false;
            signing = false;
            progress = null;
        }
    }

    async function useLink() {
        if (busy || sent || !cleared || !synced || !recipientInfo) return;
        busy = true;
        error = '';
        errorRaw = '';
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
            paidTo = recipientInfo?.nonBounceable ?? '';
            paidAmount = payout;
            history = [...history, { amount: payout, at: Date.now(), to: paidTo }];
            // A kept note links this withdrawal to its deposit (FE14): gone from memory and storage.
            void forget(n);
            note = null;
            void checkNotes();
        }
    }

    function another() {
        sent = false;
        paid = false;
        recipient = '';
        recipientInfo = null;
        warnings = [];
        proof = null;
        status = null;
        synced = null;
        choice = null;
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

    async function copyAddress() {
        if (!recipientInfo) return;
        try {
            await navigator.clipboard.writeText(recipientInfo.nonBounceable);
            copied = true;
            setTimeout(() => (copied = false), 1500);
        } catch {
            copied = false;
        }
    }

    // Deleting asks on the page itself, not with window.confirm(): a browser that blocks the
    // page's dialogs, or a wallet's in-app browser without them, answers "no" at once, and the
    // button seemed dead.
    let askDelete: number | null = $state(null);
    let askDeleteAll = $state(false);
    let deleteWord = $state('');

    /** A note being withdrawn right now cannot be deleted; any other can, also during a sync. */
    function locked(n: SessionNote): boolean {
        return sent && !paid && n.note === note;
    }

    async function removeSaved(n: SessionNote) {
        askDelete = null;
        if (n.note === note) {
            note = null;
            status = null;
            synced = null;
        }
        await forget(n.note);
    }

    async function removeAllSaved() {
        if (deleteWord.trim().toLowerCase() !== t('wd.deleteWord')) return;
        askDeleteAll = false;
        deleteWord = '';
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
    const PHASES: Progress['phase'][] = ['sync', 'key', 'check', 'prove'];
</script>

{#snippet noteRow(n: SessionNote, removable: boolean)}
    {@const i = indexOf(n)}
    {@const b = badgeOfNote(n)}
    <li class:selected={n.note === note}>
        <button
            class="pick"
            onclick={() => load(n.note, n.choice)}
            disabled={busy || (sent && !paid) || b !== 'ready'}
            aria-pressed={n.note === note}
            data-testid={`session-note-${i}`}
        >
            <span class="amount">{coins(n.choice.denomination)}</span>
            <span class="when"
                >{dateTime(n.createdAt)}{#if depositedAt[n.createdAt]}
                    · {t('wd.depositedAgo', { ago: ago(depositedAt[n.createdAt] ?? null) })}{/if}</span
            >
            <span class={`badge ${b}`} data-testid={`note-badge-${i}`}>{t(BADGE[b])}</span>
        </button>
        {#if removable}
            <button
                class="del"
                onclick={() => (askDelete = askDelete === n.createdAt ? null : n.createdAt)}
                disabled={locked(n)}
                title={t('withdraw.deleteOne')}
                aria-label={t('withdraw.deleteOne')}
                aria-expanded={askDelete === n.createdAt}
                data-testid={`forget-note-${i}`}>✕</button
            >
        {/if}
    </li>
    {#if askDelete === n.createdAt}
        <li class="ask" data-testid={`ask-delete-${i}`}>
            <div role="alertdialog" aria-label={t('withdraw.deleteOne')}>
                <p>
                    <strong
                        >{b === 'ready' || b === 'pending'
                            ? t('wd.deleteReady', { amount: coins(n.choice.denomination) })
                            : t('wd.deleteUnfinished')}</strong
                    >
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
{/snippet}

<section class="card withdraw">

    {#if !sent}
        <!-- Step 1: the note. -->
        <h3 class="step"><span>1</span>{t('wd.step1')}</h3>
        {#if main.length > 0}
            <ul class="notes">
                {#each main as n (n.createdAt)}
                    {@render noteRow(n, true)}
                {/each}
            </ul>
        {:else}
            <p class="muted">{t('wd.noReady')}</p>
        {/if}
        {#if unfinished.length > 0}
            <details class="fold" data-testid="unfinished">
                <summary data-testid="unfinished-toggle">{t('wd.unfinished', { n: unfinished.length })}</summary>
                <p class="muted small">{t('wd.unfinishedText')}</p>
                <ul class="notes">
                    {#each unfinished as n (n.createdAt)}
                        {@render noteRow(n, true)}
                    {/each}
                </ul>
            </details>
        {/if}
        {#if session.unreadable > 0}
            <p class="warn" data-testid="unreadable-notes">{t('withdraw.unreadable', { n: session.unreadable })}</p>
        {/if}
        <div class="file">
            <FilePick onchange={onFile} disabled={busy} testid="withdraw-file" />
        </div>
        {#if busy && !status}
            <p class="muted" role="status" data-testid="withdraw-sync">
                {note ? t('withdraw.checking') : t('withdraw.reading')}
            </p>
            <SyncProgress />
        {/if}
        {#if synced}<PoolInfo {synced} {syncedAt} {busy} onRefresh={refresh} />{/if}

        {#if status && synced}
            {#if !status.deposited}
                <p class="error" data-testid="withdraw-status">{t('withdraw.notDeposited')}</p>
                <button onclick={refresh} disabled={busy} data-testid="recheck">{t('withdraw.recheck')}</button>
            {:else if status.spent}
                <p class="error" data-testid="withdraw-status">{t('withdraw.spent')}</p>
            {:else if status.pending}
                <p class="warn" data-testid="withdraw-status">{t('withdraw.pending')}</p>
                <button onclick={refresh} disabled={busy} data-testid="recheck">{t('withdraw.recheck')}</button>
            {:else}
                <p class="muted small" data-testid="withdraw-status">
                    {devMode.on
                        ? t('withdraw.ready', {
                              leaf: status.leaf ?? '',
                              ago: ago(status.depositUtime),
                              amount: tonAmount(synced.denomination),
                          })
                        : t('withdraw.readySimple', {
                              ago: ago(status.depositUtime),
                              amount: tonAmount(synced.denomination),
                          })}
                </p>

                <!-- Step 2: the recipient. -->
                <h3 class="step"><span>2</span>{t('wd.step2')}</h3>
                <label for="recipient" class="label">{t('withdraw.recipient')}</label>
                <div class="address">
                    <input
                        id="recipient"
                        type="text"
                        placeholder={t('wd.placeholder')}
                        bind:value={recipient}
                        disabled={busy}
                        oninput={checkRecipient}
                        autocomplete="off"
                        spellcheck="false"
                        data-testid="recipient"
                    />
                    {#if walletAddress}
                        <button class="link" onclick={useWallet} disabled={busy} data-testid="use-wallet"
                            >{t('withdraw.myWallet')}</button
                        >
                    {/if}
                </div>
                <p class="muted small">{t('wd.recipientHint')}</p>
                {#if recipientProblem}<p class="error" data-testid="recipient-problem">{recipientProblem}</p>{/if}
                {#if recipient.trim() && !recipientInfo && !recipientProblem}
                    <p class="muted small">{t('withdraw.checkingAddress')}</p>
                {/if}

                {#if recipientInfo}
                    <!-- Step 3: privacy. -->
                    <h3 class="step"><span>3</span>{t('wd.step3')}</h3>
                    <div class={`privacy ${level}`} data-testid="privacy-card">
                        <strong data-testid="privacy-level">{t(LEVEL[level]!)}</strong>
                        {#if items.length === 0}
                            <p class="small">{t('wd.allGood')}</p>
                        {/if}
                        <ul class="checklist">
                            {#each items as it (it.code)}
                                <li class={it.level} data-testid={`warning-${it.code}`}>
                                    <span class="mark" aria-hidden="true">{it.level === 'bad' ? '✕' : '!'}</span>
                                    <span class="line">{it.line}</span>
                                    {#if it.more}
                                        <button
                                            class="info"
                                            aria-expanded={openItem === it.code}
                                            aria-label={t('wd.why')}
                                            onclick={() => (openItem = openItem === it.code ? null : it.code)}
                                            >i</button
                                        >
                                    {/if}
                                    {#if openItem === it.code}<p class="more small">{it.more}</p>{/if}
                                </li>
                            {/each}
                        </ul>
                        <details class="bridge small">
                            <summary>{viaRelayer ? t('wd.relayerLine') : t('wd.bridgeLine')}</summary>
                            <p>{viaRelayer ? t('warn.relayer-sees-ip') : t('wd.bridgeMore')}</p>
                        </details>
                        {#if red}
                            <label class="check">
                                <input type="checkbox" bind:checked={acknowledged} data-testid="acknowledge" />
                                {t('wd.ack')}
                            </label>
                        {/if}
                    </div>

                    <!-- Who sends: shown when there is a choice (a relayer), or in developer mode. -->
                    {#if devMode.on || RELAYERS.length > 0}<fieldset>
                            <legend>{t('withdraw.sentBy')}</legend>
                            <label class="check"
                                ><input
                                    type="radio"
                                    value="wallet"
                                    bind:group={route}
                                    onchange={pickRoute}
                                    disabled={busy}
                                />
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

                    <!-- Step 4: what arrives, and the button. -->
                    <h3 class="step"><span>4</span>{t('wd.step4')}</h3>
                    <p class="summary" data-testid="payout">
                        {t('wd.youGet', { amount: approx(payout, 3) })}
                        <span class="mono addr" title={recipientInfo.nonBounceable}
                            >{shortAddress(recipientInfo.nonBounceable)}</span
                        >
                        <button class="link" onclick={copyAddress} data-testid="copy-recipient"
                            >{copied ? t('wallet.copied') : t('wd.copy')}</button
                        >
                        ·
                        {viaRelayer && relayerTerms
                            ? t('wd.feeRelayer', { fee: approx(relayerTerms.fee) })
                            : t('wd.feeWallet', { fee: minValue ? approx(minValue) : '0.04' })}
                    </p>
                    <div class="row">
                        <button
                            class="primary big"
                            onclick={withdraw}
                            disabled={busy || !cleared || (viaRelayer ? !relayerTerms : !connected)}
                            data-testid="withdraw"
                            >{busy ? t('withdraw.working') : t('withdraw.button', { amount: approx(payout, 3) })}</button
                        >
                    </div>
                    {#if !viaRelayer && !connected}<p class="muted small">{t('withdraw.connectHint')}</p>{/if}
                    {#if progress || signing}
                        <div class="status" data-testid="withdraw-progress">
                            {#if signing}
                                <p class="waiting"><span class="spinner" aria-hidden="true"></span>{t('wd.confirmWallet')}</p>
                            {:else if progress}
                                <p class="waiting">
                                    <span class="spinner" aria-hidden="true"></span>{t('wd.proving')}
                                </p>
                                <progress
                                    max={PHASES.length}
                                    value={PHASES.indexOf(progress.phase) +
                                        (progress.phase === 'key' && progress.total
                                            ? (progress.loaded ?? 0) / progress.total
                                            : 0.5)}
                                ></progress>
                                <p class="muted small" data-testid="progress">{progressText(progress)}</p>
                            {/if}
                        </div>
                    {/if}
                    {#if progress?.phase === 'sync'}<SyncProgress />{/if}
                    {#if proof && !progress && !signing && !sent}
                        <p class="ok small" data-testid="proof-ready">{t('withdraw.proofReady')}</p>
                    {/if}
                {/if}
            {/if}
        {/if}
    {:else}
        <div class="status" class:done={paid} data-testid="withdraw-track">
            {#if paid}
                <p class="done-line" data-testid="withdraw-paid">
                    ✓ {t('wd.paid', { amount: approx(paidAmount, 3) })}
                    <span class="mono" title={paidTo}>{shortAddress(paidTo)}</span>
                </p>
                <a href={`${EXPLORER}/${paidTo}`} target="_blank" rel="noreferrer noopener">{t('withdraw.recipientExplorer')}</a>
                <span class="muted small">{t('withdraw.explorerNote')}</span>
                <button class="primary" onclick={another} data-testid="withdraw-another">{t('wd.another')}</button>
            {:else}
                <p class="waiting" data-testid="withdraw-sent">
                    <span class="spinner" aria-hidden="true"></span>{t('wd.waitingNetwork')}
                </p>
                <p class="muted small" data-testid="withdraw-waiting">
                    {devMode.on ? t('withdraw.waitingPool') : t('withdraw.waitingPoolSimple')}
                </p>
            {/if}
            {#if trackError && devMode.on}<p class="raw mono">{trackError}</p>{/if}
        </div>
    {/if}

    {#if error}
        <p class="error" role="alert" data-testid="withdraw-error">{error}</p>
        {#if devMode.on}<p class="raw mono" data-testid="withdraw-error-raw">{errorRaw}</p>{/if}
        {#if note && !synced}
            <button onclick={refresh} disabled={busy} data-testid="retry-withdraw-sync">{t('withdraw.retrySync')}</button>
        {/if}
    {/if}

    {#if history.length > 0 || spentNotes.length > 0}
        <details class="fold" data-testid="history">
            <summary>{t('wd.history', { n: history.length + spentNotes.length })}</summary>
            <ul class="notes">
                {#each history as h (h.at)}
                    <li class="past">
                        <span>{coins(h.amount)} · {dateTime(h.at)}</span>
                        <span class="badge spent">{t('withdraw.badgeSpent')}</span>
                    </li>
                {/each}
                {#each spentNotes as n (n.createdAt)}
                    {@render noteRow(n, true)}
                {/each}
            </ul>
        </details>
    {/if}

    {#if devMode.on}
        <div class="dev" data-testid="withdraw-dev">
            <h3>{t('dev.title')}</h3>
            <dl>
                {#if synced}
                    <dt>{t('wd.devRoot')}</dt>
                    <dd class="mono">{synced.root}</dd>
                {/if}
                {#if proof?.nullifierHash}
                    <dt>{t('wd.devNullifier')}</dt>
                    <dd class="mono" data-testid="dev-nullifier">{proof.nullifierHash}</dd>
                {/if}
                {#if proofMs}
                    <dt>{t('wd.devProofTime')}</dt>
                    <dd class="mono">{(proofMs / 1000).toFixed(1)} s</dd>
                {/if}
                {#if proof}
                    <dt>{t('dep.devPayload')}</dt>
                    <dd class="mono">{proof.body}</dd>
                {/if}
            </dl>
            {#if recipientInfo && !viaRelayer && !sent}
                <button onclick={useLink} disabled={busy || !cleared} data-testid="withdraw-link">{t('withdraw.link')}</button>
            {/if}
            {#if link}
                <p class="mono">{link}</p>
                <button onclick={follow} disabled={busy}>{t('withdraw.followLink')}</button>
            {/if}
            {#if sessionNotes.length > 0}
                <button class="small danger-outline" onclick={() => (askDeleteAll = !askDeleteAll)} data-testid="forget-all"
                    >{t('withdraw.deleteAll')}</button
                >
                {#if askDeleteAll}
                    <div class="ask" role="alertdialog" data-testid="ask-delete-all">
                        <p>
                            <strong>{t('withdraw.deleteConfirmAll', { n: session.notes.length })}</strong>
                            {t('withdraw.deleteWarning')}
                        </p>
                        <label class="label" for="delete-word">{t('wd.typeWord', { word: t('wd.deleteWord') })}</label>
                        <input id="delete-word" type="text" bind:value={deleteWord} data-testid="delete-word" />
                        <div class="row">
                            <button
                                class="danger"
                                onclick={removeAllSaved}
                                disabled={deleteWord.trim().toLowerCase() !== t('wd.deleteWord')}
                                data-testid="confirm-delete-all">{t('withdraw.deleteYes')}</button
                            >
                            <button onclick={() => (askDeleteAll = false)}>{t('withdraw.deleteNo')}</button>
                        </div>
                    </div>
                {/if}
            {/if}
        </div>
    {/if}
</section>

<style>
    .withdraw {
        text-align: left;
    }
    .step {
        display: flex;
        align-items: center;
        gap: 8px;
        margin: 18px 0 8px;
        font-size: 1rem;
    }
    .step:first-of-type {
        margin-top: 0;
    }
    .step span {
        display: inline-grid;
        place-items: center;
        width: 24px;
        height: 24px;
        border-radius: 50%;
        background: var(--accent-soft);
        color: var(--accent-ink);
        font-size: 0.8rem;
    }
    .notes {
        display: grid;
        gap: 6px;
        margin: 0 0 8px;
        padding: 0;
        list-style: none;
    }
    .notes li {
        display: flex;
        gap: 6px;
    }
    .notes li.past {
        justify-content: space-between;
        align-items: center;
        padding: 0.5rem 0.8rem;
        color: var(--muted);
    }
    .pick {
        display: grid;
        grid-template-columns: auto 1fr auto;
        align-items: center;
        gap: 4px 10px;
        flex: 1;
        min-width: 0;
        padding: 0.6rem 0.8rem;
        text-align: left;
        color: var(--fg);
        font-weight: 650;
    }
    .pick:disabled {
        opacity: 0.75;
        cursor: default;
    }
    .pick[aria-pressed='true'] {
        border-color: var(--accent);
        background: var(--accent-softer);
        opacity: 1;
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
    }
    .ask p {
        margin: 0 0 0.6rem;
    }
    button.danger {
        background: var(--bad);
        border-color: var(--bad);
        color: #fff;
    }
    button.danger:hover:not(:disabled) {
        background: #8f1c13;
    }
    button.danger-outline {
        color: var(--bad);
    }
    .fold {
        margin: 6px 0 10px;
    }
    .fold summary {
        cursor: pointer;
        color: var(--accent-ink);
        font-weight: 650;
        font-size: 0.9rem;
    }
    .file {
        margin: 8px 0 4px;
    }
    .label {
        display: block;
        margin-bottom: 4px;
        font-weight: 650;
    }
    .address {
        display: flex;
        flex-wrap: wrap;
        gap: 6px 10px;
        align-items: center;
    }
    .address input {
        flex: 1 1 260px;
        min-width: 0;
    }
    button.link {
        padding: 0;
        border: 0;
        background: none;
        color: var(--accent);
        font-weight: 600;
        font-size: 0.9rem;
        text-decoration: underline;
        text-underline-offset: 3px;
    }
    button.link:hover:not(:disabled) {
        background: none;
    }
    .small {
        font-size: 0.85rem;
    }
    .privacy {
        padding: 12px 14px;
        border-radius: 14px;
    }
    .privacy.low {
        background: #fdecee;
    }
    .privacy.low > strong {
        color: var(--bad);
    }
    .privacy.medium {
        background: var(--warn-bg);
    }
    .privacy.medium > strong {
        color: var(--warn-fg);
    }
    .privacy.good {
        background: var(--ok-bg);
    }
    .privacy.good > strong {
        color: var(--ok);
    }
    .privacy p {
        margin: 4px 0 0;
    }
    .checklist {
        display: grid;
        gap: 6px;
        margin: 8px 0;
        padding: 0;
        list-style: none;
    }
    .checklist li {
        display: grid;
        grid-template-columns: 20px 1fr auto;
        gap: 2px 8px;
        align-items: start;
    }
    .mark {
        display: inline-grid;
        place-items: center;
        width: 20px;
        height: 20px;
        border-radius: 50%;
        font-size: 0.75rem;
        font-weight: 800;
        color: #fff;
    }
    .checklist .bad .mark {
        background: var(--bad);
    }
    .checklist .warn .mark {
        background: #c28a00;
    }
    .checklist .more {
        grid-column: 2 / -1;
        margin: 0;
        color: var(--muted);
    }
    button.info {
        width: 22px;
        height: 22px;
        padding: 0;
        border-radius: 50%;
        font-size: 0.75rem;
        font-style: italic;
        font-family: Georgia, serif;
    }
    .bridge summary {
        cursor: pointer;
        color: var(--muted);
    }
    .bridge p {
        color: var(--muted);
    }
    .summary {
        margin: 0 0 10px;
        line-height: 1.6;
    }
    .addr {
        font-weight: 650;
    }
    fieldset {
        border: 1px solid var(--line);
        border-radius: 8px;
        margin: 0.75rem 0;
    }
    button.big {
        font-size: 1.1rem;
        padding: 0.75rem 1.6rem;
    }
    .status {
        display: grid;
        gap: 8px;
        justify-items: center;
        margin-top: 12px;
        padding: 16px;
        border: 1px solid var(--line);
        border-radius: 16px;
        background: var(--accent-softer);
        text-align: center;
    }
    .status.done {
        background: var(--ok-bg);
    }
    .status p {
        margin: 0;
    }
    .status progress {
        width: 100%;
        height: 6px;
        appearance: none;
        border: 0;
        border-radius: 3px;
        background: var(--track);
    }
    .done-line {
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
        word-break: break-all;
    }
    .dev {
        margin-top: 1.2rem;
        padding: 14px 16px;
        border: 1px dashed var(--line);
        border-radius: 14px;
    }
    .dev h3 {
        margin: 0 0 0.4rem;
        font-size: 0.95rem;
    }
    .dev dl {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        margin: 0 0 0.6rem;
    }
    .dev dd {
        margin: 0 0 6px;
        word-break: break-all;
    }
    .dev input {
        margin: 4px 0 8px;
    }
    /* Phone: the badge under the amount and the date; a tighter card. */
    @media (max-width: 479px) {
        .withdraw {
            padding: 16px;
        }
        .pick {
            grid-template-columns: auto 1fr;
        }
        .badge {
            grid-column: 1 / -1;
            justify-self: start;
        }
    }
</style>
