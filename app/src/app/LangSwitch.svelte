<script lang="ts">
    // Two plain buttons, one per language (UroIndex .lang-option look).
    import { i18n, setLang, t, type Lang } from '../i18n/index.svelte';
    const LANGS: { id: Lang; label: string }[] = [
        { id: 'en', label: 'EN' },
        { id: 'ru', label: 'RU' },
    ];
</script>

<div class="langs" role="group" aria-label={t('app.language')} data-testid="lang-switch">
    {#each LANGS as l (l.id)}
        <button aria-pressed={i18n.lang === l.id} onclick={() => setLang(l.id)} data-testid={`lang-${l.id}`}
            >{l.label}</button
        >
    {/each}
</div>

<style>
    .langs {
        display: flex;
        gap: 6px;
    }
    button {
        min-height: 40px;
        padding: 0.45rem 0.8rem;
        border-radius: 10px;
        font-size: 0.9rem;
        letter-spacing: 0.03em;
    }
    button[aria-pressed='true'] {
        background: var(--accent-soft);
        border-color: #cdbbf3;
        color: var(--accent-ink);
        font-weight: 750;
    }
    button[aria-pressed='false'] {
        color: var(--muted);
    }
</style>
