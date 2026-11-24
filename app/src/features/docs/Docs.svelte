<script lang="ts">
    // How UroProtocol works, for users: one module per topic, chosen from a list on the left. On a
    // phone the tab opens on the list alone; a module opens on its own page with a way back. The
    // diagrams are fixed HTML/CSS (src/docs). Static: no requests, no secrets.
    import { onMount } from 'svelte';
    import type { Nav } from '../../app/tabs';
    import { i18n, t } from '../../i18n/index.svelte';
    import { MODULES } from './content';
    import Diagram from './Diagram.svelte';
    import Rich from './Rich.svelte';

    // Every tab gets `nav` (app/tabs.ts); this one does not need it.
    let { nav: _nav }: { nav: Nav } = $props();

    let current = $state(0);
    const modules = $derived(MODULES[i18n.lang]);
    const mod = $derived(modules[current]!);

    /** Same breakpoint as the CSS below. */
    const PHONE = '(max-width: 760px)';
    let phone = $state(false);
    /** On a phone: a module is open (otherwise the list is shown). */
    let opened = $state(false);

    onMount(() => {
        const mq = window.matchMedia(PHONE);
        const update = () => (phone = mq.matches);
        update();
        mq.addEventListener('change', update);
        return () => mq.removeEventListener('change', update);
    });

    function open(i: number) {
        current = i;
        opened = true;
        if (phone) window.scrollTo({ top: 0 });
    }

    function backToList() {
        opened = false;
        window.scrollTo({ top: 0 });
    }
</script>

<div class="layout" lang={i18n.lang}>
    {#if !phone || !opened}
        <nav class="modules" aria-label={t('docs.modules')} data-testid="docs-modules">
            {#each modules as m, i (i)}
                <button
                    class:active={!phone && current === i}
                    onclick={() => open(i)}
                    data-testid={`docs-module-${i}`}
                >
                    <span class="badge">{i}</span>
                    <span class="text">
                        <span class="name">{m.title}</span>
                        {#if phone}<span class="sub"><Rich text={m.lead} /></span>{/if}
                    </span>
                    {#if phone}<span class="chevron" aria-hidden="true">›</span>{/if}
                </button>
            {/each}
        </nav>
    {/if}

    {#if !phone || opened}
    <article class="module" data-testid="docs">
        {#if phone}
            <button class="back" onclick={backToList} data-testid="docs-back">{t('docs.back')}</button>
        {/if}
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
            <button onclick={() => open(Math.max(0, current - 1))} disabled={current === 0} data-testid="docs-prev"
                >{t('docs.prev')}</button
            >
            <button
                class="primary"
                onclick={() => open(Math.min(modules.length - 1, current + 1))}
                disabled={current === modules.length - 1}
                data-testid="docs-next">{t('docs.next')}</button
            >
        </div>
    </article>
    {/if}
</div>

<style>
    .layout {
        position: relative;
        left: 50%;
        width: min(1100px, calc(100vw - 32px));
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
    .text {
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
        min-width: 0;
    }
    .back {
        margin-bottom: 0.75rem;
    }
    @media (max-width: 760px) {
        .layout {
            grid-template-columns: minmax(0, 1fr);
        }
        .modules {
            position: static;
            gap: 0.5rem;
        }
        .modules button {
            padding: 0.8rem 0.85rem;
            border-radius: 14px;
        }
        .name {
            font-weight: 600;
        }
        .sub {
            color: var(--muted);
            font-size: 0.85rem;
            line-height: 1.35;
        }
        .chevron {
            margin-left: auto;
            padding-left: 0.5rem;
            font-size: 1.5rem;
            color: var(--muted);
        }
    }
</style>
