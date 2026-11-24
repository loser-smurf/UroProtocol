// Language of the interface: English or Russian. The choice is kept in localStorage — a per-viewer
// convenience with nothing secret in it, never sent anywhere. Default: the browser's language.
import { en, type Key } from './en';
import { ru } from './ru';

export type Lang = 'en' | 'ru';
export type { Key };

/** The coin's name in every amount on the page. */
export const COIN = 'Gram';

const STORAGE_KEY = 'uroprotocol-lang';
const DICTS: Record<Lang, Record<Key, string>> = { en, ru };

function initial(): Lang {
    try {
        const saved = localStorage.getItem(STORAGE_KEY);
        if (saved === 'en' || saved === 'ru') return saved;
    } catch {
        // storage blocked: fall back to the browser's language
    }
    return navigator.language?.toLowerCase().startsWith('ru') ? 'ru' : 'en';
}

export const i18n = $state({ lang: initial() });
document.documentElement.lang = i18n.lang;

export function setLang(lang: Lang): void {
    i18n.lang = lang;
    document.documentElement.lang = lang;
    try {
        localStorage.setItem(STORAGE_KEY, lang);
    } catch {
        // not remembered; still switched for this page
    }
}

/** The string for `key` in the current language, with {placeholders} filled ({coin} always). */
export function t(key: Key, params: Record<string, string | number> = {}): string {
    const all: Record<string, string | number> = { coin: COIN, ...params };
    return DICTS[i18n.lang][key].replace(/\{(\w+)\}/g, (m, name: string) => (name in all ? String(all[name]) : m));
}

/** The word for a count, from [one, few, many]: Russian rules ("1 депозит", "3 депозита",
 * "5 депозитов"); English uses one and many. */
export function plural(n: number, forms: [Key, Key, Key]): string {
    const [one, few, many] = forms;
    if (i18n.lang === 'en') return t(n === 1 ? one : many);
    const m10 = n % 10;
    const m100 = n % 100;
    if (m10 === 1 && m100 !== 11) return t(one);
    if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return t(few);
    return t(many);
}

/** "12 s ago" / "3 min ago" / "1.5 h ago". */
export function ago(utime: number | null): string {
    if (utime === null) return '';
    const s = Math.max(0, Math.floor(Date.now() / 1000) - utime);
    if (s < 90) return t('common.ago.s', { n: s });
    if (s < 5400) return t('common.ago.min', { n: Math.round(s / 60) });
    return t('common.ago.h', { n: (s / 3600).toFixed(1) });
}
