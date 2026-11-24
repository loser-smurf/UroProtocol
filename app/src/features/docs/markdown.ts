// **bold** and `code` in Docs text, parsed to data and rendered by Svelte (no HTML strings).

export interface Span {
    text: string;
    bold?: boolean;
    code?: boolean;
}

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
