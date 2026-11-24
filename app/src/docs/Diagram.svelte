<script lang="ts">
    // Fixed vertical diagrams in HTML/CSS: boxes are elements, arrows are CSS. Read top to bottom on
    // any screen; groups of boxes sit in a grid that becomes one or two columns on a phone.
    import Arrow from './Arrow.svelte';
    import BoxView from './Box.svelte';
    import type { Diagram } from './modules';

    let { diagram }: { diagram: Diagram } = $props();
</script>

<figure class="diagram" data-testid="docs-diagram">
    {#if diagram.title}<figcaption>{diagram.title}</figcaption>{/if}

    {#if diagram.kind === 'flow'}
        <div class="column">
            {#each diagram.steps as step, i (i)}
                {#if i > 0}<Arrow label={diagram.labels?.[i - 1] ?? ''} />{/if}
                <BoxView box={step} num={diagram.numbered ? i + 1 : null} />
            {/each}
        </div>
    {:else if diagram.kind === 'fan'}
        <div class="column">
            <BoxView box={diagram.from} />
            <Arrow />
        </div>
        <div class="grid" class:two={diagram.to.length <= 2}>
            {#each diagram.to as box, i (i)}
                <div class="branch">
                    {#if diagram.labels?.[i]}<span class="tag">{diagram.labels[i]}</span>{/if}
                    <BoxView {box} />
                </div>
            {/each}
        </div>
    {:else}
        <div class="grid four">
            {#each diagram.left as box, i (i)}<BoxView {box} />{/each}
        </div>
        <div class="column">
            <Arrow label="кладут" />
            <BoxView box={diagram.center} />
            <Arrow dashed label={diagram.hidden} />
        </div>
        <div class="grid four">
            {#each diagram.right as box, i (i)}<BoxView {box} />{/each}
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
    .column {
        display: flex;
        flex-direction: column;
        max-width: 560px;
        margin: 0 auto;
    }
    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
        gap: 0.6rem;
    }
    .grid.two {
        grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
        max-width: 760px;
        margin: 0 auto;
    }
    .grid.four {
        grid-template-columns: repeat(4, minmax(0, 1fr));
    }
    .branch {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
    }
    .tag {
        align-self: flex-start;
        font-size: 0.78rem;
        color: var(--muted);
        border: 1px solid var(--line);
        border-radius: 999px;
        padding: 0.05rem 0.55rem;
    }
    @media (max-width: 700px) {
        .diagram {
            padding: 0.75rem;
        }
        .grid {
            grid-template-columns: 1fr;
        }
        .grid.four {
            grid-template-columns: repeat(2, minmax(0, 1fr));
        }
    }
</style>
