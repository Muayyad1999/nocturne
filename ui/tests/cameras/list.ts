/** What *My cameras* adds to the walks over every screen of cameras. */

import { expect } from '@playwright/test';
import { goTo } from '../support/app';
import { FORTY, type Stop, type Task } from '../support/cameras';

export const stops: Stop[] = [
  {
    name: 'the list',
    open: async (page) => {
      await goTo(page, '/cameras?by=none');
      await expect(page.getByRole('table', { name: 'Cameras' })).toBeVisible();
    },
    each: 'tbody tr[aria-selected]',
  },
  {
    name: 'the list on a narrow window',
    open: async (page) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await goTo(page, '/cameras?by=none');
      await expect(page.getByRole('heading', { name: 'Cameras' }).first()).toBeVisible();
    },
    each: 'section li:has(a[href*="/cameras/c/"])',
  },
  {
    name: 'a camera',
    open: async (page, { rpc }) => {
      const { rows } = await rpc<{ rows: { device_id: string }[] }>('cameras.list', { q: 'Hall 1' });
      await goTo(page, `/cameras/c/${rows[0]?.device_id}`);
      await expect(page.getByText('Where it hangs')).toBeVisible();
    },
    each: 'main',
  },
  {
    name: 'the ports of a box',
    open: async (page, { rpc }) => {
      const boxes = await rpc<{ device_id: string; what: string }[]>('cameras.switches');
      const box = boxes.find((one) => one.what === 'box');
      await goTo(page, `/cameras?box=${box?.device_id}`);
      await expect(page.getByRole('dialog').getByRole('table')).toBeVisible();
    },
    each: '[role="dialog"] tbody tr',
  },
  {
    name: 'the palette',
    open: async (page) => {
      await goTo(page, '/cameras/first');
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type('hall');
      await expect(page.getByRole('group', { name: 'Cameras' }).getByRole('option').first()).toBeVisible();
    },
    each: '[role="group"][aria-label="Cameras"] [role="option"]',
  },
];

export const tasks: Task[] = [
  {
    name: 'nine cameras behind one unnamed port get their building',
    presses: 5,
    run: async (hands) => {
      await hands.click('Cameras', 'link');
      await hands.click(/^Name what is there/);
      await hands.write('HALL-BOX');
      await hands.key('Enter');
    },
    done: async (page, { rpc }) => {
      // The core stands in the main building, and so does what hangs on it.
      await expect
        .poll(async () => {
          const { total } = await rpc<{ total: number }>('cameras.list', { q: 'Hall', place: 'Main building' });
          return total;
        })
        .toBe(FORTY.filter((row) => row.name.startsWith('Hall')).length);
      await expect(page.getByRole('row').filter({ hasText: 'HALL-BOX' }).first()).toBeVisible();
    },
  },
  {
    name: 'where a camera is, by its number',
    presses: 3,
    run: async (hands) => {
      await hands.key('ControlOrMeta+k');
      await hands.write('14');
      await hands.key('Enter');
    },
    done: async (page) => {
      await expect(page.getByText(/^Attic 2 \(camera 14\), .*ATTIC-B, port 2/)).toBeVisible();
    },
  },
];
