<script lang="ts">
    // A read-only JSON Canvas board (the Obsidian `.canvas` format): groups, text cards and arrows,
    // drawn in one SVG. Pan by dragging, zoom with the wheel, a pinch or the buttons. Positions are
    // SVG attributes, so the strict CSP (style-src 'self') needs no change.
    import { onMount } from 'svelte';
    import { parse, type Block } from './markdown';

    type Side = 'top' | 'right' | 'bottom' | 'left';
    interface CanvasNode {
        id: string;
        type: 'text' | 'group';
        x: number;
        y: number;
        width: number;
        height: number;
        text?: string;
        label?: string;
        color?: string;
    }
    interface CanvasEdge {
        id: string;
        fromNode: string;
        fromSide: Side;
        toNode: string;
        toSide: Side;
        label?: string;
        color?: string;
    }

    let { source }: { source: string } = $props();

    const data = $derived(JSON.parse(source) as { nodes: CanvasNode[]; edges: CanvasEdge[] });
    const groups = $derived(data.nodes.filter((n) => n.type === 'group'));
    const cards = $derived(
        data.nodes.filter((n) => n.type === 'text').map((n) => ({ ...n, blocks: parse(n.text ?? '') as Block[] })),
    );
    const byId = $derived(new Map(data.nodes.map((n) => [n.id, n])));
    const bounds = $derived.by(() => {
        const xs = data.nodes.flatMap((n) => [n.x, n.x + n.width]);
        const ys = data.nodes.flatMap((n) => [n.y - (n.type === 'group' ? 40 : 0), n.y + n.height]);
        return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    });

    function anchor(n: CanvasNode, side: Side): [number, number] {
        if (side === 'top') return [n.x + n.width / 2, n.y];
        if (side === 'bottom') return [n.x + n.width / 2, n.y + n.height];
        if (side === 'left') return [n.x, n.y + n.height / 2];
        return [n.x + n.width, n.y + n.height / 2];
    }
    function normal(side: Side): [number, number] {
        return side === 'top' ? [0, -1] : side === 'bottom' ? [0, 1] : side === 'left' ? [-1, 0] : [1, 0];
    }
    const arrows = $derived(
        data.edges.flatMap((e) => {
            const a = byId.get(e.fromNode);
            const b = byId.get(e.toNode);
            if (!a || !b) return [];
            const [x1, y1] = anchor(a, e.fromSide);
            const [x2, y2] = anchor(b, e.toSide);
            const k = Math.max(60, Math.min(240, Math.hypot(x2 - x1, y2 - y1) / 2.5));
            const [n1x, n1y] = normal(e.fromSide);
            const [n2x, n2y] = normal(e.toSide);
            const d = `M ${x1} ${y1} C ${x1 + n1x * k} ${y1 + n1y * k}, ${x2 + n2x * k} ${y2 + n2y * k}, ${x2} ${y2}`;
            // Label at the curve's midpoint (t = 0.5 of the cubic).
            const mx = (x1 + 3 * (x1 + n1x * k) + 3 * (x2 + n2x * k) + x2) / 8;
            const my = (y1 + 3 * (y1 + n1y * k) + 3 * (y2 + n2y * k) + y2) / 8;
            return [{ id: e.id, d, label: e.label ?? '', mx, my, color: e.color ?? '' }];
        }),
    );

    // ---------------------------------------------------------------- view (the SVG viewBox)
    let svg: SVGSVGElement | undefined = $state();
    let view = $state({ x: 0, y: 0, w: 1000, h: 700 });
    const viewBox = $derived(`${view.x} ${view.y} ${view.w} ${view.h}`);
    /** Sets the view, kept so that at least a fifth of it still shows the board. */
    function setView(v: { x: number; y: number; w: number; h: number }) {
        const b = bounds;
        const x = Math.min(b.x + b.w - v.w * 0.2, Math.max(b.x - v.w * 0.8, v.x));
        const y = Math.min(b.y + b.h - v.h * 0.2, Math.max(b.y - v.h * 0.8, v.y));
        view = { ...v, x, y };
    }
    const MIN_W = 250;

    function aspect(): number {
        const r = svg?.getBoundingClientRect();
        return r && r.width > 0 ? r.height / r.width : 0.7;
    }
    /** Shows the rectangle whole, centred, keeping the element's aspect ratio. */
    function show(x: number, y: number, w: number, h: number, pad = 40) {
        const a = aspect();
        let vw = w + pad * 2;
        let vh = vw * a;
        if (vh < h + pad * 2) {
            vh = h + pad * 2;
            vw = vh / a;
        }
        setView({ x: x + w / 2 - vw / 2, y: y + h / 2 - vh / 2, w: vw, h: vh });
    }
    function fitAll() {
        show(bounds.x, bounds.y, bounds.w, bounds.h);
    }
    /** The start: the top of the board, as wide as the board. */
    function fitTop() {
        const w = bounds.w + 80;
        setView({ x: bounds.x - 40, y: bounds.y - 40, w, h: w * aspect() });
    }
    function fitGroup(g: CanvasNode) {
        show(g.x, g.y - 40, g.width, g.height + 40, 30);
    }
    function toBoard(clientX: number, clientY: number): [number, number] {
        const r = svg!.getBoundingClientRect();
        return [view.x + ((clientX - r.left) / r.width) * view.w, view.y + ((clientY - r.top) / r.height) * view.h];
    }
    function zoomAt(factor: number, cx: number, cy: number) {
        const maxW = Math.max(bounds.w, bounds.h / aspect()) * 1.6;
        const w = Math.min(maxW, Math.max(MIN_W, view.w * factor));
        const f = w / view.w;
        setView({ x: cx - (cx - view.x) * f, y: cy - (cy - view.y) * f, w, h: view.h * f });
    }
    function zoomButton(factor: number) {
        zoomAt(factor, view.x + view.w / 2, view.y + view.h / 2);
    }

    // Pointers: one drags, two pinch.
    const pointers = new Map<number, { x: number; y: number }>();
    let pinch: { dist: number } | null = null;
    function down(e: PointerEvent) {
        if ((e.target as Element).closest('a, button')) return;
        svg!.setPointerCapture(e.pointerId);
        pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
        if (pointers.size === 2) {
            const [p, q] = [...pointers.values()];
            pinch = { dist: Math.hypot(p!.x - q!.x, p!.y - q!.y) };
        }
    }
    function move(e: PointerEvent) {
        const prev = pointers.get(e.pointerId);
        if (!prev) return;
        const r = svg!.getBoundingClientRect();
        if (pointers.size === 1) {
            setView({
                ...view,
                x: view.x - ((e.clientX - prev.x) / r.width) * view.w,
                y: view.y - ((e.clientY - prev.y) / r.height) * view.h,
            });
        }
        pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
        if (pointers.size === 2 && pinch) {
            const [p, q] = [...pointers.values()];
            const dist = Math.hypot(p!.x - q!.x, p!.y - q!.y);
            if (dist > 0) {
                const [cx, cy] = toBoard((p!.x + q!.x) / 2, (p!.y + q!.y) / 2);
                zoomAt(pinch.dist / dist, cx, cy);
                pinch = { dist };
            }
        }
    }
    function up(e: PointerEvent) {
        pointers.delete(e.pointerId);
        if (pointers.size < 2) pinch = null;
    }

    onMount(() => {
        fitTop();
        const wheel = (e: WheelEvent) => {
            e.preventDefault();
            const [cx, cy] = toBoard(e.clientX, e.clientY);
            zoomAt(Math.exp(e.deltaY * (e.ctrlKey ? 0.01 : 0.0015)), cx, cy);
        };
        svg!.addEventListener('wheel', wheel, { passive: false });
        const ro = new ResizeObserver(() => setView({ ...view, h: view.w * aspect() }));
        ro.observe(svg!);
        return () => {
            svg!.removeEventListener('wheel', wheel);
            ro.disconnect();
        };
    });
