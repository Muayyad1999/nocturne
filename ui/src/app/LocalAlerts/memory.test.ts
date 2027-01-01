/**
 * What this screen remembers: shared by the tabs while the browser keeps it,
 * and remembered by the page when the browser does not.
 */

import { describe, expect, it, vi } from 'vitest';
import { fakeStorage, fullStorage } from './fakes.fixture';
import {
  HEARD_KEY,
  lastingMemory,
  markSilenced,
  pruneHeard,
  pruneSilenced,
  readHeard,
  readSilenced,
  recordHeard,
  rewriteHeard,
  SILENCED_KEY,
} from './memory';

describe('what a screen remembers', () => {
  it('is what the browser keeps, and what the page keeps where the browser will not', () => {
    const shared = fakeStorage();
    recordHeard(lastingMemory(shared), [{ id: 'a', slot: 0, of: 500 }], true, 1_000);
    // Another tab of the same browser.
    expect(readHeard(lastingMemory(shared))).toEqual({ a: { of: 500, slot: 0, rang: 1, at: 1_000 } });

    for (const refusing of [
      undefined,
      fullStorage(),
      {
        ...fullStorage(),
        getItem() {
          throw new DOMException('The operation is insecure.', 'SecurityError');
        },
      },
    ]) {
      const memory = lastingMemory(refusing);
      recordHeard(memory, [{ id: 'a', slot: 0, of: 500 }], true, 1_000);
      recordHeard(memory, [{ id: 'a', slot: 1, of: 500 }], true, 61_000);
      markSilenced(memory, 'b', 'silenced');
      expect(readHeard(memory)).toEqual({ a: { of: 500, slot: 1, rang: 2, at: 61_000 } });
      expect(readSilenced(memory)).toEqual({ b: 'silenced' });
    }
  });

  it('goes back to the browser once there is room again', () => {
    const storage = fakeStorage();
    const memory = lastingMemory(storage);
    const room = vi.spyOn(storage, 'setItem').mockImplementationOnce(() => {
      throw new DOMException('full', 'QuotaExceededError');
    });
    recordHeard(memory, [{ id: 'a', slot: 0, of: 500 }], true, 1_000);
    expect(storage.getItem(HEARD_KEY)).toBeNull();
    recordHeard(memory, [{ id: 'a', slot: 1, of: 500 }], true, 61_000);
    expect(room).toHaveBeenCalledTimes(2);
    expect(JSON.parse(storage.getItem(HEARD_KEY) ?? '{}')).toEqual({ a: { of: 500, slot: 1, rang: 2, at: 61_000 } });
    // From then on it is shared again: what another tab writes is what this one reads.
    recordHeard(lastingMemory(storage), [{ id: 'b', slot: 4, of: 500 }], true, 90_000);
    expect(readHeard(memory)).toMatchObject({ b: { of: 500, slot: 4, rang: 1, at: 90_000 } });
  });

  it('keeps what another tab recorded, counts only what sounded, and drops what is over', () => {
    const memory = lastingMemory(fakeStorage());
    recordHeard(memory, [{ id: 'a', slot: 3, of: 500 }], true, 1_000);
    recordHeard(memory, [{ id: 'a', slot: 2, of: 500 }, { id: 'b', slot: 0, of: 500 }], false, 2_000);
    expect(readHeard(memory)).toEqual({ a: { of: 500, slot: 3, rang: 1, at: 1_000 }, b: { of: 500, slot: 0, rang: 0, at: null } });
    recordHeard(memory, [{ id: 'c', slot: 0, of: 500 }], true, 3_000, (id) => id === 'a');
    expect(Object.keys(readHeard(memory))).toEqual(['b', 'c']);
    // Put right for one alert, which leaves the others as they were.
    rewriteHeard(memory, { b: { of: 500, slot: 1, rang: 0, at: null } });
    expect(readHeard(memory)).toEqual({ b: { of: 500, slot: 1, rang: 0, at: null }, c: { of: 500, slot: 0, rang: 1, at: 3_000 } });
    pruneHeard(memory, new Set(['c']));
    expect(Object.keys(readHeard(memory))).toEqual(['c']);

    markSilenced(memory, 'a', 'silenced');
    markSilenced(memory, 'a', 'dismissed');
    markSilenced(memory, 'b', 'silenced');
    expect(readSilenced(memory)).toEqual({ a: 'dismissed', b: 'silenced' });
    markSilenced(memory, 'c', 'silenced', (id) => id === 'a');
    expect(readSilenced(memory)).toEqual({ b: 'silenced', c: 'silenced' });
    pruneSilenced(memory, new Set());
    expect(readSilenced(memory)).toEqual({});
  });

  it('starts from nothing when an alert is announced once more', () => {
    const memory = lastingMemory(fakeStorage());
    recordHeard(memory, [{ id: 'a', slot: 9, of: 500 }, { id: 'b', slot: 9, of: 500 }], true, 1_000);
    recordHeard(memory, [{ id: 'a', slot: 0, of: 70_000 }], false, 71_000);
    expect(readHeard(memory)).toEqual({ a: { of: 70_000, slot: 0, rang: 0, at: null }, b: { of: 500, slot: 9, rang: 1, at: 1_000 } });
  });

  it('writes nothing when nothing happened, for every write wakes every other tab', () => {
    const storage = fakeStorage();
    const memory = lastingMemory(storage);
    recordHeard(memory, [{ id: 'a', slot: 0, of: 500 }], true, 1_000);
    markSilenced(memory, 'a', 'silenced');
    const written = vi.spyOn(storage, 'setItem');
    recordHeard(memory, [], true, 2_000);
    rewriteHeard(memory, {});
    pruneHeard(memory, new Set(['a']));
    pruneSilenced(memory, new Set(['a']));
    expect(written).not.toHaveBeenCalled();
  });

  it('takes a value of another shape for nothing', () => {
    const storage = fakeStorage();
    const memory = lastingMemory(storage);
    const heard = { of: 500, slot: 1, rang: 1, at: 5 };
    storage.setItem(
      HEARD_KEY,
      JSON.stringify({ whole: heard, never: { ...heard, at: null }, a: null, b: 7, c: [1], d: { ...heard, slot: '1' }, e: { ...heard, rang: null }, f: { ...heard, at: '5' }, g: { slot: 1, rang: 1, at: 5 } }),
    );
    expect(readHeard(memory)).toEqual({ whole: heard, never: { ...heard, at: null } });
    storage.setItem(SILENCED_KEY, '{"a":"silenced","b":"dismissed","c":"loud","d":null}');
    expect(readSilenced(memory)).toEqual({ a: 'silenced', b: 'dismissed' });
    for (const odd of ['["silenced"]', '"silenced"', 'null', '7', 'not json', '']) {
      storage.setItem(HEARD_KEY, odd);
      storage.setItem(SILENCED_KEY, odd);
      expect([readHeard(memory), readSilenced(memory)], odd).toEqual([{}, {}]);
    }
  });
});
