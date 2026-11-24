<script lang="ts">
    import { onMount } from 'svelte';
    import { FAUCET } from './config';
    import { connect, connector, wallets, type Wallet, type WalletInfo } from './wallet';
    import { prover } from './prover';

    let wallet: Wallet | null = $state(null);
    let friendly = $state('');
    let list: WalletInfo[] = $state([]);
    let picking = $state(false);
    let waiting: { name: string; url: string | null } | null = $state(null);
    let error = $state('');
    const mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);

    function explain(message: string): string {
        if (/wrong network/i.test(message)) {
            return 'The wallet answered from mainnet. This page works on testnet only: switch the wallet to a testnet account and connect again.';
        }
        if (/reject|declin/i.test(message)) return 'The connection was declined in the wallet.';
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
        <span class="badge">testnet</span>
        <span class="mono" data-testid="wallet-address">{friendly}</span>
        <button onclick={() => connector.disconnect()}>Disconnect</button>
    {:else}
        <button onclick={pick} data-testid="connect">Connect wallet</button>
    {/if}
</div>
{#if picking && !wallet}
    <div class="card">
        <p>
            Pick a testnet wallet. Its TON Connect bridge will see your IP address, your wallet address and what you
            sign.
        </p>
        <div class="row">
            {#each list as w (w.appName)}
                <button onclick={() => choose(w)} data-testid={`wallet-${w.appName}`}>{w.name}</button>
            {/each}
        </div>
        {#if waiting}
            {#if waiting.url}
                <p>
                    <a class="open" href={waiting.url} rel="noreferrer noopener" target="_blank">Open {waiting.name}</a>
                </p>
                {#if mobile}
                    <p class="muted">Approve in the app, then come back to this page.</p>
                {:else}
                    <p class="muted">
                        On a computer the link shows a QR code: scan it with {waiting.name} on your phone, approve, and
                        come back to this tab. Keep this tab open until it shows your address.
                    </p>
                {/if}
            {:else}
                <p class="muted">Approve the connection in the {waiting.name} extension.</p>
            {/if}
            <p class="muted" data-testid="wallet-waiting">Waiting for the wallet…</p>
        {/if}
        <p class="muted small">
            Need testnet TON? <a href={FAUCET} rel="noreferrer noopener" target="_blank">@testgiver_ton_bot</a> gives some
            for free. A 1 TON deposit needs about 1.23 TON plus the wallet's fee, a withdrawal about 0.05 TON.
        </p>
    </div>
{/if}
{#if error}<p class="error" data-testid="wallet-error">{error}</p>{/if}

<style>
    .bar {
        display: flex;
        gap: 0.5rem;
        align-items: center;
        flex-wrap: wrap;
    }
    .badge {
        font-size: 0.75rem;
        padding: 0.1rem 0.45rem;
        border-radius: 999px;
        border: 1px solid var(--accent);
        color: var(--accent);
    }
    a.open {
        display: inline-block;
        padding: 0.55rem 1rem;
        border-radius: 8px;
        background: var(--accent);
        color: #fff;
        text-decoration: none;
    }
    .small {
        font-size: 0.85rem;
    }
</style>
