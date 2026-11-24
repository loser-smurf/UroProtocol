// Shape of the Docs content: one module per topic, each with fixed diagrams drawn in HTML/CSS
// (Diagram.svelte) and explanation cards. Text may use **bold**. A language adds one file with a
// `Module[]` in the same order (content/index.ts).

/** Obsidian-style colours: 1 red, 2 orange, 3 yellow, 4 green, 5 cyan, 6 purple. */
export type Color = 1 | 2 | 3 | 4 | 5 | 6;

export interface Box {
    icon?: string;
    title: string;
    text?: string;
    color?: Color;
}

export type Diagram =
    /** Boxes left to right, an arrow (optionally labelled) between each pair. */
    | { kind: 'flow'; title?: string; steps: Box[]; labels?: string[]; numbered?: boolean }
    /** One box with arrows to several boxes; `horizontal`: side by side on wide screens. */
    | { kind: 'fan'; title?: string; from: Box; to: Box[]; labels?: string[]; horizontal?: boolean }
    /** Several boxes into one, and out to several others; which goes where is unknown. */
    | { kind: 'mix'; title?: string; left: Box[]; center: Box; right: Box[]; hidden: string };

export interface Table {
    head: string[];
    rows: string[][];
}

export interface Card {
    icon?: string;
    title: string;
    text?: string[];
    table?: Table;
    color?: Color;
}

export interface Module {
    title: string;
    lead: string;
    diagrams: Diagram[];
    cards: Card[];
}
