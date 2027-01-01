// @vitest-environment happy-dom
/**
 * What the radio screens ask of the backend, and when.
 *
 * At noon every link is evaluated in turn and each says so. A list that
 * started over at every one of those events would never finish being read,
 * and one that ignored them would show the evening before.
 */

import { act, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LinkSummary } from '@/api/types/radio';
import { link, manyLinks, NOW, Refusal, type RadioWorld } from '../../../../tests/support/radio';
import { emit, newWorld } from '../../../../tests/support/radioClient';
import { later, mount, unmount, where } from '../../../../tests/support/radioScreen';
import {
  MOST_LINKS,
  useAsk,
  useLastMove,
  useLedger,
  useLinkName,
  useMoves,
  useRadioLink,
  useRadioLinks,
  useRadioStatus,
  type AllLinks,
  type Moves,
} from './data';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);

let world: RadioWorld;

beforeEach(() => {
  world = newWorld();
});
afterEach(unmount);

/** Holds the answers of one method back until the test lets them go. */
function holdBack(method: string): { waiting: () => number; answer: () => void } {
  const kept = world.overrides[method];
  const waiting: (() => void)[] = [];
  world.overrides[method] = (params) =>
    new Promise((resolve, reject) => {
      waiting.push(() => {
        world.overrides[method] = kept as never;
        if (!kept) delete world.overrides[method];
        world.reply(method, params).then(resolve, reject);
        // The answer above is the test's own call, and not one of the screen's.
        world.calls.pop();
      });
    });
  return {
    waiting: () => waiting.length,
    answer: () => {
      for (const go of waiting.splice(0)) go();
    },
  };
}

