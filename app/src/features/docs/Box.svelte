<script lang="ts">
    import type { Box } from './content/types';
    import Rich from './Rich.svelte';
    let { box, num = null }: { box: Box; num?: number | null } = $props();
</script>

<div class={`box c${box.color ?? 0}`} data-testid="docs-box">
    <div class="head">
        {#if num !== null}<span class="num">{num}</span>{/if}
        {#if box.icon}<span class="icon">{box.icon}</span>{/if}
        <span class="title">{box.title}</span>
    </div>
    {#if box.text}<p><Rich text={box.text} /></p>{/if}
</div>

<style>
    .box {
        overflow-wrap: anywhere;
        hyphens: auto;
        background: var(--c-fill, var(--card));
        border: 2px solid var(--c-stroke, var(--line));
        border-radius: 14px;
        padding: 0.75rem 0.85rem;
        min-width: 0;
    }
    .head {
        display: flex;
        align-items: center;
        gap: 0.4rem;
        font-weight: 650;
        line-height: 1.25;
    }
    .num {
        flex: none;
        display: inline-grid;
        place-items: center;
        width: 1.55rem;
        height: 1.55rem;
        border-radius: 50%;
        background: var(--c-stroke, var(--accent));
        color: #fff;
        font-size: 0.85rem;
    }
    .icon {
        font-size: 1.2rem;
    }
    p {
        margin: 0.35rem 0 0;
        font-size: 0.93rem;
        line-height: 1.4;
    }
</style>
