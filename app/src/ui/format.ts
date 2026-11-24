// Amounts as shown on the page: "1.2272 Gram". The coin's name comes from i18n (COIN).
import { COIN } from '../i18n/index.svelte';
import { tonAmount } from '../lib/notefile';

/** nanoton -> "1.2272 Gram". */
export function coins(nano: string): string {
    return `${tonAmount(nano)} ${COIN}`;
}
