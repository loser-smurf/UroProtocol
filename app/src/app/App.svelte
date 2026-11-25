<script lang="ts">
    // The app shell: header (brand, language, wallet), the testnet warning, the tabs from tabs.ts
    // and the open screen.
    import { onMount } from 'svelte';
    import { t } from '../i18n/index.svelte';
    import { devMode } from '../lib/devmode.svelte';
    import { NETWORK } from '../lib/network';
    import { loadSaved } from '../lib/session.svelte';
    import LangSwitch from './LangSwitch.svelte';
    import { TABS } from './tabs';
    import WalletBar from './WalletBar.svelte';

    let tab = $state(TABS[0]!.id);
    const Screen = $derived(TABS.find((x) => x.id === tab)!.component);

    function open(id: string) {
        tab = id;
    }

    onMount(() => void loadSaved());
</script>

<header class="shell header">
    <a class="wordmark" href="./" aria-label="UroProtocol">
        <img src="logo-96.webp" alt="" width="40" height="40" /><span>Uro<b>Protocol</b></span>
    </a>
    <nav class="tabs" aria-label="UroProtocol">
        {#each TABS as x (x.id)}
            <button
                aria-current={tab === x.id ? 'page' : undefined}
                onclick={() => open(x.id)}
                data-testid={`tab-${x.id}`}
            >
                {t(x.label)}
            </button>
        {/each}
    </nav>
    <div class="actions">
        <span class="net" data-testid="net-chip"><i></i>{NETWORK === 'mainnet' ? 'Mainnet' : 'Testnet'}</span>
        <LangSwitch />
        <WalletBar />
    </div>
</header>

<main class="shell narrow">
    {#if NETWORK === 'mainnet'}
        <p class="warn banner" data-testid="mainnet-banner">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3l10 18H2z" /><path d="M12 10v5M12 18v.5" /></svg>
            {t('net.banner')}
        </p>
    {:else if devMode.on}
        <p class="warn" data-testid="insecure">{t('app.insecure')}</p>
    {:else}
        <p class="warn banner" data-testid="insecure">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3l10 18H2z" /><path d="M12 10v5M12 18v.5" /></svg>
            {t('app.testnetBanner')}
        </p>
    {/if}
    {#key tab}
        <Screen />
    {/key}
    <footer class="muted">{devMode.on ? t('app.footer') : t('app.footerShort')}</footer>
</main>

<style>
    .shell {
        width: min(1100px, calc(100% - 32px));
        margin-inline: auto;
    }
    .shell.narrow {
        width: min(760px, calc(100% - 32px));
        padding: 1.25rem 0 3rem;
    }
    .header {
        display: flex;
        align-items: center;
        gap: 24px;
        min-height: 76px;
        border-bottom: 1px solid var(--line);
    }
    .wordmark {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        font-size: 1.55rem;
        font-weight: 800;
        letter-spacing: -0.05em;
        color: var(--fg);
        text-decoration: none;
        flex-shrink: 0;
    }
    .wordmark img {
        mix-blend-mode: multiply;
    }
    .wordmark b {
        font-weight: inherit;
        color: var(--accent);
    }
    .tabs {
        display: flex;
        gap: 4px;
        white-space: nowrap;
    }
    .tabs button {
        display: inline-flex;
        align-items: center;
        gap: 0.4rem;
        padding: 9px 13px;
        border: 0;
        border-radius: 9px;
        background: transparent;
        color: var(--muted);
        font-weight: 600;
    }
    .tabs button:hover,
    .tabs button[aria-current='page'] {
        background: #eee5ff;
        color: var(--accent-ink);
    }
    /* One row that never wraps: it takes what is left after the logo and the address pill
       shrinks first (WalletBar). */
    .actions {
        display: flex;
        flex: 1 1 0;
        flex-wrap: nowrap;
        justify-content: flex-end;
        align-items: center;
        gap: 10px;
        min-width: 0;
        margin-left: auto;
    }
    /* The network, in the header on wider screens (the banner says it on phones). */
    .net {
        display: inline-flex;
        flex-shrink: 0;
        align-items: center;
        gap: 6px;
        padding: 4px 10px;
        border: 1px solid var(--line);
        border-radius: 999px;
        background: var(--card);
        color: #493675;
        font-size: 0.8rem;
        font-weight: 650;
    }
    .net i {
        width: 7px;
        height: 7px;
        border-radius: 50%;
        background: #7454cf;
    }
    .banner {
        display: flex;
        align-items: center;
        justify-content: center;
        gap: 8px;
        font-weight: 650;
    }
    .banner svg {
        flex-shrink: 0;
        width: 18px;
        height: 18px;
        fill: none;
        stroke: currentColor;
        stroke-width: 2;
        stroke-linejoin: round;
        stroke-linecap: round;
    }
    footer {
        margin-top: 2rem;
        font-size: 0.9rem;
        line-height: 1.55;
    }
    /* Phone: the yellow banner already says testnet; the network chip stays on wider screens. */
    @media (max-width: 479px) {
        .banner {
            justify-content: flex-start;
            gap: 6px;
            padding: 10px 12px;
            font-size: 0.875rem;
        }
        .shell.narrow {
            padding-top: 0.75rem;
        }
    }
    @media (max-width: 1180px) {
        .header {
            flex-wrap: wrap;
            gap: 0 12px;
            padding-top: 10px;
        }
        .tabs {
            order: 3;
            flex-basis: 100%;
            padding-bottom: 8px;
        }
    }
    @media (max-width: 719px) {
        /* Up to tablets the header has no room for it; the yellow banner says testnet. */
        .net {
            display: none;
        }
        .header {
            gap: 0 8px;
        }
        .actions {
            gap: 6px;
        }
    }
    /* The icon alone is the logo where the name does not fit beside the controls: under 380 px,
       and at 480-559 px, where the language is two buttons and "Disconnect" is in the row. */
    @media (max-width: 379px), (min-width: 480px) and (max-width: 559px) {
        .wordmark span {
            position: absolute;
            width: 1px;
            height: 1px;
            overflow: hidden;
            clip-path: inset(50%);
            white-space: nowrap;
        }
    }
    @media (max-width: 560px) {
        .wordmark {
            font-size: 1.3rem;
        }

        .wordmark img {
            width: 34px;
            height: 34px;
        }
        /* Phone: the tabs are one line from the left edge, as wide as their text, scrolling
           sideways if they ever do not fit; all the same height, clear of the line below. */
        .tabs {
            gap: 8px;
            justify-content: flex-start;
            overflow-x: auto;
            scrollbar-width: none;
            margin: 2px 0 10px;
            padding-bottom: 0;
        }
        .tabs::-webkit-scrollbar {
            display: none;
        }
        .tabs button {
            flex: 0 0 auto;
            padding: 8px 12px;
            font-size: 0.9rem;
            line-height: 1.2;
        }
    }
    @media (max-width: 479px) {
        .wordmark {
            font-size: 1.15rem;
        }
    }
</style>