describe('a list of links that follows the backend', () => {
  let links: AllLinks;
  function Links() {
    links = useRadioLinks({});
    return null;
  }

  it('is read once after a burst of events, however long the burst', async () => {
    await mount(<Links />);
    expect(world.asked('radio.links')).toHaveLength(1);
    for (let index = 0; index < 40; index += 1) emit('radio.evaluated', { link_id: `rl-${index}` });
    await later(1_000);
    expect(world.asked('radio.links')).toHaveLength(2);
  });

  it('is not started over while it is being read, and is read once more after the last event', async () => {
    await mount(<Links />);
    const held = holdBack('radio.links');
    emit('radio.evaluated', { link_id: 'rl-tower' });
    await later(100);
    expect(held.waiting()).toBe(1);

    // Ten seconds of events, while the backend is still answering the first.
    for (let index = 0; index < 100; index += 1) {
      emit('radio.evaluated', { link_id: `rl-${index}` });
      await later(100);
    }
    expect(world.asked('radio.links')).toHaveLength(2);

    held.answer();
    await later(5_000);
    // What came in the meantime is in no answer yet, so it is asked for once.
    expect(world.asked('radio.links')).toHaveLength(3);
  });

  it('is read no more than once in two seconds', async () => {
    await mount(<Links />);
    for (let index = 0; index < 60; index += 1) {
      emit('radio.state', { link_id: 'rl-tower', state: 'observing', held_by: [] });
      await later(100);
    }
    // Six seconds of events: at once, after two, after four, and after six.
    expect(world.asked('radio.links').length).toBeGreaterThanOrEqual(3);
    expect(world.asked('radio.links').length).toBeLessThanOrEqual(5);
  });

  it('asks nothing more once the screen has gone', async () => {
    await mount(<Links />);
    emit('radio.evaluated', { link_id: 'rl-tower' });
    unmount();
    vi.useFakeTimers({ now: NOW });
    await vi.advanceTimersByTimeAsync(5_000);
    expect(world.asked('radio.links')).toHaveLength(1);
  });

  it('is every page of it, as one list', async () => {
    world.links = manyLinks(1_200);
    await mount(<Links />);
    expect(world.asked('radio.links').map(({ cursor }) => cursor ?? null)).toEqual([null, '500', '1000']);
    expect(links.rows).toHaveLength(1_200);
    expect(links.missing).toBeNull();
  });

  /** The backend's first page, and what it answers when it is asked for the next. */
  const inPages = (first: LinkSummary[], next: () => unknown) => {
    world.overrides['radio.links'] = ({ cursor }) =>
      cursor ? next() : { rows: first, next_cursor: 'more', not_point_to_point: [], coverage: { devices: [] } };
  };

  it('says that the rest is still being read, and then that it could not be', async () => {
    let refuse = () => {};
    inPages(
      manyLinks(1).map((entry) => entry.summary),
      () =>
        new Promise((_, reject) => {
          refuse = () => reject(new Refusal('internal', 'the store is busy'));
        }),
    );
    await mount(<Links />);
    expect([links.rows.length, links.missing]).toEqual([1, 'being_read']);
    refuse();
    await later();
    expect([links.rows.length, links.missing]).toEqual([1, 'not_read']);
  });

  it('stops at more than a table can say anything with, and says that it stopped', async () => {
    world.links = manyLinks(MOST_LINKS + 600);
    await mount(<Links />);
    expect(links.rows).toHaveLength(MOST_LINKS);
    expect(links.missing).toBe('too_many');
  });

  it('does not show the rest of one filter under another while that one is being read', async () => {
    const all = manyLinks(4).map((entry) => entry.summary);
    let answer = () => {};
    world.overrides['radio.links'] = ({ cursor, site }) => {
      const of = site ? all.slice(2) : all.slice(0, 2);
      const page = { not_point_to_point: [], coverage: { devices: [] } };
      if (!cursor) return { ...page, rows: of.slice(0, 1), next_cursor: 'more' };
      const rest = { ...page, rows: of.slice(1), next_cursor: null };
      return site ? new Promise((resolve) => { answer = () => resolve(rest); }) : rest;
    };
    let ask = (_: string) => {};
    function Filtered() {
      const [site, setSite] = useState('');
      ask = setSite;
      links = useRadioLinks(site ? { site } : {});
      return null;
    }
    await mount(<Filtered />);
    expect(links.rows.map((row) => row.id)).toEqual(['rl-0', 'rl-1']);
    act(() => ask('hill'));
    await later();
    expect(links.rows.map((row) => row.id)).toEqual(['rl-2']);
    expect(links.missing).toBe('being_read');
    answer();
    await later();
    expect(links.rows.map((row) => row.id)).toEqual(['rl-2', 'rl-3']);
    expect(links.missing).toBeNull();
  });

  it('shows a link once that moved from one page to the next between two reads', async () => {
    const all = manyLinks(3).map((entry) => entry.summary);
    inPages(all.slice(0, 2), () => ({ rows: all.slice(1), next_cursor: null, not_point_to_point: [], coverage: { devices: [] } }));
    await mount(<Links />);
    expect(links.rows.map((row) => row.id)).toEqual(['rl-0', 'rl-1', 'rl-2']);
  });
});

describe('the page of one link', () => {
  function One() {
    useRadioLink('rl-tower');
    return null;
  }
  const reads = () => world.asked('radio.link.get').length;

  it('is read again when something is said of this link, by either of the names it goes by', async () => {
    await mount(<One />);
    emit('radio.link.changed', { id: 'rl-tower' });
    await later(3_000);
    expect(reads()).toBe(2);
    emit('radio.moved', { link_id: 'rl-tower' });
    await later(3_000);
    expect(reads()).toBe(3);
  });

  it('is left alone by what is said of another', async () => {
    await mount(<One />);
    emit('radio.link.changed', { id: 'rl-barn' });
    emit('radio.evaluated', { link_id: 'rl-barn' });
    emit('monitor.radio.updated', { device_id: 'd-gate' });
    await later(3_000);
    expect(reads()).toBe(1);
  });

  it('is read again when the radio of one of its ends was, by the monitor or because somebody asked', async () => {
    await mount(<One />);
    emit('monitor.radio.updated', { device_id: 'd-tower-b' });
    await later(3_000);
    expect(reads()).toBe(2);
    emit('collect.updated', { device_id: 'd-tower-a', kinds: ['interfaces', 'radio_peers'], at: NOW, source: 'cli' });
    await later(3_000);
    expect(reads()).toBe(3);
  });

  it('is left alone by reads of anything else, and by the radios of other devices', async () => {
    await mount(<One />);
    emit('collect.updated', { device_id: 'd-tower-a', kinds: ['interfaces', 'arp'], at: NOW, source: 'cli' });
    emit('collect.updated', { device_id: 'd-gate', kinds: ['radio'], at: NOW, source: 'cli' });
    await later(3_000);
    expect(reads()).toBe(1);
  });
});

