<script lang="ts">
    import { onMount } from 'svelte';
    import { FAUCET } from '../lib/config';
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

    let wallet: Wallet | null = $state(null);
    let friendly = $state('');
    let choices: WalletChoices | null = $state(null);
    /** One `tc://` link for any wallet: the QR code, or "open the wallet app" on a phone. */
    let link = $state('');
    let siteCopied = $state(false);
    let picking = $state(false);
    let waiting: { name: string; url: string | null } | null = $state(null);
    let error = $state('');
    const mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);

    function explain(message: string): string {
        if (/wrong network/i.test(message)) {
            return t('wallet.mainnet');
        }
        if (/reject|declin/i.test(message)) return t('wallet.declined');
        return message;
    }

    onMount(() => {
        const off = connector.onStatusChange(
            async (w) => {
                wallet = w;
                waiting = null;
                picking = false;
                error = '';
                friendly = w
                    ? (await prover.json<{ nonBounceable: string }>('addressInfo', [w.account.address])).nonBounceable
                    : '';
            },
            (e) => {
                waiting = null;
                error = explain(e.message);
            },
        );
        connector.restoreConnection().catch(() => {});
        return off;
    });

    // Inside a wallet's browser: that wallet only. A wallet extension in this browser: offered
    // first, a QR code on request. Otherwise the QR code (computer) or the app link (phone).
    async function pick() {
        error = '';
        link = '';
        waiting = null;
        try {
            choices = await walletChoices();
            picking = true;
            if (choices.embedded) choose(choices.embedded);
            else if (choices.injected.length === 0) showLink();
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }

    function showLink() {
        if (!choices) return;
        error = '';
        waiting = null;
        try {
            link = connectAnyLink(choices.remote);
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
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
            waiting = { name: w.name, url: connect(w) };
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
{#if picking && !wallet}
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
        <p class="muted">{t('wallet.pick')}</p>
        {#if choices?.embedded && waiting}
            <div class="waiting">
                <p class="muted">{t('wallet.approveEmbedded', { name: waiting.name })}</p>
                <p class="muted" data-testid="wallet-waiting">{t('wallet.waiting')}</p>
            </div>
        {/if}
        {#if choices && !choices.embedded}
            {#if choices.injected.length > 0}
                <h3 class="sub">{t('wallet.installed')}</h3>
                <div class="choices">
                    {#each choices.injected as w (w.appName)}
                        <button class="choice" onclick={() => choose(w)} data-testid={`wallet-${w.appName}`}>
                            <span class="initial" aria-hidden="true">{w.name.slice(0, 1)}</span>
                            <span>{w.name}</span>
                        </button>
                    {/each}
                </div>
            {/if}
            {#if waiting}
                <div class="waiting">
                    {#if waiting.url}
                        <a class="open" href={waiting.url} rel="noreferrer noopener" target="_blank"
                            >{t('wallet.open', { name: waiting.name })}</a
                        >
                        <p class="muted">{t('wallet.approveMobile')}</p>
                    {:else}
                        <p class="muted">{t('wallet.approveExtension', { name: waiting.name })}</p>
                    {/if}
                    <p class="muted" data-testid="wallet-waiting">{t('wallet.waiting')}</p>
                </div>
            {/if}
            {#if mobile}
                {#if link}
                    <div class="waiting">
                        <a class="open" href={link} data-testid="wallet-open-any">{t('wallet.openApp')}</a>
                        <p class="muted">{t('wallet.openAppHint')}</p>
                    </div>
                {:else}
                    <button onclick={showLink} data-testid="wallet-show-link">{t('wallet.otherApp')}</button>
                {/if}
                <details class="more">
                    <summary>{t('wallet.pickApp')}</summary>
                    <div class="choices">
                        {#each choices.remote as w (w.appName)}
                            <button class="choice" onclick={() => choose(w)} data-testid={`wallet-app-${w.appName}`}>
                                <span class="initial" aria-hidden="true">{w.name.slice(0, 1)}</span>
                                <span>{w.name}</span>
                            </button>
                        {/each}
                    </div>
                </details>
                <div class="site">
                    <h3 class="sub">{t('wallet.inWalletBrowser')}</h3>
                    <p class="muted small">{t('wallet.inWalletBrowserHint')}</p>
                    <button onclick={copySite} data-testid="wallet-copy-site"
                        >{siteCopied ? t('wallet.copied') : t('wallet.copySite')}</button
                    >
                </div>
            {:else if link}
                <div class="qrbox">
                    <QrCode text={link} label={t('wallet.qrTitle')} testid="wallet-qr" />
                    <p class="muted small">{t('wallet.qrHint')}</p>
                    <a class="small" href={link} data-testid="wallet-link">{t('wallet.qrLink')}</a>
                </div>
            {:else if !waiting}
                <button onclick={showLink} data-testid="wallet-show-qr">{t('wallet.showQr')}</button>
            {/if}
            {#if link && !waiting}
                <p class="muted small" data-testid="wallet-waiting">{t('wallet.waiting')}</p>
            {/if}
        {/if}
        <p class="muted small">
            {t('wallet.faucetBefore')} <a href={FAUCET} rel="noreferrer noopener" target="_blank">@testgiver_ton_bot</a>
            {t('wallet.faucetAfter')}
        </p>
        {#if error}<p class="error" data-testid="wallet-error">{error}</p>{/if}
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
    .choices {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: 10px;
        margin: 14px 0;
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
    .waiting {
        display: grid;
        gap: 6px;
        padding: 16px;
        border-radius: 18px;
        background: #f4f1f9;
        text-align: center;
    }
    .waiting p {
        margin: 0;
    }
    a.open {
        justify-self: center;
        padding: 0.7rem 1.2rem;
        border-radius: 12px;
        background: var(--accent);
        color: #fff;
        font-weight: 650;
        text-decoration: none;
    }
    .small {
        font-size: 0.85rem;
    }
    .sub {
        margin: 14px 0 0;
        font-size: 1rem;
        letter-spacing: -0.01em;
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
    .more summary {
        cursor: pointer;
        color: var(--accent-ink);
        font-weight: 650;
    }
    .site {
        display: grid;
        gap: 6px;
        justify-items: start;
        margin: 6px 0 12px;
    }
    .site p {
        margin: 0;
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
