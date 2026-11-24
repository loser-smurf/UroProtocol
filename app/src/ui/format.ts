// Amounts as shown on the page: "1.2272 Gram". The coin's name comes from i18n (COIN).
import { COIN, i18n } from '../i18n/index.svelte';
import { tonAmount } from '../lib/notefile';

/** nanoton -> "1.2272 Gram". */
export function coins(nano: string): string {
    return `${tonAmount(nano)} ${COIN}`;
}

/** A date and time without seconds, in the page's language: "24.11.2026, 15:47". */
export function dateTime(ms: number): string {
    return new Date(ms).toLocaleString(i18n.lang === 'ru' ? 'ru-RU' : 'en-GB', {
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    });
}
