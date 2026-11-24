<script lang="ts">
    // The app shell: header (brand, language, wallet), the testnet warning, the tabs from tabs.ts
    // and the open screen.
    import { onMount } from 'svelte';
    import { t } from '../i18n/index.svelte';
    import { loadSaved, type SessionNote } from '../lib/session.svelte';
    import LangSwitch from './LangSwitch.svelte';
    import { TABS, type Nav } from './tabs';
    import WalletBar from './WalletBar.svelte';

    let tab = $state(TABS[0]!.id);
    let selectedNote: SessionNote | null = $state(null);
    const Screen = $derived(TABS.find((x) => x.id === tab)!.component);

    const nav: Nav = {
        get initialNote() {
            return selectedNote;
        },
        toWithdraw(note) {
            selectedNote = note;
            tab = 'withdraw';
        },
    };

    function open(id: string) {
        selectedNote = null;
        tab = id;
    }

    onMount(() => void loadSaved());
</script>

<main>
    <header class="top">
        <div class="brand">
            <span class="logo" aria-hidden="true">◈</span>
            <h1>UroProtocol</h1>
            <span class="pill">{t('app.testnet')}</span>
        </div>
        <div class="actions">
            <LangSwitch />
            <WalletBar />
        </div>
    </header>
    <p class="warn" data-testid="insecure">{t('app.insecure')}</p>
    <nav class="tabs">
        {#each TABS as x (x.id)}
            <button class:active={tab === x.id} onclick={() => open(x.id)} data-testid={`tab-${x.id}`}>
                <span class="icon" aria-hidden="true">{x.icon}</span><span>{t(x.label)}</span>
            </button>
        {/each}
    </nav>
    {#key tab}
        <Screen {nav} />
    {/key}
    <footer class="muted">{t('app.footer')}</footer>
</main>

<style>
    main {
        max-width: 760px;
        margin: 0 auto;
        padding: 1rem 16px 3rem;
    }
    .top {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 0.75rem;
        flex-wrap: wrap;
    }
    .brand {
        display: flex;
        align-items: center;
        gap: 0.5rem;
    }
    .logo {
        display: inline-grid;
        place-items: center;
        width: 2.1rem;
        height: 2.1rem;
        border-radius: 10px;
        background: var(--accent);
        color: #fff;
        font-size: 1.2rem;
    }
    h1 {
        font-size: 1.35rem;
        margin: 0;
    }
    .pill {
        font-size: 0.75rem;
        padding: 0.1rem 0.5rem;
        border-radius: 999px;
        border: 1px solid var(--line);
        color: var(--muted);
    }
    .actions {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        flex-wrap: wrap;
    }
    .tabs {
        display: grid;
        grid-template-columns: repeat(4, minmax(0, 1fr));
        gap: 0.4rem;
        margin-top: 1rem;
        padding: 0.3rem;
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 14px;
    }
    .tabs button {
        display: flex;
        align-items: center;
        justify-content: center;
        gap: 0.4rem;
        border: 0;
        border-radius: 10px;
        padding: 0.55rem 0.4rem;
        background: transparent;
        color: var(--muted);
        font-weight: 600;
        line-height: 1.2;
        text-align: center;
    }
    .tabs button.active {
        background: color-mix(in srgb, var(--accent) 12%, var(--card));
        color: var(--accent);
    }
    @media (max-width: 560px) {
        .tabs button {
            flex-direction: column;
            gap: 0.15rem;
            font-size: 0.8rem;
        }
        .tabs .icon {
            font-size: 1.15rem;
        }
    }
    footer {
        margin-top: 2rem;
        font-size: 0.9rem;
    }
</style>
