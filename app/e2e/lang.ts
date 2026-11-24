import type { Page } from '@playwright/test';

/** Picks a language: two buttons on wide screens, the "RU ▾" menu on a phone (< 480 px). */
export async function pickLang(page: Page, lang: 'en' | 'ru') {
    const menu = page.getByTestId('lang-menu');
    if (await menu.isVisible()) await menu.click();
    await page.getByTestId(`lang-${lang}`).click();
}
