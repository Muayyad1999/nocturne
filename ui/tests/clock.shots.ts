/**
 * `pnpm shots` — the question whether the computer's date is right, in the
 * sizes it has to fit and in both themes. The mock answers: no test can set
 * the clock of a real server wrong without setting this computer's.
 */

import { mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test, type Page } from '@playwright/test';
import { goTo, openApp, settle, type Theme } from './support/app';

const SHOTS = resolve(fileURLToPath(new URL('./shots/clock', import.meta.url)));
const THEME_FOLDER: Record<Theme, string> = { dark: 'night', light: 'day' };

const AHEAD = {
  doubt: 'ahead',
  computer: Date.UTC(2036, 1, 14, 12),
  counted: Date.UTC(2027, 0, 3, 12),
  kept_longer_ms: 0,
  can_confirm: true,
};
const BEHIND = { ...AHEAD, doubt: 'behind', computer: Date.UTC(2015, 0, 1, 12), can_confirm: false };
const LONG_PAUSE = { ...AHEAD, doubt: null, counted: AHEAD.computer, kept_longer_ms: 41.5 * 86_400_000 };

async function show(page: Page, route: string, theme: Theme, status: object): Promise<void> {
  await openApp(page, '/', { theme, latency: 0 });
  await page.evaluate((answer) => {
    const mock = window.__NOCTURNE_MOCK__;
    mock?.handle('clock.status', () => answer);
    mock?.handle('app.methods', () => ['settings.get', 'settings.set']);
    mock?.handle('settings.get', () => ({ theme: 'dark', density: 'comfortable', time_format: '24h' }));
    mock?.emit('clock.changed', answer);
  }, status);
  await goTo(page, route);
  await settle(page);
}

for (const theme of ['dark', 'light'] as const) {
  test(`the clock, ${THEME_FOLDER[theme]}`, async ({ page }) => {
    const folder = join(SHOTS, THEME_FOLDER[theme]);
    await mkdir(folder, { recursive: true });
    const shot = (name: string) => page.screenshot({ path: join(folder, `${name}.png`) });
    for (const width of [1440, 1024, 390]) {
      await page.setViewportSize({ width, height: 800 });
      await show(page, '/devices', theme, AHEAD);
      await page.getByText('Is it really 14 February 2036?').waitFor();
      await shot(`ahead-${width}`);
      await show(page, '/devices', theme, BEHIND);
      await page.getByText('Set it right there').waitFor();
      await shot(`behind-${width}`);
    }
    await page.setViewportSize({ width: 1440, height: 800 });
    await show(page, '/devices', theme, AHEAD);
    await page.getByRole('button', { name: 'Yes, the date is right' }).click();
    await page.getByRole('button', { name: 'It is 14 February 2036' }).waitFor();
    await settle(page);
    await shot('second-question');
    await show(page, '/settings/general', theme, LONG_PAUSE);
    await page.getByText('at present by 41 days').waitFor();
    await shot('settings');
  });
}
