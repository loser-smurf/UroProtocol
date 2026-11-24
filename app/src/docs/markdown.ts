// The small Markdown subset of the Docs canvas cards: headings, paragraphs, list items, tables,
// **bold** and `code`. Parsed to data and rendered by Svelte (no HTML strings, no {@html}).

export interface Span {
    text: string;
    bold?: boolean;
    code?: boolean;
}

export type Block =
    | { kind: 'heading'; level: number; spans: Span[] }
    | { kind: 'paragraph'; spans: Span[] }
    | { kind: 'item'; spans: Span[] }
    | { kind: 'table'; head: Span[][]; rows: Span[][][] };

export function inline(text: string): Span[] {
    const spans: Span[] = [];
    for (const part of text.split(/(\*\*[^*]+\*\*|`[^`]+`)/)) {
        if (!part) continue;
        if (part.startsWith('**') && part.endsWith('**') && part.length > 4)
            spans.push({ text: part.slice(2, -2), bold: true });
        else if (part.startsWith('`') && part.endsWith('`') && part.length > 2)
            spans.push({ text: part.slice(1, -1), code: true });
        else spans.push({ text: part });
    }
    return spans;
}

function cells(line: string): string[] {
    return line
        .trim()
        .replace(/^\|/, '')
        .replace(/\|$/, '')
        .split('|')
        .map((c) => c.trim());
}

export function parse(md: string): Block[] {
    const blocks: Block[] = [];
    const lines = md.split('\n');
    for (let i = 0; i < lines.length; i++) {
        const line = lines[i]!.trim();
        if (!line) continue;
        const h = /^(#{1,6})\s+(.*)$/.exec(line);
        if (h) {
            blocks.push({ kind: 'heading', level: h[1]!.length, spans: inline(h[2]!) });
        } else if (line.startsWith('|')) {
            const rows: string[][] = [];
            while (i < lines.length && lines[i]!.trim().startsWith('|')) {
                const r = cells(lines[i]!);
                if (!r.every((c) => /^:?-{3,}:?$/.test(c))) rows.push(r);
                i++;
            }
            i--;
            const [head = [], ...body] = rows;
            blocks.push({ kind: 'table', head: head.map(inline), rows: body.map((r) => r.map(inline)) });
        } else if (/^[-*]\s+/.test(line)) {
            blocks.push({ kind: 'item', spans: inline(line.replace(/^[-*]\s+/, '')) });
        } else {
            blocks.push({ kind: 'paragraph', spans: inline(line) });
        }
    }
    return blocks;
}
