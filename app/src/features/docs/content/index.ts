// Docs content by language. Both lists have the same modules in the same order, so switching the
// language keeps the open module.
import type { Lang } from '../../../i18n/index.svelte';
import { en } from './en';
import { ru } from './ru';
import type { Module } from './types';

export type { Module } from './types';
export const MODULES: Record<Lang, Module[]> = { en, ru };
