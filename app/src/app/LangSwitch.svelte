<script lang="ts">
    import { i18n, setLang, t, type Lang } from '../i18n/index.svelte';
    const LANGS: { id: Lang; label: string }[] = [
        { id: 'en', label: 'EN' },
        { id: 'ru', label: 'RU' },
    ];
</script>

<div class="switch" role="group" aria-label={t('app.language')} data-testid="lang-switch">
    {#each LANGS as l (l.id)}
        <button
            class:active={i18n.lang === l.id}
            aria-pressed={i18n.lang === l.id}
            onclick={() => setLang(l.id)}
            data-testid={`lang-${l.id}`}>{l.label}</button
        >
    {/each}
</div>

<style>
    .switch {
        display: inline-flex;
        border: 1px solid var(--line);
        border-radius: 999px;
        padding: 2px;
        background: var(--card);
    }
    button {
        border: 0;
        border-radius: 999px;
        padding: 0.3rem 0.7rem;
        font-size: 0.85rem;
        font-weight: 600;
        background: transparent;
        color: var(--muted);
    }
    button.active {
        background: var(--accent);
        color: #fff;
    }
</style>
