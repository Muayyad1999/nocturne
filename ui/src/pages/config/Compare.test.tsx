// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { ConfigVersion, Coverage, DiffResult } from '@/api/types/config';
import { DevicePane, restartSentence, UnsavedPane } from './Compare';
import { NOWHERE, type HistoryPlace } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface Answer {
  data?: DiffResult;
  isError?: boolean;
  error?: RpcError;
  isPlaceholderData?: boolean;
}
const answers = vi.hoisted(() => ({ compare: {} as Answer, unsaved: {} as Answer, asked: [] as unknown[] }));
vi.mock('./data', () => ({
  useCompare: (params: unknown) => {
    answers.asked.push(params);
    return { isFetching: false, refetch: () => undefined, ...(params ? answers.compare : {}) };
  },
  useUnsavedLines: () => ({ isFetching: false, refetch: () => undefined, ...answers.unsaved }),
}));
vi.mock('./reveal', () => ({ askToReveal: () => Promise.resolve(true) }));

const AT = new Date(2026, 11, 22, 9, 14).getTime();

function version(device: string, number: number, partial: Partial<ConfigVersion> = {}): ConfigVersion {
  return {
    id: number * 100,
    number,
    device_id: device,
    kind: 'running',
    sha256: 'x',
    lines: 100,
    bytes: 1,
    first_seen: AT - 1_000_000,
    last_seen: AT,
    origin: 'manual',
    pinned: false,
    ...partial,
  };
}

const row = (id: string, name: string, partial: Partial<Coverage> = {}): Coverage => ({
  device_id: id,
  name,
  profile: 'cisco_ios',
  lab: false,
  versions: 2,
  saves_itself: false,
  running: { version_id: 1, number: 2, versions: 2, fetched_at: AT, lines: 100, sha256: 'x' },
  ...partial,
});

const COVERAGE = [
  row('d1', 'SW1'),
  row('d2', 'SW2'),
  row('d3', 'SW3', { running: undefined, versions: 0, last_error: 'authentication failed' }),
  row('d4', 'SW4'),
  row('d5', 'SW5', {
    running: undefined,
    versions: 0,
    saves_itself: false,
    last_attempt_at: AT,
    absent: { running: { deleted: true, last_number: 2 } },
  }),
];

const DIFF: DiffResult = {
  a: version('d1', 4),
  b: version('d2', 9),
  redacted: true,
  sections: [{ path: ['interface Gi0/1'], added: 1, removed: 1 }],
  diff: {
    added: 1,
    removed: 1,
    lines: [
      { tag: '-', text: ' switchport access vlan 10', old_line: 7 },
      { tag: '+', text: ' switchport access vlan 20', new_line: 7 },
    ],
  },
};

let root: Root;
let host: HTMLElement;
const go = vi.fn();
const onBackUp = vi.fn();