</script>

{#snippet spans(list: { text: string; bold?: boolean; code?: boolean }[])}
    {#each list as s, i (i)}{#if s.code}<code>{s.text}</code>{:else if s.bold}<strong>{s.text}</strong>{:else}{s.text}{/if}{/each}
{/snippet}

<div class="frame" data-testid="docs-canvas">
    <div class="toolbar">
        <button onclick={() => zoomButton(1 / 1.3)} aria-label="Приблизить" data-testid="zoom-in">+</button>
        <button onclick={() => zoomButton(1.3)} aria-label="Отдалить" data-testid="zoom-out">−</button>
        <button onclick={fitAll} data-testid="zoom-fit">Вся схема</button>
        <span class="sep"></span>
        {#each groups as g (g.id)}
            <button class="chip" onclick={() => fitGroup(g)}>{g.label?.replace(/^(\d+)\..*$/, '$1')}</button>
        {/each}
    </div>
    <svg
        bind:this={svg}
        class="board"
        {viewBox}
        role="img"
        aria-label="Схема: как работает UroProtocol"
        onpointerdown={down}
        onpointermove={move}
        onpointerup={up}
        onpointercancel={up}
    >
        <defs>
            <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
                <path d="M 0 0 L 10 5 L 0 10 z" class="arrowhead" />
            </marker>
        </defs>
        {#each groups as g (g.id)}
            <rect class={`group c${g.color ?? '0'}`} x={g.x} y={g.y} width={g.width} height={g.height} rx="24" />
            <text class="group-label" x={g.x + 8} y={g.y - 14}>{g.label}</text>
        {/each}
        {#each arrows as a (a.id)}
            <path class={`edge c${a.color || '0'}`} d={a.d} marker-end="url(#arrow)" />
        {/each}
        {#each cards as n (n.id)}
            <rect class={`card c${n.color ?? '0'}`} x={n.x} y={n.y} width={n.width} height={n.height} rx="16" />
            <foreignObject x={n.x} y={n.y} width={n.width} height={n.height}>
                <div class="content" xmlns="http://www.w3.org/1999/xhtml">
                    {#each n.blocks as b, i (i)}
                        {#if b.kind === 'heading'}
                            {#if b.level === 1}<h1>{@render spans(b.spans)}</h1>{:else if b.level === 2}<h2>
                                    {@render spans(b.spans)}
                                </h2>{:else}<h3>{@render spans(b.spans)}</h3>{/if}
                        {:else if b.kind === 'item'}
                            <p class="item">{@render spans(b.spans)}</p>
                        {:else if b.kind === 'table'}
                            <table>
                                <thead><tr>{#each b.head as c, j (j)}<th>{@render spans(c)}</th>{/each}</tr></thead>
                                <tbody>
                                    {#each b.rows as r, k (k)}<tr>{#each r as c, j (j)}<td>{@render spans(c)}</td>{/each}</tr>{/each}
                                </tbody>
                            </table>
                        {:else}
                            <p>{@render spans(b.spans)}</p>
                        {/if}
                    {/each}
                </div>
            </foreignObject>
        {/each}
        {#each arrows as a (a.id)}
            {#if a.label}
                <text class="edge-label" x={a.mx} y={a.my} paint-order="stroke">{a.label}</text>
            {/if}
        {/each}
    </svg>
    <p class="hint muted">Тяни мышью или пальцем, крути колесо или сведи пальцы, чтобы приблизить. Цифры сверху — переход к разделу.</p>
</div>

<style>
    .frame {
        position: relative;
        left: 50%;
        width: min(1400px, calc(100vw - 32px));
        transform: translateX(-50%);
        margin-top: 1rem;
    }
    .toolbar {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
        align-items: center;
        margin-bottom: 0.5rem;
    }
    .toolbar button {
        padding: 0.3rem 0.7rem;
        font-size: 0.95rem;
    }
    .toolbar .chip {
        min-width: 2.2rem;
        padding: 0.3rem 0.5rem;
        border-radius: 999px;
    }
    .sep {
        width: 1px;
        height: 1.4rem;
        background: var(--line);
        margin: 0 0.25rem;
    }
    .board {
        display: block;
        width: 100%;
        height: 78vh;
        min-height: 420px;
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 14px;
        touch-action: none;
        user-select: none;
        cursor: grab;
    }
    .board:active {
        cursor: grabbing;
    }
    .hint {
        font-size: 0.85rem;
        margin: 0.4rem 0 0;
    }
    /* Obsidian canvas colours: 1 red, 2 orange, 3 yellow, 4 green, 5 cyan, 6 purple. */
    .group {
        fill: var(--g-fill, rgba(127, 127, 127, 0.05));
        stroke: var(--g-stroke, var(--line));
        stroke-width: 3;
    }
    .card {
        fill: var(--c-fill, var(--card));
        stroke: var(--c-stroke, var(--line));
        stroke-width: 2.5;
    }
    .c1 {
        --g-fill: rgba(233, 49, 71, 0.06);
        --g-stroke: #e93147;
        --c-fill: #fdecee;
        --c-stroke: #e93147;
    }
    .c2 {
        --g-fill: rgba(236, 117, 0, 0.06);
        --g-stroke: #ec7500;
        --c-fill: #fdf1e5;
        --c-stroke: #ec7500;
    }
    .c3 {
        --g-fill: rgba(224, 172, 0, 0.07);
        --g-stroke: #e0ac00;
        --c-fill: #fdf7e2;
        --c-stroke: #e0ac00;
    }
    .c4 {
        --g-fill: rgba(8, 185, 78, 0.06);
        --g-stroke: #08b94e;
        --c-fill: #e8f8ee;
        --c-stroke: #08b94e;
    }
    .c5 {
        --g-fill: rgba(0, 191, 188, 0.06);
        --g-stroke: #00bfbc;
        --c-fill: #e4f7f7;
        --c-stroke: #00bfbc;
    }
    .c6 {
        --g-fill: rgba(120, 82, 238, 0.06);
        --g-stroke: #7852ee;
        --c-fill: #efeafd;
        --c-stroke: #7852ee;
    }
    @media (prefers-color-scheme: dark) {
        .c1 {
            --c-fill: #3a1d22;
        }
        .c2 {
            --c-fill: #3a2a18;
        }
        .c3 {
            --c-fill: #37301a;
        }
        .c4 {
            --c-fill: #18321f;
        }
        .c5 {
            --c-fill: #173333;
        }
        .c6 {
            --c-fill: #29213f;
        }
    }
    .group-label {
        fill: var(--fg);
        font-size: 34px;
        font-weight: 700;
    }
    .edge {
        fill: none;
        stroke: var(--c-stroke, var(--muted));
        stroke-width: 3;
    }
    .arrowhead {
        fill: var(--muted);
    }
    .edge-label {
        fill: var(--fg);
        stroke: var(--card);
        stroke-width: 8px;
        font-size: 24px;
        text-anchor: middle;
        dominant-baseline: middle;
    }
    .content {
        box-sizing: border-box;
        width: 100%;
        height: 100%;
        overflow: hidden;
        padding: 18px 22px;
        color: var(--fg);
        font-size: 24px;
        line-height: 1.38;
    }
    .content h1 {
        font-size: 44px;
        margin: 0 0 8px;
    }
    .content h2 {
        font-size: 32px;
        margin: 0 0 6px;
    }
    .content h3 {
        font-size: 28px;
        margin: 0 0 6px;
    }
    .content p {
        margin: 0 0 6px;
    }
    .content .item {
        padding-left: 1em;
        text-indent: -0.8em;
    }
    .content .item::before {
        content: '• ';
    }
    .content table {
        border-collapse: collapse;
        width: 100%;
        font-size: 21px;
        margin: 4px 0 8px;
    }
    .content th,
    .content td {
        border-bottom: 1px solid var(--line);
        padding: 4px 6px;
        text-align: left;
    }
    .content code {
        font-size: 0.9em;
    }
</style>
