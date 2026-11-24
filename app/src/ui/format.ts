// Amounts as shown on the page: "1.2272 Gram". The coin's name comes from i18n (COIN).
import { COIN, i18n } from '../i18n/index.svelte';
import { tonAmount } from '../lib/notefile';

/** nanoton -> "1.2272 Gram". */
export function coins(nano: string): string {
    return `${tonAmount(nano)} ${COIN}`;
}

/** A rounded amount for people: nanoton -> "1.15" (to `digits` decimals, nearest, trailing zeros
 * dropped; 3 decimals if 2 would show a non-zero amount as 0). */
export function approx(nano: string | bigint, digits = 2): string {
    const n = BigInt(nano);
    const unit = 10n ** BigInt(9 - digits);
    const r = (n + unit / 2n) / unit;
    if (r === 0n && n > 0n && digits < 3) return approx(n, 3);
    const s = r.toString().padStart(digits + 1, '0');
    const whole = s.slice(0, -digits);
    const frac = s.slice(-digits).replace(/0+$/, '');
    return frac ? `${whole}.${frac}` : whole;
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
