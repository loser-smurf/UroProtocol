<script lang="ts">
    import { onMount } from 'svelte';
    import { loadSaved, type SessionNote } from './lib/session.svelte';
    import WalletBar from './lib/WalletBar.svelte';
    import Deposit from './screens/Deposit.svelte';
    import Withdraw from './screens/Withdraw.svelte';
    import Check from './screens/Check.svelte';
    import Docs from './screens/Docs.svelte';

    const tabs = [
        { id: 'deposit', label: 'Deposit' },
        { id: 'withdraw', label: 'Withdraw' },
        { id: 'check', label: 'Check a note' },
        { id: 'docs', label: 'Docs' },
    ] as const;
    let selectedNote: SessionNote | null = $state(null);
    onMount(() => void loadSaved());
    let tab: (typeof tabs)[number]['id'] = $state('deposit');
    function withdrawDeposit(note: SessionNote) {
        selectedNote = note;
        tab = 'withdraw';
    }
</script>

<main>
    <header>
        <h1>UroProtocol <span class="muted">testnet</span></h1>
        <WalletBar />
    </header>
    <p class="warn" data-testid="insecure">
        TESTNET ONLY. The proving key comes from an INSECURE test setup: anyone can forge proofs for this pool. Never
        deposit real value.
    </p>
    <nav>
        {#each tabs as t (t.id)}
            <button class:active={tab === t.id} onclick={() => { selectedNote = null; tab = t.id; }} data-testid={`tab-${t.id}`}>{t.label}</button>
        {/each}
    </nav>
    {#if tab === 'deposit'}
        <Deposit onWithdraw={withdrawDeposit} />
    {:else if tab === 'withdraw'}
        <Withdraw initialNote={selectedNote} />
    {:else if tab === 'check'}
        <Check />
    {:else}
        <Docs />
    {/if}
    <footer class="muted">
        Notes and proofs are made in this browser and never leave it; notes are kept here encrypted until withdrawn. This page talks only to its own server, toncenter
        testnet and your wallet's TON Connect bridge.
    </footer>
</main>

<style>
    main {
        max-width: 760px;
        margin: 0 auto;
        padding: 1rem 16px 3rem;
    }
    header {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 1rem;
        flex-wrap: wrap;
    }
    h1 {
        font-size: 1.4rem;
        margin: 0.5rem 0;
    }
    nav {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin-top: 1rem;
    }
    nav button.active {
        border-color: var(--accent);
        color: var(--accent);
    }
    footer {
        margin-top: 2rem;
        font-size: 0.9rem;
    }
</style>