describe('the name of a link in the header of the page', () => {
  let name: string | undefined;
  function Header({ id }: { id: string | null }) {
    name = useLinkName(id);
    return null;
  }

  it('cannot turn the header around: a link is called by its ends, and one of them named itself', async () => {
    world.find('rl-barn').detail.link.name = 'GATE-N \u2013 cpe\u202etxt.exe';
    await mount(<Header id="rl-barn" />);
    expect(name).toBe('GATE-N \u2013 cpe\ufffdtxt.exe');
  });

  it('is asked for only while a link is open', async () => {
    await mount(<Header id={null} />);
    expect(name).toBeUndefined();
    expect(world.asked('radio.link.get')).toEqual([]);
  });
});

describe('a build that lacks a part', () => {
  function Parts() {
    useRadioStatus();
    useLedger();
    useLastMove('rl-tower', { enabled: false });
    return null;
  }

  it('is never asked for what it does not have, not even when an event says that something changed', async () => {
    world.methods.delete('radio.status');
    world.methods.delete('changes.guards');
    await mount(<Parts />);
    emit('changes.changed', { id: 'ch-1' });
    emit('radio.moved', { link_id: 'rl-tower' });
    await later(5_000);
    expect([...world.unknown]).toEqual([]);
    expect(world.asked('radio.history')).toEqual([]);
  });

  it('is asked again by the same events where it has them', async () => {
    await mount(<Parts />);
    emit('changes.changed', { id: 'ch-1' });
    await later(5_000);
    expect(world.asked('radio.status')).toHaveLength(2);
    expect(world.asked('changes.guards')).toHaveLength(2);
  });
});

describe('the history of a link', () => {
  let moves: Moves;
  function History() {
    moves = useMoves('rl-long');
    return null;
  }

  it('goes back page by page, as far as it is asked to', async () => {
    const at = (index: number) => ({ at: NOW - index * 1_000, from: null, to: null, by: 'unknown' as const });
    world.links = [
      link({
        id: 'rl-long',
        master: { name: 'A', device_id: 'da', mac: '48:8f:5a:00:00:01' },
        slave: { name: 'B', mac: '48:8f:5a:00:00:02' },
        moves: Array.from({ length: 250 }, (_, index) => at(index)),
      }),
    ];
    await mount(<History />);
    expect(moves.rows).toHaveLength(200);
    expect(moves.older).not.toBeNull();

    moves.older?.();
    await later();
    expect(moves.rows).toHaveLength(250);
    expect(moves.older).toBeNull();
  });
});

describe('asking for a change', () => {
  let ask: ReturnType<typeof useAsk<{ link_id: string }>>;
  function Asking() {
    ask = useAsk('radio.drill.propose');
    return null;
  }

  it('opens the change that was made', async () => {
    await mount(<Asking />);
    ask.run({ link_id: 'rl-tower' });
    await later();
    expect(world.asked('radio.drill.propose')).toEqual([{ link_id: 'rl-tower' }]);
    expect(where()).toBe('/changes/ch-new');
  });

  it('stays, with the reason, when none was', async () => {
    world.overrides['radio.drill.propose'] = () => {
      throw new Refusal('conflict', 'another change holds TOWER-A');
    };
    await mount(<Asking />);
    ask.run({ link_id: 'rl-tower' });
    await later();
    expect(where()).toBe('/monitoring/radio');
    expect(ask.error?.message).toBe('another change holds TOWER-A');
  });
});
