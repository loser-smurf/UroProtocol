<script lang="ts">
    import { onMount } from 'svelte';
    import { FAUCET } from '../lib/config';
    import { connect, connector, wallets, type Wallet, type WalletInfo } from '../lib/wallet';
    import { t } from '../i18n/index.svelte';
    import { prover } from '../lib/prover';

    let wallet: Wallet | null = $state(null);
    let friendly = $state('');
    let list: WalletInfo[] = $state([]);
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

    async function pick() {
        error = '';
        try {
            list = await wallets();
            picking = true;
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }

    /** UQAb…xyz9: the start and the end of an address. */
    function short(a: string): string {
        return a.length > 14 ? `${a.slice(0, 6)}…${a.slice(-6)}` : a;
    }

    function choose(w: WalletInfo) {
        error = '';
        try {
            waiting = { name: w.name, url: connect(w) };
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }
</script>

<div class="bar" data-testid="wallet-bar">
    {#if wallet}
        <span class="connected" title={friendly}>
            <i aria-hidden="true"></i>
            <span class="mono" data-testid="wallet-address">{short(friendly)}</span>
        </span>
        <button onclick={() => connector.disconnect()}>{t('wallet.disconnect')}</button>
    {:else}
        <button class="primary" onclick={pick} data-testid="connect">{t('wallet.connect')}</button>
    {/if}
</div>
<svelte:window onkeydown={(e) => e.key === 'Escape' && (picking = false)} />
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
        <div class="choices">
            {#each list as w (w.appName)}
                <button class="choice" onclick={() => choose(w)} data-testid={`wallet-${w.appName}`}>
                    <span class="initial" aria-hidden="true">{w.name.slice(0, 1)}</span>
                    <span>{w.name}</span>
                </button>
            {/each}
        </div>
        {#if waiting}
            <div class="waiting">
                {#if waiting.url}
                    <a class="open" href={waiting.url} rel="noreferrer noopener" target="_blank"
                        >{t('wallet.open', { name: waiting.name })}</a
                    >
                    <p class="muted">
                        {mobile ? t('wallet.approveMobile') : t('wallet.approveDesktop', { name: waiting.name })}
                    </p>
                {:else}
                    <p class="muted">{t('wallet.approveExtension', { name: waiting.name })}</p>
                {/if}
                <p class="muted" data-testid="wallet-waiting">{t('wallet.waiting')}</p>
            </div>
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
        display: flex;
        gap: 8px;
        align-items: center;
        white-space: nowrap;
    }
    .connected {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        min-height: 40px;
        padding: 0.45rem 0.8rem;
        border-radius: 12px;
        background: var(--accent-soft);
        color: var(--accent-ink);
        font-weight: 650;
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
    @media (max-width: 560px) {
        .bar > * {
            flex: 1 1 auto;
        }
        .bar > button {
            flex: 0 0 auto;
            padding: 0.5rem 0.8rem;
            font-size: 0.9rem;
        }
        .bar > button.primary {
            flex: 1 1 auto;
        }
        .connected {
            min-width: 0;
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
