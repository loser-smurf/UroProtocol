<script lang="ts">
    // The app shell: header (brand, language, wallet), the testnet warning, the tabs from tabs.ts
    // and the open screen.
    import { onMount } from 'svelte';
    import { t } from '../i18n/index.svelte';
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
        <LangSwitch />
        <WalletBar />
    </div>
</header>

<main class="shell narrow">
    <div class="status">
        <span class="testnet"><i></i>TON {t('app.testnet')}</span>
    </div>
    <p class="warn" data-testid="insecure">{t('app.insecure')}</p>
    {#key tab}
        <Screen />
    {/key}
    <footer class="muted">{t('app.footer')}</footer>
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
    .actions {
        display: flex;
        align-items: center;
        gap: 10px;
        margin-left: auto;
    }
    .status {
        display: flex;
        justify-content: flex-end;
        margin-bottom: 0.5rem;
    }
    .testnet {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        padding: 6px 11px;
        border: 1px solid var(--line);
        border-radius: 8px;
        background: var(--card);
        color: #493675;
        font-weight: 650;
        font-size: 0.9rem;
    }
    .testnet i {
        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: #7454cf;
    }
    footer {
        margin-top: 2rem;
        font-size: 0.9rem;
        line-height: 1.55;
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
    /* Phone and narrow tablet: logo and language on the first row, the wallet on its own
       full-width row, then the tabs; a connected address then always fits on one line. */
    @media (max-width: 720px) {
        .actions {
            display: contents;
        }
        .actions :global(.langs) {
            margin-left: auto;
        }
        .actions :global(.bar) {
            order: 2;
            flex-basis: 100%;
            margin: 2px 0 10px;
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
        .tabs {
            display: grid;
            grid-template-columns: repeat(2, minmax(0, 1fr));
            white-space: normal;
        }
        .tabs button {
            justify-content: center;
            padding: 7px 4px;
            font-size: 0.78rem;
            text-align: center;
            line-height: 1.2;
        }
    }
</style>