beforeEach(() => {
  answers.compare = {};
  answers.unsaved = {};
  answers.asked = [];
  go.mockReset();
  onBackUp.mockReset();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function compare(place: Partial<HistoryPlace>, chosen?: ConfigVersion): void {
  act(() =>
    root.render(
      <DevicePane
        coverage={COVERAGE}
        deviceId="d1"
        deviceName="SW1"
        kind="running"
        version={chosen}
        place={{ ...NOWHERE, device: 'd1', view: 'device', ...place }}
        go={go}
        onBackUp={onBackUp}
        backingUp={false}
      />,
    ),
  );
}

const words = () => host.textContent ?? '';
const press = (name: RegExp) => {
  const button = [...host.querySelectorAll('button')].find((entry) => name.test(entry.textContent ?? ''));
  if (!button) throw new Error(`no button ${name}`);
  act(() => button.click());
};

describe('two devices side by side', () => {
  it('asks for the other device first, and compares nothing until there is one', () => {
    compare({});
    expect(words()).toContain('Choose the device to compare SW1 with');
    expect(answers.asked.at(-1)).toBeNull();
  });

  it('does not compare a device with itself, whatever the address says', () => {
    answers.compare = { data: DIFF };
    compare({ other: 'd1' });
    expect(answers.asked.at(-1)).toBeNull();
    expect(words()).toContain('Choose the device to compare SW1 with');
  });

  it('says which side is which, and how old each is', () => {
    // The other one was last read a day and an hour before.
    answers.compare = { data: { ...DIFF, b: version('d2', 9, { last_seen: AT - 25 * 3_600_000 }) } };
    compare({ other: 'd2' });
    expect(answers.asked.at(-1)).toMatchObject({
      a: { device_id: 'd1' },
      b: { device_id: 'd2' },
      kind: 'running',
      hide_own: false,
      redact: true,
    });
    expect(host.querySelector('[data-testid="compared-as-of"]')?.textContent).toBe(
      'Running configuration of SW1 from 2026-12-22 09:14 (version 4) and of SW2 from 2026-12-21 08:14 (version 9).',
    );
    expect(host.querySelector('[data-testid="diff-counts"]')?.textContent).toContain('+ only on SW2');
    expect(words()).not.toContain('added');
  });

  it('counts what it left out, and shows it with what it was taken for', () => {
    answers.compare = {
      data: {
        ...DIFF,
        own: {
          lines: [{ old_line: 1, new_line: 1, old: 'hostname SW1', new: 'hostname SW2' }],
          a: { names: ['SW1'], addresses: ['10.0.99.11/24'] },
          b: { names: ['SW2'], addresses: [] },
        },
      },
    };
    compare({ other: 'd2', hideOwn: true });
    expect(answers.asked.at(-1)).toMatchObject({ hide_own: true });
    expect(words()).toContain('1 line differs only in their own names and addresses, and is not counted below.');
    expect(words()).not.toContain('hostname SW2');
    press(/^Show them$/);
    expect(words()).toContain('hostname SW2');
    expect(words()).toContain('Taken for SW1’s own: SW1, 10.0.99.11/24. For SW2’s own: SW2.');
  });

  it('moves the box that hides names at once, and follows the address when that changes', () => {
    answers.compare = { data: DIFF };
    compare({ other: 'd2' });
    const box = () => host.querySelector('input[type="checkbox"]') as HTMLInputElement;
    act(() => box().click());
    // The address has not changed yet: nobody has rendered another place.
    expect(box().checked).toBe(true);
    expect(go).toHaveBeenLastCalledWith({ hideOwn: true }, 'refine');
    expect(answers.asked.at(-1)).toMatchObject({ hide_own: true });
    compare({ other: 'd2', hideOwn: true });
    expect(box().checked).toBe(true);
    compare({ other: 'd2', hideOwn: false });
    expect(box().checked).toBe(false);
  });

  it('compares an old version of the device when that is the one on screen', () => {
    answers.compare = { data: DIFF };
    compare({ other: 'd2', version: 200 }, version('d1', 2));
    expect(answers.asked.at(-1)).toMatchObject({ a: { version_id: 200 }, b: { device_id: 'd2' } });
  });

  it('hides secrets again when another device is chosen: nobody has asked for those', async () => {
    answers.compare = {
      data: {
        ...DIFF,
        diff: {
          added: 1,
          removed: 0,
          lines: [{ tag: '+', text: 'snmp-server community <secret:1> ro', new_line: 7 }],
        },
      },
    };
    compare({ other: 'd2' });
    await act(async () => {
      [...host.querySelectorAll('button')].find((entry) => /Show/.test(entry.textContent ?? ''))!.click();
      await Promise.resolve();
    });
    expect(answers.asked.at(-1)).toMatchObject({ b: { device_id: 'd2' }, redact: false });
    compare({ other: 'd4' });
    expect(answers.asked.at(-1)).toMatchObject({ b: { device_id: 'd4' }, redact: true });
  });

  it('has a way out when the other one was never captured', () => {
    compare({ other: 'd3' });
    expect(answers.asked.at(-1)).toBeNull();
    expect(words()).toContain('No running configuration of SW3 is stored');
    expect(words()).toContain('authentication failed');
    press(/^Back up SW3 now$/);
    expect(onBackUp).toHaveBeenCalledWith('d3');
  });

  it('says so when what was stored of the other one has been deleted', () => {
    compare({ other: 'd5' });
    expect(words()).toContain('No running configuration of SW5 is stored');
    expect(words()).toContain('All its versions have been deleted; the last one was version 2.');
    expect(words()).not.toContain('Nobody has looked');
  });

  it('keeps the last answer in sight, dimmed, while the next one is on its way', () => {
    answers.compare = { data: DIFF, isPlaceholderData: true };
    compare({ other: 'd2' });
    expect(host.querySelector('[data-stale]')?.textContent).toContain('switchport access vlan 20');
  });
});

describe('what a device has not saved', () => {
  const show = () =>
    act(() =>
      root.render(
        <UnsavedPane deviceId="d1" deviceName="SW1" go={go} onBackUp={onBackUp} backingUp={false} />,
      ),
    );

  it('is said as what a restart would do', () => {
    answers.unsaved = { data: DIFF };
    show();
    expect(host.querySelector('[data-testid="unsaved-sentence"]')?.textContent).toContain(
      'If it restarted now, SW1 would lose 1 line and have 1 line back that no longer runs.',
    );
    expect(words()).toContain('running, not saved');
    expect(restartSentence('SW1', 3, 0)).toBe('If it restarted now, SW1 would lose 3 lines.');
    expect(restartSentence('SW1', 0, 2)).toBe(
      'If it restarted now, SW1 would have 2 lines back that no longer run.',
    );
  });

  it('is unknown, with the reason, when the engine cannot tell', () => {
    answers.unsaved = {
      isError: true,
      error: new RpcError('invalid', 'whether `SW1` has unsaved lines is not known: no backup yet'),
    };
    show();
    expect(words()).toContain('It is not known what SW1 has not saved');
    expect(words()).toContain('no backup yet');
    expect(words()).not.toContain('Everything');
    press(/^Back up SW1 now$/);
    expect(onBackUp).toHaveBeenCalledWith('d1');
  });

  it('is nothing once it has been saved', () => {
    answers.unsaved = { data: { ...DIFF, sections: [], diff: { lines: [], added: 0, removed: 0 } } };
    show();
    expect(words()).toContain('Everything SW1 runs is saved');
  });
});
