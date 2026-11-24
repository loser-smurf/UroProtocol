// The tabs of the app, in order. A new screen is one entry here and a folder in src/features.
import type { Component } from 'svelte';
import Check from '../features/check/Check.svelte';
import Deposit from '../features/deposit/Deposit.svelte';
import Docs from '../features/docs/Docs.svelte';
import Withdraw from '../features/withdraw/Withdraw.svelte';
import type { Key } from '../i18n/index.svelte';
import type { SessionNote } from '../lib/session.svelte';

/** What a screen may use to reach another one. */
export interface Nav {
    /** The note the Withdraw tab should open with (set by "Withdraw this deposit"). */
    readonly initialNote: SessionNote | null;
    toWithdraw(note: SessionNote): void;
}

export interface Tab {
    id: string;
    label: Key;
    icon: string;
    component: Component<{ nav: Nav }>;
}

export const TABS: Tab[] = [
    { id: 'deposit', label: 'tab.deposit', icon: '📥', component: Deposit },
    { id: 'withdraw', label: 'tab.withdraw', icon: '📤', component: Withdraw },
    { id: 'check', label: 'tab.check', icon: '🔎', component: Check },
    { id: 'docs', label: 'tab.docs', icon: '📖', component: Docs },
];
