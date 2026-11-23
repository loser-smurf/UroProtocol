<script lang="ts">
    import { onMount } from 'svelte';
    import { connect, connector, wallets, type Wallet, type WalletInfo } from './wallet';
    import { prover } from './prover';

    let wallet: Wallet | null = $state(null);
    let friendly = $state('');
    let list: WalletInfo[] = $state([]);
    let picking = $state(false);
    let link: { name: string; url: string } | null = $state(null);
    let error = $state('');

    onMount(() => {
        const off = connector.onStatusChange(
            async (w) => {
                wallet = w;
                link = null;
                picking = false;
                friendly = w ? (await prover.json<{ nonBounceable: string }>('addressInfo', [w.account.address])).nonBounceable : '';
            },
            (e) => (error = e.message),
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

    function choose(w: WalletInfo) {
        try {
            const url = connect(w);
            link = url ? { name: w.name, url } : null;
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
        }
    }
</script>

<div class="bar" data-testid="wallet-bar">
    {#if wallet}
        <span class="mono" data-testid="wallet-address">{friendly}</span>
        <button onclick={() => connector.disconnect()}>Disconnect</button>
    {:else}
        <button onclick={pick} data-testid="connect">Connect wallet</button>
    {/if}
</div>
{#if picking && !wallet}
    <div class="card">
        <p>
            Pick a wallet. Its TON Connect bridge will see your IP address, your wallet address and what you sign.
        </p>
        <div class="row">
            {#each list as w (w.appName)}
                <button onclick={() => choose(w)} data-testid={`wallet-${w.appName}`}>{w.name}</button>
            {/each}
        </div>
        {#if link}
            <p>Open <a href={link.url} rel="noreferrer noopener" target="_blank">{link.name}</a> and approve the connection.</p>
        {/if}
    </div>
{/if}
{#if error}<p class="error">{error}</p>{/if}

<style>
    .bar {
        display: flex;
        gap: 0.5rem;
        align-items: center;
    }
</style>
