<script lang="ts">
    // Fixed diagrams in HTML/CSS: boxes are elements, arrows are CSS. Stacks vertically on a phone.
    import Arrow from './Arrow.svelte';
    import BoxView from './Box.svelte';
    import type { Diagram } from './modules';

    let { diagram }: { diagram: Diagram } = $props();
</script>

<figure class="diagram" data-testid="docs-diagram">
    {#if diagram.title}<figcaption>{diagram.title}</figcaption>{/if}

    {#if diagram.kind === 'flow'}
        <div class="flow">
            {#each diagram.steps as step, i (i)}
                {#if i > 0}<Arrow label={diagram.labels?.[i - 1] ?? ''} />{/if}
                <div class="cell"><BoxView box={step} num={diagram.numbered ? i + 1 : null} /></div>
            {/each}
        </div>
    {:else if diagram.kind === 'fan'}
        <div class="fan">
            <div class="source"><BoxView box={diagram.from} /></div>
            <div class="stem"><Arrow turn={false} /></div>
            <div class="targets">
                {#each diagram.to as box, i (i)}
                    <div class="target">
                        <Arrow turn={false} label={diagram.labels?.[i] ?? ''} />
                        <BoxView {box} />
                    </div>
                {/each}
            </div>
        </div>
    {:else}
        <div class="mix">
            <div class="side left">
                {#each diagram.left as box, i (i)}
                    <div class="item"><BoxView {box} /><Arrow turn={false} /></div>
                {/each}
            </div>
            <div class="bracket"></div>
            <div class="stem"><Arrow turn={false} /></div>
            <div class="middle"><BoxView box={diagram.center} /></div>
            <div class="stem"><Arrow turn={false} dashed label={diagram.hidden} /></div>
            <div class="bracket dashed"></div>
            <div class="side right">
                {#each diagram.right as box, i (i)}
                    <div class="item"><Arrow turn={false} dashed /><BoxView {box} /></div>
                {/each}
            </div>
        </div>
    {/if}
</figure>

<style>
    .diagram {
        margin: 0 0 1rem;
        padding: 1rem;
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 16px;
    }
    figcaption {
        font-weight: 650;
        margin-bottom: 0.75rem;
        color: var(--muted);
    }

    /* flow */
    .flow {
        display: flex;
        align-items: stretch;
    }
    .flow .cell {
        flex: 1 1 0;
        min-width: 0;
    }

    /* fan: source | stem | bracket + targets */
    .fan {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 2.6rem minmax(0, 1.6fr);
        align-items: center;
    }
    .targets {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        border-left: 2px solid var(--muted);
        padding: 0.2rem 0;
    }
    .target {
        display: grid;
        grid-template-columns: 6.5rem minmax(0, 1fr);
        align-items: center;
    }

    /* mix: left items | bracket | stem | centre | stem | bracket | right items */
    .mix {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 2px 2.6rem minmax(0, 1fr) 6.5rem 2px minmax(0, 1fr);
        align-items: center;
    }
    .side {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
    }
    .item {
        display: grid;
        align-items: center;
    }
    .left .item {
        grid-template-columns: minmax(0, 1fr) 2.6rem;
    }
    .right .item {
        grid-template-columns: 2.6rem minmax(0, 1fr);
    }
    .bracket {
        align-self: stretch;
        margin: 2.2rem 0;
        background: var(--muted);
    }
    .bracket.dashed {
        background: repeating-linear-gradient(180deg, var(--muted) 0 6px, transparent 6px 11px);
    }

    @media (max-width: 700px) {
        .flow {
            flex-direction: column;
        }
        .fan,
        .mix {
            grid-template-columns: 1fr;
            gap: 0.4rem;
        }
        .targets {
            border-left: 0;
        }
        .target {
            grid-template-columns: 1fr;
        }
        .target :global(.arrow .line) {
            display: none;
        }
        .stem,
        .bracket,
        .item :global(.arrow) {
            display: none;
        }
        .side {
            display: grid;
            grid-template-columns: 1fr 1fr;
        }
        .item {
            grid-template-columns: 1fr !important;
        }
        .source::after,
        .middle::before,
        .middle::after {
            content: '↓';
            display: block;
            text-align: center;
            color: var(--muted);
            font-size: 1.3rem;
        }
    }
</style>
