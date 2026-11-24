<script lang="ts">
    // Fixed diagrams in HTML/CSS: boxes are elements, lines and arrows are CSS. Flows read top to
    // bottom everywhere; the mixing picture and horizontal fans sit side by side on wide screens,
    // joined by connectors, and fold into the same vertical layout on a phone (one set of boxes,
    // only the layout changes).
    import Arrow from './Arrow.svelte';
    import BoxView from './Box.svelte';
    import Connector from './Connector.svelte';
    import type { Diagram } from './content/types';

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
    {:else if diagram.kind === 'fan' && diagram.horizontal}
        <div class="hfan">
            <div class="single"><BoxView box={diagram.from} /></div>
            <div class="phone"><Arrow /></div>
            <Connector rows={diagram.to.length} dir="out" labels={diagram.labels} />
            <div class="list">
                {#each diagram.to as box, i (i)}
                    <div class="slot">
                        {#if diagram.labels?.[i]}<span class="tag phone">{diagram.labels[i]}</span>{/if}
                        <BoxView {box} />
                    </div>
                {/each}
            </div>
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
    {:else if diagram.kind === 'mix'}
        <div class="mix">
            <div class="list pairs">
                {#each diagram.left as box, i (i)}<div class="slot"><BoxView {box} /></div>{/each}
            </div>
            <div class="phone"><Arrow label="кладут" /></div>
            <Connector rows={diagram.left.length} dir="in" />
            <div class="single"><BoxView box={diagram.center} /></div>
            <div class="phone"><Arrow dashed label={diagram.hidden} /></div>
            <Connector rows={diagram.right.length} dir="out" dashed mid="?" />
            <div class="list pairs">
                {#each diagram.right as box, i (i)}<div class="slot"><BoxView {box} /></div>{/each}
            </div>
        </div>
        <p class="note wide">Пунктир: в сети не видно, какая монета ушла на какой адрес.</p>
    {/if}
</figure>

<style>
    .diagram {
        margin: 0 0 1rem;
        padding: 1.1rem;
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

    /* side by side: lists of boxes in equal rows, connectors stretched to the same rows */
    .mix {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 3.5rem minmax(0, 1fr) 4.5rem minmax(0, 1fr);
        align-items: stretch;
    }
    .hfan {
        display: grid;
        grid-template-columns: minmax(0, 0.9fr) 12rem minmax(0, 1.3fr);
        align-items: stretch;
        max-width: 980px;
        margin: 0 auto;
    }
    .list {
        display: grid;
        grid-auto-rows: 1fr;
    }
    .slot {
        display: flex;
        flex-direction: column;
        justify-content: center;
        gap: 0.3rem;
        padding: 0.35rem 0;
    }
    .single {
        align-self: center;
    }
    .phone {
        display: none;
    }
    .note {
        margin: 0.75rem 0 0;
        text-align: center;
        font-size: 0.85rem;
        color: var(--muted);
    }

    @media (max-width: 760px) {
        .diagram {
            padding: 0.75rem;
        }
        .grid {
            grid-template-columns: 1fr;
        }
        .mix,
        .hfan {
            display: flex;
            flex-direction: column;
        }
        .mix > :global(.conn),
        .hfan > :global(.conn),
        .note.wide {
            display: none;
        }
        .phone {
            display: block;
        }
        .tag.phone {
            display: inline-block;
        }
        .list {
            grid-auto-rows: auto;
            gap: 0.6rem;
        }
        .list.pairs {
            grid-template-columns: repeat(2, minmax(0, 1fr));
        }
        .slot {
            padding: 0;
        }
    }
</style>
