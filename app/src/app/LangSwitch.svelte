<script lang="ts">
    // Two plain buttons, one per language (UroIndex .lang-option look); on a phone (< 480 px)
    // one "RU ▾" button with a small menu.
    import { i18n, setLang, t, type Lang } from '../i18n/index.svelte';
    import { screen } from '../lib/media.svelte';

    const LANGS: { id: Lang; label: string }[] = [
        { id: 'en', label: 'EN' },
        { id: 'ru', label: 'RU' },
    ];
    let open = $state(false);
    let root: HTMLElement | undefined = $state();

    function pick(l: Lang) {
        setLang(l);
        open = false;
    }

    function outside(e: PointerEvent) {
        if (open && root && !root.contains(e.target as Node)) open = false;
    }
</script>

<svelte:window onpointerdown={outside} onkeydown={(e) => e.key === 'Escape' && (open = false)} />

{#if screen.narrow}
    <div class="langs compact" bind:this={root} data-testid="lang-switch">
        <button
            class="current"
            aria-haspopup="menu"
            aria-expanded={open}
            aria-label={t('app.language')}
            onclick={() => (open = !open)}
            data-testid="lang-menu">{i18n.lang.toUpperCase()} <span aria-hidden="true">▾</span></button
        >
        {#if open}
            <div class="menu" role="menu">
                {#each LANGS as l (l.id)}
                    <button
                        role="menuitemradio"
                        aria-checked={i18n.lang === l.id}
                        onclick={() => pick(l.id)}
                        data-testid={`lang-${l.id}`}>{l.label}</button
                    >
                {/each}
            </div>
        {/if}
    </div>
{:else}
    <div class="langs" role="group" aria-label={t('app.language')} data-testid="lang-switch">
        {#each LANGS as l (l.id)}
            <button aria-pressed={i18n.lang === l.id} onclick={() => setLang(l.id)} data-testid={`lang-${l.id}`}
                >{l.label}</button
            >
        {/each}
    </div>
{/if}

<style>
    .langs {
        display: flex;
        flex-shrink: 0;
        gap: 6px;
    }
    .compact {
        position: relative;
    }
    button {
        min-height: 40px;
        padding: 0.45rem 0.8rem;
        border-radius: 10px;
        font-size: 0.9rem;
        letter-spacing: 0.03em;
        white-space: nowrap;
    }
    button[aria-pressed='true'],
    button[aria-checked='true'],
    .current {
        background: var(--accent-soft);
        border-color: #cdbbf3;
        color: var(--accent-ink);
        font-weight: 750;
    }
    button[aria-pressed='false'] {
        color: var(--muted);
    }
    .current span {
        font-size: 0.75em;
    }
    .menu {
        position: absolute;
        z-index: 30;
        top: calc(100% + 6px);
        right: 0;
        display: grid;
        gap: 4px;
        min-width: 100%;
        padding: 6px;
        border: 1px solid var(--line);
        border-radius: 14px;
        background: var(--card);
        box-shadow: 0 12px 30px #1a0c4a26;
    }
    .menu button {
        border: 0;
    }
    @media (max-width: 719px) {
        .langs:not(.compact) button {
            padding: 0.4rem 0.6rem;
        }
    }
</style>
