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

    /** The public source code (header icon). */
    const SOURCE_URL = 'https://github.com/loser-smurf/UroProtocol';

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
        <!-- A plain link with an inline icon: nothing is fetched from GitHub until it is clicked. -->
        <a
            class="source"
            href={SOURCE_URL}
            target="_blank"
            rel="noreferrer noopener"
            aria-label={t('app.source')}
            title={t('app.source')}
            data-testid="source-link"
        >
            <svg viewBox="0 0 16 16" aria-hidden="true"
                ><path
                    d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"
                /></svg
            >
        </a>
        <LangSwitch />
        <WalletBar />
    </div>
</header>

<main class="shell narrow">
    {#if NETWORK === 'mainnet'}
        <!-- No banner on mainnet (owner's decision 2026-11-25); the risk is stated in the Mode tab
             and in Docs. -->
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
    <footer class="muted">
        {devMode.on ? t('app.footer') : t('app.footerShort')}
        <a href={SOURCE_URL} target="_blank" rel="noreferrer noopener" data-testid="source-footer"
            >{t('app.source')}</a
        >
    </footer>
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
    .source {
        display: inline-flex;
        flex-shrink: 0;
        align-items: center;
        justify-content: center;
        width: 40px;
        height: 40px;
        border: 1px solid var(--line);
        border-radius: 10px;
        background: var(--card);
        color: #493675;
    }
    .source:hover {
        background: #eee5ff;
        color: var(--accent-ink);
    }
    .source svg {
        width: 20px;
        height: 20px;
        fill: currentColor;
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
    footer a {
        display: block;
        margin-top: 0.35rem;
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
    /* Phones: no room in the header row; the footer carries the same link. */
    @media (max-width: 559px) {
        .source {
            display: none;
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
