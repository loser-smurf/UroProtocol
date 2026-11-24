<script lang="ts">
    // Lines between a column of `rows` boxes and a single box, drawn with CSS: each row has a stub to
    // a vertical bus, and a trunk joins the bus to the single box. `in`: the rows are on the left
    // (many -> one); `out`: the single box is on the left (one -> many). Stretches to the row
    // heights of the neighbouring column (same grid rows), so the stubs line up with the boxes.
    let {
        rows,
        dir,
        dashed = false,
        labels = [],
        mid = '',
    }: { rows: number; dir: 'in' | 'out'; dashed?: boolean; labels?: string[]; mid?: string } = $props();
</script>

<div class={`conn ${dir}`} class:dashed aria-hidden="true">
    {#each Array.from({ length: rows }, (_, i) => i) as i (i)}
        <div class="cell" class:first={i === 0} class:last={i === rows - 1}>
            <span class="stub"></span>
            <span class="bus"></span>
            {#if dir === 'out'}<span class="head"></span>{/if}
            {#if labels[i]}<span class="label">{labels[i]}</span>{/if}
        </div>
    {/each}
    <span class="trunk"></span>
    {#if dir === 'in'}<span class="trunk-head"></span>{/if}
    {#if mid}<span class="mid">{mid}</span>{/if}
</div>

<style>
    .conn {
        --c: var(--muted);
        position: relative;
        display: grid;
        grid-auto-rows: 1fr;
        align-self: stretch;
        color: var(--c);
    }
    .cell {
        position: relative;
    }
    .stub,
    .bus,
    .trunk {
        position: absolute;
        background: var(--c);
    }
    .dashed .stub,
    .dashed .trunk {
        background: repeating-linear-gradient(90deg, var(--c) 0 6px, transparent 6px 11px);
    }
    .dashed .bus {
        background: repeating-linear-gradient(180deg, var(--c) 0 6px, transparent 6px 11px);
    }
    .stub {
        top: calc(50% - 1px);
        height: 2px;
    }
    .in .stub {
        left: 0;
        right: 50%;
    }
    .out .stub {
        left: 50%;
        right: 10px;
    }
    .bus {
        left: calc(50% - 1px);
        width: 2px;
        top: 0;
        bottom: 0;
    }
    .first .bus {
        top: 50%;
    }
    .last .bus {
        bottom: 50%;
    }
    .trunk {
        top: calc(50% - 1px);
        height: 2px;
    }
    .in .trunk {
        left: 50%;
        right: 10px;
    }
    .out .trunk {
        left: 0;
        right: 50%;
    }
    .head,
    .trunk-head {
        position: absolute;
        right: 0;
        top: calc(50% - 6px);
        width: 0;
        height: 0;
        border-left: 10px solid var(--c);
        border-top: 6px solid transparent;
        border-bottom: 6px solid transparent;
    }
    .label {
        position: absolute;
        left: calc(50% + 8px);
        right: 12px;
        bottom: calc(50% + 4px);
        font-size: 0.75rem;
        line-height: 1.15;
        text-align: center;
        overflow-wrap: anywhere;
    }
    .mid {
        position: absolute;
        left: 50%;
        top: 50%;
        transform: translate(-50%, -50%);
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 999px;
        padding: 0.15rem 0.55rem;
        font-size: 0.78rem;
        white-space: nowrap;
        color: var(--fg);
    }
</style>
