<script lang="ts">
    // How UroProtocol works, for users: one module per topic, chosen from a list on the left. The
    // diagrams are fixed HTML/CSS (src/docs). Static: no requests, no secrets.
    import Diagram from '../docs/Diagram.svelte';
    import { MODULES } from '../docs/modules';
    import Rich from '../docs/Rich.svelte';

    let current = $state(0);
    const mod = $derived(MODULES[current]!);
</script>

<div class="layout" lang="ru">
    <nav class="modules" aria-label="Модули" data-testid="docs-modules">
        {#each MODULES as m, i (m.title)}
            <button class:active={current === i} onclick={() => (current = i)} data-testid={`docs-module-${i}`}>
                <span class="badge">{i}</span><span>{m.title}</span>
            </button>
        {/each}
    </nav>

    <article class="module" data-testid="docs">
        <h2>{mod.title}</h2>
        <p class="lead"><Rich text={mod.lead} /></p>
        {#each mod.diagrams as d, i (`${current}-${i}`)}
            <Diagram diagram={d} />
        {/each}
        <div class="cards">
            {#each mod.cards as c, i (`${current}-${i}`)}
                <section class={`card-item c${c.color ?? 0}`} class:wide={c.table !== undefined}>
                    <h3>{#if c.icon}<span class="icon">{c.icon}</span>{/if}{c.title}</h3>
                    {#each c.text ?? [] as t, j (j)}<p><Rich text={t} /></p>{/each}
                    {#if c.table}
                        <div class="scroll">
                            <table>
                                <thead>
                                    <tr>{#each c.table.head as h, j (j)}<th>{h}</th>{/each}</tr>
                                </thead>
                                <tbody>
                                    {#each c.table.rows as r, k (k)}
                                        <tr>{#each r as cell, j (j)}<td><Rich text={cell} /></td>{/each}</tr>
                                    {/each}
                                </tbody>
                            </table>
                        </div>
                    {/if}
                </section>
            {/each}
        </div>
        <div class="pager">
            <button onclick={() => (current = Math.max(0, current - 1))} disabled={current === 0} data-testid="docs-prev"
                >← Назад</button
            >
            <button
                class="primary"
                onclick={() => (current = Math.min(MODULES.length - 1, current + 1))}
                disabled={current === MODULES.length - 1}
                data-testid="docs-next">Дальше →</button
            >
        </div>
    </article>
</div>

<style>
    .layout {
        position: relative;
        left: 50%;
        width: min(1240px, calc(100vw - 32px));
        transform: translateX(-50%);
        margin-top: 1rem;
        display: grid;
        grid-template-columns: 240px minmax(0, 1fr);
        gap: 1.25rem;
        align-items: start;
    }
    .modules {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        position: sticky;
        top: 1rem;
    }
    .modules button {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        text-align: left;
        padding: 0.55rem 0.7rem;
        border-radius: 10px;
        line-height: 1.25;
    }
    .modules button.active {
        border-color: var(--accent);
        color: var(--accent);
    }
    .badge {
        flex: none;
        display: inline-grid;
        place-items: center;
        width: 1.7rem;
        height: 1.7rem;
        border-radius: 50%;
        background: var(--line);
        color: var(--fg);
        font-size: 0.85rem;
        font-weight: 600;
    }
    .modules button.active .badge {
        background: var(--accent);
        color: #fff;
    }
    h2 {
        margin: 0 0 0.3rem;
        font-size: 1.6rem;
    }
    .lead {
        margin: 0 0 1rem;
        color: var(--muted);
        font-size: 1.05rem;
    }
    .cards {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
        gap: 0.8rem;
    }
    .card-item {
        overflow-wrap: anywhere;
        hyphens: auto;
        background: var(--card);
        border: 1px solid var(--line);
        border-top: 4px solid var(--c-stroke, var(--line));
        border-radius: 14px;
        padding: 0.85rem 1rem;
        min-width: 0;
    }
    .card-item.wide {
        grid-column: 1 / -1;
    }
    h3 {
        margin: 0 0 0.4rem;
        font-size: 1.02rem;
        display: flex;
        gap: 0.4rem;
        align-items: center;
    }
    .icon {
        font-size: 1.2rem;
    }
    .card-item p {
        margin: 0 0 0.35rem;
        font-size: 0.95rem;
    }
    .scroll {
        overflow-x: auto;
    }
    table {
        width: 100%;
        border-collapse: collapse;
        font-size: 0.93rem;
    }
    th,
    td {
        text-align: left;
        padding: 0.45rem 0.6rem;
        border-bottom: 1px solid var(--line);
    }
    th {
        color: var(--muted);
        font-weight: 600;
    }
    tbody tr:last-child td {
        border-bottom: none;
    }
    .pager {
        display: flex;
        justify-content: space-between;
        margin-top: 1.25rem;
    }
    .module {
        min-width: 0;
    }
    @media (max-width: 760px) {
        .layout {
            grid-template-columns: minmax(0, 1fr);
        }
        .modules {
            position: static;
            flex-direction: row;
            overflow-x: auto;
            padding-bottom: 0.3rem;
        }
        .modules button {
            flex: none;
        }
    }
</style>
