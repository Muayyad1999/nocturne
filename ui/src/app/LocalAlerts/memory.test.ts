/**
 * What this screen remembers: shared by the tabs while the browser keeps it,
 * and remembered by the page when the browser does not.
 */

import { describe, expect, it, vi } from 'vitest';
import { fakeStorage, fullStorage } from './fakes.fixture';
import { HEARD_KEY, lastingMemory, markSilenced, pruneHeard, pruneSilenced, readHeard, readSilenced, recordHeard, SILENCED_KEY } from './memory';

describe('what a screen remembers', () => {
  it('is what the browser keeps, and what the page keeps where the browser will not', () => {
    const shared = fakeStorage();
    recordHeard(lastingMemory(shared), [{ id: 'a', slot: 0 }], true, 1_000);
    // Another tab of the same browser.
    expect(readHeard(lastingMemory(shared))).toEqual({ a: { slot: 0, rang: 1, at: 1_000 } });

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
      recordHeard(memory, [{ id: 'a', slot: 0 }], true, 1_000);
      recordHeard(memory, [{ id: 'a', slot: 1 }], true, 61_000);
      markSilenced(memory, 'b', 'silenced');
      expect(readHeard(memory)).toEqual({ a: { slot: 1, rang: 2, at: 61_000 } });
      expect(readSilenced(memory)).toEqual({ b: 'silenced' });
    }
  });

  it('goes back to the browser once there is room again', () => {
    const storage = fakeStorage();
    const memory = lastingMemory(storage);
    const room = vi.spyOn(storage, 'setItem').mockImplementationOnce(() => {
      throw new DOMException('full', 'QuotaExceededError');
    });
    recordHeard(memory, [{ id: 'a', slot: 0 }], true, 1_000);
    expect(storage.getItem(HEARD_KEY)).toBeNull();
    recordHeard(memory, [{ id: 'a', slot: 1 }], true, 61_000);
    expect(room).toHaveBeenCalledTimes(2);
    expect(JSON.parse(storage.getItem(HEARD_KEY) ?? '{}')).toEqual({ a: { slot: 1, rang: 2, at: 61_000 } });
  });

  it('keeps what another tab recorded, counts only what sounded, and drops what is over', () => {
    const memory = lastingMemory(fakeStorage());
    recordHeard(memory, [{ id: 'a', slot: 3 }], true, 1_000);
    recordHeard(memory, [{ id: 'a', slot: 2 }, { id: 'b', slot: 0 }], false, 2_000);
    expect(readHeard(memory)).toEqual({ a: { slot: 3, rang: 1, at: 1_000 }, b: { slot: 0, rang: 0, at: null } });
    recordHeard(memory, [{ id: 'c', slot: 0 }], true, 3_000, (id) => id === 'a');
    expect(Object.keys(readHeard(memory))).toEqual(['b', 'c']);
    pruneHeard(memory, new Set(['c']));
    expect(Object.keys(readHeard(memory))).toEqual(['c']);

    markSilenced(memory, 'a', 'silenced');
    markSilenced(memory, 'a', 'dismissed');
    markSilenced(memory, 'b', 'silenced', (id) => id === 'a');
    expect(readSilenced(memory)).toEqual({ b: 'silenced' });
    pruneSilenced(memory, new Set());
    expect(readSilenced(memory)).toEqual({});
  });

  it('takes a value of another shape for nothing', () => {
    const storage = fakeStorage();
    storage.setItem(HEARD_KEY, '{"a":{"slot":"two"},"b":7,"c":{"slot":1,"rang":1,"at":null}}');
    storage.setItem(SILENCED_KEY, '["a"]');
    const memory = lastingMemory(storage);
    expect(readHeard(memory)).toEqual({ c: { slot: 1, rang: 1, at: null } });
    expect(readSilenced(memory)).toEqual({});
    storage.setItem(HEARD_KEY, 'not json');
    expect(readHeard(memory)).toEqual({});
  });
});
