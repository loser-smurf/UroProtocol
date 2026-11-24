// The tabs of the app, in order. A new screen is one entry here and a folder in src/features.
import type { Component } from 'svelte';
import Dev from '../features/dev/Dev.svelte';
import Docs from '../features/docs/Docs.svelte';
import Pool from '../features/pool/Pool.svelte';
import type { Key } from '../i18n/index.svelte';

export interface Tab {
    id: string;
    label: Key;
    component: Component;
}

export const TABS: Tab[] = [
    { id: 'pool', label: 'tab.pool', component: Pool },
    { id: 'docs', label: 'tab.docs', component: Docs },
    { id: 'dev', label: 'tab.dev', component: Dev },
];
