<script lang="ts">
    // A note-file picker with a translated label: the browser's own "Choose File / No file chosen"
    // follows the browser's language, not the page's. The real input stays (hidden visually).
    import { t } from '../i18n/index.svelte';

    let {
        onchange,
        disabled = false,
        testid,
    }: { onchange: (e: Event) => void; disabled?: boolean; testid: string } = $props();
</script>

<label class="pick" class:disabled>
    <input type="file" accept=".note,text/plain" {onchange} {disabled} data-testid={testid} />
    <span aria-hidden="true">📄</span>{t('common.chooseFile')}
</label>

<style>
    .pick {
        display: inline-flex;
        align-items: center;
        gap: 0.5rem;
        padding: 0.65rem 1rem;
        border: 1px solid var(--line);
        border-radius: 12px;
        background: var(--accent-softer);
        color: var(--accent-ink);
        font-weight: 650;
        cursor: pointer;
        transition: background-color 0.15s;
    }
    .pick:hover:not(.disabled) {
        background: var(--accent-soft);
    }
    .pick:focus-within {
        outline: 3px solid #7750d4;
        outline-offset: 3px;
    }
    .pick.disabled {
        opacity: 0.5;
        cursor: not-allowed;
    }
    input {
        position: absolute;
        width: 1px;
        height: 1px;
        opacity: 0;
        overflow: hidden;
    }
</style>
