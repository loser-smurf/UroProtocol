// The actions of the Pool tab, in order: picked with the switch at the top of the tab. A new
// action is one entry here and a folder in src/features.
import type { Component } from 'svelte';
import type { Key } from '../../i18n/index.svelte';
import type { SessionNote } from '../../lib/session.svelte';
import Check from '../check/Check.svelte';
import Deposit from '../deposit/Deposit.svelte';
import Withdraw from '../withdraw/Withdraw.svelte';

/** What an action may use to reach another one. */
export interface Nav {
    /** The note the Withdraw action should open with (set by "Withdraw this deposit"). */
    readonly initialNote: SessionNote | null;
    toWithdraw(note: SessionNote): void;
}

export interface Action {
    id: string;
    label: Key;
    component: Component<{ nav: Nav }>;
    /** Shown in developer mode only. */
    dev?: boolean;
}

export const ACTIONS: Action[] = [
    { id: 'deposit', label: 'tab.deposit', component: Deposit },
    { id: 'withdraw', label: 'tab.withdraw', component: Withdraw },
    { id: 'check', label: 'tab.check', component: Check, dev: true },
];
