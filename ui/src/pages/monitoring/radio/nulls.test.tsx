// @vitest-environment happy-dom
/**
 * What the backend has nothing for, on every screen of the feature: `null`
 * and a field that is not there are the same "not known", whichever of the
 * two the engine turns out to write.
 */

import { afterEach, expect, it, vi } from 'vitest';
import type { Evaluation } from '@/api/types/radio';
import { evaluation, link, NOW, survey, unprepared, type RadioWorld } from '../../../../tests/support/radio';
import { newWorld } from '../../../../tests/support/radioClient';
import { withNulls, withoutNulls } from '../../../../tests/support/radioNulls';
import { later, mount, press, rowsOf, unmount } from '../../../../tests/support/radioScreen';
import { RadioLinkPage, RadioTab } from '.';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);
vi.mock('../MetricChart', () => ({ MetricChart: ({ title }: { title: string }) => <figure>{title}</figure> }));

afterEach(unmount);

/** The small world, and a link for each kind of answer that has gaps of its own. */
function links(): ReturnType<typeof link>[] {
  const pair = (id: string, over: Partial<Parameters<typeof link>[0]>) =>
    link({
      id,
      master: { name: `${id}-a`, device_id: 'd-hq', mac: '48:8f:5a:00:01:01' },
      slave: { name: `${id}-b`, device_id: 'd-depot', mac: '48:8f:5a:00:01:02' },
      ...over,
    });
  const judged = (id: string, over: Partial<Evaluation>) => pair(id, { evaluation: evaluation(id, over) });
  return [
    judged('failed', { ok: false, error: null }),
    judged('no-need', { need: null, current: null, achieved: null, candidates: [], best: null, gain: null, decision: 'stay', held_by: [] }),
    judged('half-need', { need: { down_bps: 40_000_000, source: 'traffic', airtime: { down: 0.6, up: 0.4, from: 'assumed' } } }),
    pair('unprepared', { evaluation: unprepared('unprepared') }),
    pair('theirs', { master: { name: 'their-ap', mac: '48:8f:5a:00:01:03' }, evaluation: evaluation('theirs') }),
    pair('nothing-read', {
      master: { name: 'silent-a', device_id: 'd-hq', mac: '48:8f:5a:00:01:04', radio: null, peer: null, read_at: null },
      slave: { name: 'silent-b', device_id: 'd-depot', mac: '48:8f:5a:00:01:05', radio: null, peer: null, read_at: null },
    }),
    pair('sparse', {
      master: {
        name: 'sparse-a',
        device_id: 'd-hq',
        mac: '48:8f:5a:00:01:06',
        radio: { width_mhz: null, offset_mhz: null, country: null, noise_floor_dbm: null, protocol: null, mode: null },
        peer: { snr_db: null, tx_quality_pct: null, rx_quality_pct: null, quality_kind: null, uptime_s: null, distance_m: null, signal_chains: null },
        reach: { last_test: { change_id: 'ch-1', at: NOW - 86_400_000, passed: true, seen: '' } },
      },
      surveys: [
        survey('measured', 'sparse', {
          measures: 'usage',
          working: null,
          noise_floor_dbm: null,
          outage_s: null,
          networks: null,
          rows: [{ control_mhz: 5745, busy_pct: 12 }, { control_mhz: 5765, width_mhz: 20 }],
        }),
      ],
      moves: [{ at: NOW - 86_400_000, from: null, to: null, to_mhz: 5745, by: 'unknown' }],
    }),
  ];
}

/**
 * What stands on the page, piece by piece, with what only a pointer or a
 * screen reader is told: a difference is then one line of the report.
 */
function pieces(): string[] {
  return [...document.body.querySelectorAll('*')]
    .map((element) =>
      [
        ...[...element.childNodes].filter((node) => node.nodeType === Node.TEXT_NODE).map((node) => node.textContent),
        element.getAttribute('aria-label'),
        element.getAttribute('title'),
        element.hasAttribute('disabled') ? '(disabled)' : null,
      ]
        .filter(Boolean)
        .join(' ')
        .trim(),
    )
    .filter(Boolean);
}

/** Every screen of a world whose answers pass through `wire`. */
async function everything(wire: (method: string, answer: unknown) => unknown): Promise<Map<string, string[]>> {
  const world: RadioWorld = newWorld();
  world.links.push(...links());
  world.ledger = [
    { device_id: 'd-tower-a', name: 'nocturne-guard-1', change_id: 'ch-9', restores: [], armed_at: NOW - 60_000, due_at: NOW + 60_000, open: true },
  ];
  const reply = world.reply.bind(world);
  world.reply = async (method, params) => wire(method, await reply(method, params));

  const said = new Map<string, string[]>();
  const read = async (name: string) => {
    // A row without a last move asks for it, once it is there itself.
    await later();
    said.set(name, pieces());
  };
  await mount(<RadioTab />);
  await read('the list');
  unmount();
  for (const { detail, surveys } of world.links) {
    const { id } = detail.link;
    await mount(<RadioLinkPage id={id} onBack={() => undefined} />, `/monitoring/radio?link=${id}`);
    await read(id);
    if (surveys.length > 0) {
      await press(rowsOf('Surveys of this link')[0]?.[0] ?? '');
      await read(`${id}, its latest survey`);
    }
    unmount();
  }
  return said;
}

// Every screen of the feature, twice: more than a test usually does.
it('what the engine has nothing for reads the same whether it writes null or leaves the field out', { timeout: 60_000 }, async () => {
  const written = await everything(withNulls);
  const left = await everything(withoutNulls);
  expect(written.size).toBe(16);
  for (const [screen, words] of written) {
    expect(words.length, screen).toBeGreaterThan(40);
    expect(left.get(screen), screen).toEqual(words);
    expect(words.filter((piece) => /\b(null|undefined|NaN|Infinity|1970)\b/.test(piece)), screen).toEqual([]);
  }
});
