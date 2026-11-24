<script lang="ts">
    // A right-pointing arrow; `turn` makes it point down on narrow screens (stacked flows).
    let { label = '', turn = true, dashed = false }: { label?: string; turn?: boolean; dashed?: boolean } = $props();
</script>

<div class="arrow" class:turn class:dashed aria-hidden="true">
    {#if label}<span class="label">{label}</span>{/if}
    <span class="line"></span>
</div>

<style>
    .arrow {
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 0.2rem;
        min-width: 2.6rem;
        color: var(--muted);
    }
    .label {
        font-size: 0.78rem;
        line-height: 1.1;
        text-align: center;
        max-width: 7rem;
    }
    .line {
        position: relative;
        display: block;
        width: 100%;
        min-width: 2.2rem;
        height: 2px;
        background: currentColor;
    }
    .line::after {
        content: '';
        position: absolute;
        right: -1px;
        top: -5px;
        border-left: 9px solid currentColor;
        border-top: 6px solid transparent;
        border-bottom: 6px solid transparent;
    }
    .dashed .line {
        background: repeating-linear-gradient(90deg, currentColor 0 6px, transparent 6px 11px);
    }
    @media (max-width: 700px) {
        .arrow.turn {
            flex-direction: row;
            min-height: 2.4rem;
            min-width: 0;
        }
        .arrow.turn .line {
            width: 2px;
            min-width: 0;
            height: 2.2rem;
        }
        .arrow.turn .line::after {
            right: auto;
            top: auto;
            left: -5px;
            bottom: -1px;
            border-left: 6px solid transparent;
            border-right: 6px solid transparent;
            border-top: 9px solid currentColor;
            border-bottom: 0;
        }
    }
</style>
