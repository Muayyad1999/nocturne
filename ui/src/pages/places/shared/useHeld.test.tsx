// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { click, mount, unmount } from './testingDom';
import { hold, useHeld, wroteMyself } from './useHeld';

const same = (key: string) => key;

describe('what is shown while somebody is in a list', () => {
  it('keeps its order, loses what is gone, and counts what is new', () => {
    expect(hold(['b', 'a', 'x'], ['a', 'b', 'c', 'd'], same)).toEqual({ rows: ['b', 'a'], waiting: 2 });
    expect(hold(null, ['a', 'b'], same)).toEqual({ rows: ['a', 'b'], waiting: 0 });
  });
});

function List({ rows, why = '' }: { rows: string[]; why?: string }) {
  const held = useHeld(rows, same, why);
  return (
    <div data-list {...held.busy}>
      <input />
      <output>{held.rows.join(' ')}</output>
      {held.waiting > 0 && <button onClick={held.show}>{held.waiting} new</button>}
    </div>
  );
}
const shown = () => document.querySelector('output')?.textContent;
const waiting = () => document.querySelector('button')?.textContent ?? null;
const focus = () => act(() => document.querySelector('input')?.focus());
const blur = () => act(() => document.querySelector('input')?.blur());

afterEach(unmount);

describe('a list somebody moves in', () => {
  it('lets new rows wait until they are asked for', () => {
    mount(<List rows={['a', 'c']} />);
    focus();
    mount(<List rows={['a', 'b', 'c']} />);
    expect([shown(), waiting()]).toEqual(['a c', '1 new']);
    click(document.querySelector('button'));
    expect([shown(), waiting()]).toEqual(['a b c', null]);
    // From here on it is held again.
    mount(<List rows={['a', 'b', 'bb', 'c']} />);
    expect([shown(), waiting()]).toEqual(['a b c', '1 new']);
  });

  it('shows them as soon as nobody is there', () => {
    mount(<List rows={['a', 'c']} />);
    focus();
    mount(<List rows={['a', 'b', 'c']} />);
    blur();
    expect([shown(), waiting()]).toEqual(['a b c', null]);
  });

  it('shows everything when the person asks for something else', () => {
    mount(<List rows={['a', 'c']} />);
    focus();
    mount(<List rows={['a', 'b']} why="search" />);
    expect([shown(), waiting()]).toEqual(['a b', null]);
  });

  it('shows at once what the person wrote or took back, wherever the pointer is', () => {
    mount(<List rows={['a', 'c']} />);
    focus();
    mount(<List rows={['a', 'b', 'c']} />);
    act(wroteMyself);
    expect([shown(), waiting()]).toEqual(['a b c', null]);
  });
});
