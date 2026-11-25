<script lang="ts">
    // The Developer tab: one switch between the short view (what a user needs) and the full
    // technical details on every screen.
    import { t } from '../../i18n/index.svelte';
    import { devMode, setDevMode } from '../../lib/devmode.svelte';
    import { NETWORK, setNetwork } from '../../lib/network';
</script>

<section class="card" data-testid="network">
    <h2>{t('net.title')}</h2>
    <p class="muted">{t('net.intro')}</p>
    <div class="segmented" role="group" aria-label={t('net.title')}>
        <button aria-pressed={NETWORK === 'mainnet'} onclick={() => setNetwork('mainnet')} data-testid="net-mainnet"
            >{t('net.mainnet')}</button
        >
        <button aria-pressed={NETWORK === 'testnet'} onclick={() => setNetwork('testnet')} data-testid="net-testnet"
            >{t('net.testnet')}</button
        >
    </div>
    <p class="muted small">{NETWORK === 'mainnet' ? t('net.mainnetNote') : t('net.testnetNote')}</p>
</section>

<section class="card" data-testid="dev">
    <h2>{t('dev.title')}</h2>
    <p class="muted">{t('dev.intro')}</p>
    <div class="segmented" role="group" aria-label={t('dev.title')}>
        <button aria-pressed={!devMode.on} onclick={() => setDevMode(false)} data-testid="dev-off">{t('dev.off')}</button>
        <button aria-pressed={devMode.on} onclick={() => setDevMode(true)} data-testid="dev-on">{t('dev.on')}</button>
    </div>
    <h3>{t('dev.showsTitle')}</h3>
    <ul>
        <li>{t('dev.shows1')}</li>
        <li>{t('dev.shows2')}</li>
        <li>{t('dev.shows3')}</li>
        <li>{t('dev.shows4')}</li>
        <li>{t('dev.shows5')}</li>
    </ul>
</section>

<style>
    h3 {
        margin: 1.2rem 0 0.4rem;
        font-size: 1rem;
    }
    ul {
        margin: 0;
        padding-left: 1.2rem;
        color: var(--muted);
    }
</style>
