<script lang="ts">
    import { onMount } from 'svelte';
    import { FAUCET } from '../lib/config';
    import { NETWORK } from '../lib/network';
    import {
        connect,
        connectAnyLink,
        connector,
        walletChoices,
        type Wallet,
        type WalletChoices,
        type WalletInfo,
    } from '../lib/wallet';
    import QrCode from '../ui/QrCode.svelte';
    import { t } from '../i18n/index.svelte';
    import { prover } from '../lib/prover';
    import { shortAddress } from '../lib/address';
    import { screen } from '../lib/media.svelte';
    import { devMode } from '../lib/devmode.svelte';

    let wallet: Wallet | null = $state(null);
    let friendly = $state('');
    let choices: WalletChoices | null = $state(null);
    /** One `tc://` link for any wallet: the QR code, or "open the wallet app" on a phone. */
    let link = $state('');
    let siteCopied = $state(false);
    let picking = $state(false);
    let waiting: { name: string; url: string | null } | null = $state(null);
    let error = $state('');
    /** The dialog's state: picking a wallet, waiting for it, connected (closes itself), failed. */
    let phase: 'pick' | 'waiting' | 'connected' | 'failed' = $state('pick');
    let mainnet = $state(false);
    let rawError = $state('');
    const session = $derived(sessionOf(link));
    function sessionOf(l: string): string {
        try {
            return l ? (new URL(l).searchParams.get('id') ?? '') : '';
        } catch {
            return '';
        }
    }
    const mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);

    function explain(message: string): string {
        if (/wrong network/i.test(message)) {
            return t('wallet.mainnet', { net: NETWORK === 'mainnet' ? 'Mainnet' : 'Testnet' });
        }
        if (/reject|declin/i.test(message)) return t('wallet.declined');
        return message;
    }

    onMount(() => {
        const off = connector.onStatusChange(
            async (w) => {
                wallet = w;
                waiting = null;
                error = '';
                friendly = w
                    ? (await prover.json<{ nonBounceable: string }>('addressInfo', [w.account.address])).nonBounceable
                    : '';
                // Connected from the dialog: say so for a second, then close it.
                if (w && picking) {
                    phase = 'connected';
                    setTimeout(() => (picking = false), 1000);
                } else picking = false;
            },
            (e) => {
                waiting = null;
                rawError = e.message;
                mainnet = /wrong network/i.test(e.message);
                error = explain(e.message);
                phase = 'failed';
            },
        );
        connector.restoreConnection().catch(() => {});
        return off;
    });

    // Inside a wallet's browser: that wallet only. A wallet extension in this browser: offered
    // first, a QR code on request. Otherwise the QR code (computer) or the app link (phone).
    // Inside a wallet's browser: that wallet only. A computer: the QR code next to the list of
    // wallets. A phone: the list only, each opening its app.
    async function pick() {
        error = '';
        rawError = '';
        mainnet = false;
        link = '';
        waiting = null;
        phase = 'pick';
        try {
            choices = await walletChoices();
            picking = true;
            if (choices.embedded) choose(choices.embedded);
            else if (!mobile) showLink();
        } catch (e) {
            rawError = e instanceof Error ? e.message : String(e);
            error = t('wallet.failed');
        }
    }

    function showLink() {
        if (!choices) return;
        error = '';
        waiting = null;
        try {
            link = connectAnyLink(choices.remote);
            phase = 'waiting';
        } catch (e) {
            rawError = e instanceof Error ? e.message : String(e);
            error = t('wallet.failed');
        }
    }

    /** The address of this page, to paste into a wallet's in-app browser. Only on a click. */
    async function copySite() {
        try {
            await navigator.clipboard.writeText(window.location.href.split('#')[0]!);
            siteCopied = true;
            setTimeout(() => (siteCopied = false), 1500);
        } catch {
            error = t('wallet.copyFailed');
        }
    }

    // Connected: a click on the address copies it (wide screens) or opens the wallet menu
    // (phones, < 480 px): copy, disconnect. Nothing is copied without a click.
    let menuOpen = $state(false);
    let copied = $state(false);
    let copyFailed = $state(false);
    let bar: HTMLElement | undefined = $state();
    let copiedTimer: ReturnType<typeof setTimeout> | undefined;

    async function copy() {
        menuOpen = false;
        copyFailed = false;
        if (!friendly) return;
        clearTimeout(copiedTimer);
        try {
            await navigator.clipboard.writeText(friendly);
            copied = true;
        } catch {
            copied = false;
            copyFailed = true;
        }
        copiedTimer = setTimeout(() => ((copied = false), (copyFailed = false)), 1500);
    }

    function onAddress() {
        if (screen.narrow) menuOpen = !menuOpen;
        else void copy();
    }

    function disconnect() {
        menuOpen = false;
        void connector.disconnect();
    }

    function outside(e: PointerEvent) {
        if (menuOpen && bar && !bar.contains(e.target as Node)) menuOpen = false;
    }

    function choose(w: WalletInfo) {
        error = '';
        link = '';
        try {
            const url = connect(w);
            waiting = { name: w.name, url };
            phase = 'waiting';
            // A wallet app: open it right away (this click is the user's gesture).
            if (url) window.open(url, '_blank', 'noopener,noreferrer');
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }
</script>

<div class="bar" data-testid="wallet-bar" bind:this={bar}>
    {#if wallet}
        <button
            class="connected"
            title={friendly}
            aria-label={t('wallet.connectedAs', { address: friendly })}
            aria-haspopup={screen.narrow ? 'menu' : undefined}
            aria-expanded={screen.narrow ? menuOpen : undefined}
            onclick={onAddress}
            data-testid="wallet-pill"
        >
            <i aria-hidden="true"></i>
            <span class="mono" data-testid="wallet-address">{shortAddress(friendly)}</span>
            {#if screen.narrow}<span class="caret" aria-hidden="true">▾</span>{/if}
        </button>
        {#if !screen.narrow}
            <button onclick={disconnect} data-testid="wallet-disconnect">{t('wallet.disconnect')}</button>
        {:else if menuOpen}
            <div class="menu" role="menu" aria-label={t('wallet.menu')} data-testid="wallet-menu">
                <p class="full mono">{friendly}</p>
                <button role="menuitem" onclick={copy} data-testid="wallet-copy">{t('wallet.copy')}</button>
                <button role="menuitem" onclick={disconnect} data-testid="wallet-disconnect"
                    >{t('wallet.disconnect')}</button
                >
            </div>
        {/if}
        {#if copied}<span class="note" role="status" data-testid="wallet-copied">{t('wallet.copied')}</span>{/if}
        {#if copyFailed}<span class="note bad" role="status">{t('wallet.copyFailed')}</span>{/if}
    {:else}
        <button class="primary" onclick={pick} data-testid="connect"
            >{screen.narrow ? t('wallet.connectShort') : t('wallet.connect')}</button
        >
    {/if}
</div>
<svelte:window
    onpointerdown={outside}
    onkeydown={(e) => e.key === 'Escape' && ((picking = false), (menuOpen = false))}
/>
{#if picking}
    <div class="backdrop" role="presentation" onclick={() => (picking = false)}></div>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="wallet-title">
        <div class="top">
            <h2 id="wallet-title">{t('wallet.title')}</h2>
            <button
                class="close"
                onclick={() => (picking = false)}
                aria-label={t('wallet.close')}
                data-testid="wallet-close">×</button
            >
        </div>
        <p class="net"><span>{NETWORK === 'mainnet' ? t('net.mainnet') : t('wallet.testnetBadge')}</span></p>

        {#if phase === 'connected'}
            <p class="state ok" role="status" data-testid="wallet-connected">
                ✓ {t('wallet.connectedShort', { address: shortAddress(friendly) })}
            </p>
        {:else if phase === 'failed'}
            <div class="state bad" role="alert">
                <p data-testid="wallet-error">{error}</p>
                {#if mainnet}
                    <details class="how">
                        <summary>{t('wallet.mainnetHow')}</summary>
                        <p>{t('wallet.mainnetSteps', { net: NETWORK === 'mainnet' ? 'Mainnet' : 'Testnet' })}</p>
                    </details>
                {/if}
                <button class="primary" onclick={pick} data-testid="wallet-retry">{t('wallet.retry')}</button>
            </div>
        {:else if choices?.embedded}
            <div class="state" role="status">
                <p>
                    <span class="spinner" aria-hidden="true"></span>
                    {t('wallet.approveEmbedded', { name: waiting?.name ?? choices.embedded.name })}
                </p>
            </div>
        {:else if choices}
            <div class="pickers" class:split={!mobile && link}>
                {#if !mobile && link}
                    <div class="qrbox">
                        <QrCode text={link} label={t('wallet.qrTitle')} testid="wallet-qr" />
                        <p class="muted small">{t('wallet.scan')}</p>
                    </div>
                {/if}
                <div class="list">
                    {#each choices.injected as w (w.appName)}
                        <button class="choice" onclick={() => choose(w)} data-testid={`wallet-${w.appName}`}>
                            <span class="initial" aria-hidden="true">{w.name.slice(0, 1)}</span>
                            <span>{w.name}</span>
                            <span class="tag">{t('wallet.inBrowser')}</span>
                        </button>
                    {/each}
                    {#each choices.remote.filter((r) => !choices?.injected.some((i) => i.appName === r.appName)) as w (w.appName)}
                        <button class="choice" onclick={() => choose(w)} data-testid={`wallet-app-${w.appName}`}>
                            <span class="initial" aria-hidden="true">{w.name.slice(0, 1)}</span>
                            <span>{w.name}</span>
                        </button>
                    {/each}
                    {#if !mobile && link}
                        <a class="secondary" href={link} data-testid="wallet-link">{t('wallet.qrLink')}</a>
                    {/if}
                </div>
            </div>
            {#if phase === 'waiting'}
                <div class="state" role="status">
                    <p><span class="spinner" aria-hidden="true"></span>{t('wallet.waitingConfirm')}</p>
                    {#if waiting?.url}
                        <a href={waiting.url} rel="noreferrer noopener" target="_blank"
                            >{t('wallet.open', { name: waiting.name })}</a
                        >
                    {/if}
                    <p class="muted tiny" data-testid="wallet-waiting">{t('wallet.keepTab')}</p>
                </div>
            {/if}
            {#if mobile}
                <details class="how">
                    <summary>{t('wallet.inWalletBrowser')}</summary>
                    <p class="muted small">{t('wallet.inWalletBrowserHint')}</p>
                    <button onclick={copySite} data-testid="wallet-copy-site"
                        >{siteCopied ? t('wallet.copied') : t('wallet.copySite')}</button
                    >
                </details>
            {/if}
        {/if}

        <details class="privacy small">
            <summary
                ><span class="i" aria-hidden="true">i</span>{t('wallet.privacyLine')}
                <span class="more">{t('wallet.more')}</span></summary
            >
            <p class="muted">{t('wallet.privacyMore')}</p>
        </details>
        {#if NETWORK === 'testnet'}
            <p class="muted tiny faucet">
                {t('wallet.faucetBefore')} <a href={FAUCET} rel="noreferrer noopener" target="_blank">@testgiver_ton_bot</a>
            </p>
        {/if}
        {#if devMode.on}
            <div class="dev" data-testid="wallet-dev">
                <p class="tiny"><strong>{t('wallet.devBridges')}</strong></p>
                {#each [...new Set((choices?.remote ?? []).map((r) => r.bridgeUrl))] as b (b)}
                    <p class="mono tiny">{b}</p>
                {/each}
                {#if session}<p class="mono tiny">{t('wallet.devSession')} {session}</p>{/if}
                {#if rawError}<p class="mono tiny" data-testid="wallet-raw-error">{rawError}</p>{/if}
            </div>
        {/if}
    </div>
{/if}
{#if error && !picking}<p class="error toast" data-testid="wallet-error">{error}</p>{/if}

<style>
    .bar {
        position: relative;
        display: flex;
        flex-wrap: nowrap;
        gap: 8px;
        align-items: center;
        min-width: 0;
        white-space: nowrap;
    }
    .bar > button {
        flex-shrink: 0;
    }
    .bar > button.connected {
        display: inline-flex;
        flex-shrink: 1;
        align-items: center;
        gap: 8px;
        min-width: 0;
        min-height: 40px;
        padding: 0.45rem 0.8rem;
        border: 1px solid transparent;
        border-radius: 12px;
        background: var(--accent-soft);
        color: var(--accent-ink);
        font-weight: 650;
    }
    .bar > button.connected:hover:not(:disabled) {
        background: #e4d8fd;
    }
    .connected i {
        width: 8px;
        height: 8px;
        border-radius: 50%;
        flex-shrink: 0;
        background: #7454cf;
    }
    /* An address is one unbreakable line; if a screen is ever too narrow, it is cut, not wrapped. */
    .connected .mono {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        word-break: normal;
        font-variant-numeric: tabular-nums;
    }
    .menu {
        position: absolute;
        z-index: 30;
        top: calc(100% + 6px);
        right: 0;
        display: grid;
        gap: 4px;
        width: min(300px, calc(100vw - 32px));
        padding: 8px;
        border: 1px solid var(--line);
        border-radius: 16px;
        background: var(--card);
        box-shadow: 0 12px 30px #1a0c4a26;
        white-space: normal;
    }
    .menu .full {
        margin: 2px 4px 6px;
        color: var(--muted);
        font-size: 0.8rem;
        user-select: all;
    }
    .menu button {
        border: 0;
        text-align: left;
    }
    .note {
        position: absolute;
        z-index: 31;
        top: calc(100% + 6px);
        right: 0;
        padding: 4px 10px;
        border-radius: 8px;
        background: var(--fg);
        color: #fff;
        font-size: 0.8rem;
        font-weight: 650;
    }
    .note.bad {
        background: var(--bad);
    }
    .backdrop {
        position: fixed;
        inset: 0;
        z-index: 40;
        background: #231744a6;
        backdrop-filter: blur(6px);
        animation: fade 0.18s ease-out;
    }
    .modal {
        position: fixed;
        z-index: 41;
        top: 50%;
        left: 50%;
        translate: -50% -50%;
        width: min(520px, calc(100vw - 32px));
        max-height: calc(100dvh - 32px);
        overflow-y: auto;
        padding: 26px;
        border-radius: 28px;
        background: var(--card);
        box-shadow: 0 30px 80px #1a0c4a59;
        animation: pop 0.2s ease-out;
    }
    .top {
        position: relative;
        display: flex;
        align-items: center;
        justify-content: center;
        min-height: 44px;
        margin-bottom: 10px;
    }
    .top h2 {
        margin: 0 52px;
        font-size: 1.5rem;
        font-weight: 750;
        letter-spacing: -0.045em;
        text-align: center;
    }
    .close {
        position: absolute;
        right: 0;
        width: 42px;
        height: 42px;
        padding: 0;
        border: 0;
        border-radius: 50%;
        background: #f2ebff;
        font-size: 1.6rem;
        line-height: 1;
    }
    .net {
        margin: -4px 0 12px;
        text-align: center;
    }
    .net span {
        padding: 2px 10px;
        border-radius: 999px;
        background: var(--warn-bg);
        color: var(--warn-fg);
        font-size: 0.8rem;
        font-weight: 650;
    }
    .pickers {
        display: grid;
        gap: 14px;
    }
    .pickers.split {
        grid-template-columns: auto minmax(0, 1fr);
        align-items: start;
    }
    .qrbox {
        display: grid;
        gap: 6px;
        justify-items: center;
        width: 220px;
        text-align: center;
    }
    .qrbox p {
        margin: 0;
    }
    .list {
        display: grid;
        gap: 8px;
    }
    .tag {
        margin-left: auto;
        font-size: 0.75rem;
        color: var(--ok);
    }
    a.secondary {
        justify-self: start;
        font-size: 0.9rem;
    }
    .state {
        display: grid;
        gap: 6px;
        justify-items: center;
        margin: 14px 0 6px;
        padding: 12px;
        border-radius: 14px;
        background: #f4f1f9;
        text-align: center;
    }
    .state p {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        margin: 0;
    }
    .state.ok {
        display: block;
        background: var(--ok-bg);
        color: var(--ok);
        font-weight: 650;
    }
    .state.bad {
        background: #fdecee;
        color: var(--bad);
    }
    .spinner {
        width: 16px;
        height: 16px;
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
    .how summary {
        cursor: pointer;
        color: var(--accent-ink);
        font-weight: 600;
    }
    .how {
        margin: 10px 0;
    }
    .privacy {
        margin: 14px 0 4px;
    }
    .privacy summary {
        cursor: pointer;
        color: var(--muted);
        list-style: none;
    }
    .privacy summary::-webkit-details-marker {
        display: none;
    }
    .privacy .i {
        display: inline-grid;
        place-items: center;
        width: 16px;
        height: 16px;
        margin-right: 6px;
        border: 1px solid currentColor;
        border-radius: 50%;
        font-size: 0.7rem;
        font-style: italic;
        font-family: Georgia, serif;
    }
    .privacy .more {
        color: var(--accent);
        text-decoration: underline;
    }
    .tiny {
        font-size: 0.78rem;
    }
    .faucet {
        margin: 6px 0 0;
    }
    .dev {
        margin-top: 10px;
        padding: 8px 10px;
        border: 1px dashed var(--line);
        border-radius: 10px;
        word-break: break-all;
    }
    .dev p {
        margin: 2px 0;
    }
    @media (max-width: 560px) {
        .pickers.split {
            grid-template-columns: minmax(0, 1fr);
        }
        .qrbox {
            width: auto;
        }
    }
    .choice {
        display: flex;
        align-items: center;
        gap: 12px;
        min-height: 64px;
        padding: 12px 14px;
        border: 0;
        border-radius: 18px;
        background: #f4f1f9;
        color: var(--fg);
        font-size: 1.02rem;
        text-align: left;
    }
    .choice:hover:not(:disabled) {
        background: #e8defb;
    }
    .initial {
        display: grid;
        place-items: center;
        width: 38px;
        height: 38px;
        flex-shrink: 0;
        border-radius: 12px;
        background: linear-gradient(135deg, #5327b2, #8772e7);
        color: #fff;
        font-weight: 750;
    }
    .small {
        font-size: 0.85rem;
    }
    .qrbox {
        display: grid;
        gap: 8px;
        justify-items: center;
        margin: 14px 0;
        text-align: center;
    }
    .qrbox p {
        margin: 0;
    }
    .more {
        margin: 12px 0;
    }
    .toast {
        margin: 0;
        font-size: 0.85rem;
    }
    @keyframes fade {
        from {
            opacity: 0;
        }
    }
    @keyframes pop {
        from {
            opacity: 0;
            scale: 0.96;
        }
    }
    .caret {
        flex-shrink: 0;
        font-size: 0.75em;
    }
    @media (max-width: 479px) {
        .bar > button {
            min-height: 40px;
        }
    }
    @media (max-width: 719px) {
        .bar > button {
            padding: 0.5rem 0.7rem;
            font-size: 0.9rem;
        }
        .bar > button.connected {
            padding: 0.45rem 0.7rem;
        }
    }
    /* "Подключить" must fit beside the logo and its name at 380-479 px even in a wide fallback
       font (Linux ships DejaVu Sans, not Inter or San Francisco). After the 719 px rule, so it
       wins. */
    @media (max-width: 479px) {
        .bar > button:not(.connected) {
            padding-inline: 0.6rem;
            letter-spacing: 0;
        }
    }
    @media (max-width: 520px) {
        .modal {
            padding: 20px 16px;
            border-radius: 24px;
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .modal,
        .backdrop {
            animation: none;
        }
    }
</style>
