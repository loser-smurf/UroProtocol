<script lang="ts">
    // A downward arrow between boxes, with an optional label beside it; `dashed` for unknown links.
    let { label = '', dashed = false }: { label?: string; dashed?: boolean } = $props();
</script>

<div class="arrow" class:dashed aria-hidden="true">
    <span class="line"></span>
    {#if label}<span class="label">{label}</span>{/if}
</div>

<style>
    .arrow {
        display: flex;
        align-items: center;
        justify-content: center;
        gap: 0.5rem;
        min-height: 2.4rem;
        color: var(--muted);
    }
    .line {
        position: relative;
        flex: none;
        width: 2px;
        height: 2rem;
        background: currentColor;
    }
    .line::after {
        content: '';
        position: absolute;
        left: -5px;
        bottom: -2px;
        border-left: 6px solid transparent;
        border-right: 6px solid transparent;
        border-top: 9px solid currentColor;
    }
    .dashed .line {
        background: repeating-linear-gradient(180deg, currentColor 0 5px, transparent 5px 9px);
    }
    .label {
        font-size: 0.8rem;
        line-height: 1.2;
        max-width: 12rem;
    }
</style>
