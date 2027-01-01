// @vitest-environment happy-dom
import { act, useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useToasts } from '@/design/Toast';
import { placesOf } from '../shared/places';
import { campus, row } from '../shared/testing';
import { click, mount, press, type, unmount } from '../shared/testingDom';
import type { Choice } from './choice';
import { PlacePicker, type PlacePickerProps } from './PlacePicker';

const places = placesOf({ places: campus() });
const said = vi.fn<(choice: Choice | null) => void>();

function Field({ value: first = null, ...props }: Partial<PlacePickerProps>) {
  const [value, setValue] = useState<Choice | null>(first);
  return (
    <PlacePicker
      places={places}
      aria-label="Place"
      {...props}
      value={value}
      onChange={(choice) => {
        said(choice);
        setValue(choice);
      }}
    />
  );
}

const field = () => {
  const input = document.querySelector<HTMLInputElement>('input[role="combobox"]');
  if (!input) throw new Error('no field');
  return input;
};
const options = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')];
const current = () => document.querySelector('[role="option"][data-active]')?.textContent ?? null;

afterEach(() => {
  unmount();
  said.mockReset();
});

describe('the field a place is chosen in', () => {
  it('takes the first line on Enter, and shows the whole way', () => {
    mount(<Field />);
    type(field(), '2a');
    expect(press(field(), 'Enter')).toBe(true);
    expect(said.mock.calls).toEqual([[{ is: 'place', ref: 'place:b2a' }]]);
    expect(field().value).toBe('HQ / Building B / Floor 2 / Closet 2A');
    expect(options()).toHaveLength(0);
  });

  it('takes the offered place on Enter with nothing typed, and goes on', () => {
    const next = vi.fn();
    mount(<Field offer={{ is: 'place', ref: 'place:c' }} onEnter={next} />);
    expect(field().placeholder).toBe('HQ / Building C');
    act(() => field().focus());
    press(field(), 'Enter');
    expect(said.mock.calls).toEqual([[{ is: 'place', ref: 'place:c' }]]);
    expect(next).toHaveBeenCalledTimes(1);
    // Something is chosen: another Enter goes on and changes nothing.
    press(field(), 'Enter');
    expect(said).toHaveBeenCalledTimes(1);
    expect(next).toHaveBeenCalledTimes(2);
  });

  it('leaves Enter to the form it stands in when there is nothing to take', () => {
    mount(<Field />);
    expect(press(field(), 'Enter')).toBe(false);
  });

  it('goes to other rows with the arrows while its list is closed, and through the list while it is open', () => {
    const move = vi.fn();
    mount(<Field onMove={move} />);
    press(field(), 'ArrowDown');
    press(field(), 'ArrowUp', { shiftKey: true });
    expect(move.mock.calls).toEqual([
      [1, false],
      [-1, true],
    ]);
    type(field(), 'closet');
    const first = current();
    press(field(), 'ArrowDown');
    expect(current()).not.toBe(first);
    press(field(), 'ArrowUp');
    expect(current()).toBe(first);
    expect(move).toHaveBeenCalledTimes(2);
  });

  it('makes a place that is not there, with the kind Alt and an arrow chose for the level the cursor is in', () => {
    mount(<Field />);
    type(field(), 'Building D / Floor 1');
    press(field(), 'ArrowDown', { altKey: true });
    expect(current()).toMatch(/in HQ/);
    press(field(), 'Enter');
    expect(said.mock.calls).toEqual([
      [
        {
          is: 'new',
          under: 'place:hq',
          levels: [
            { name: 'Building D', kind: 'building' },
            { name: 'Floor 1', kind: 'room' },
          ],
        },
      ],
    ]);

    said.mockReset();
    type(field(), 'Building E / Floor 1');
    act(() => field().setSelectionRange(3, 3));
    press(field(), 'ArrowUp', { altKey: true });
    press(field(), 'Enter');
    expect(said.mock.calls[0]?.[0]).toMatchObject({
      levels: [
        { name: 'Building E', kind: 'site' },
        { name: 'Floor 1', kind: 'floor' },
      ],
    });
  });

  it('gives back what was there on Escape', () => {
    mount(<Field value={{ is: 'place', ref: 'place:c' }} />);
    type(field(), 'closet');
    expect(options().length).toBeGreaterThan(0);
    press(field(), 'Escape');
    expect(options()).toHaveLength(0);
    expect(field().value).toBe('HQ / Building C');
    expect(said).not.toHaveBeenCalled();
  });

  it('keeps the choice of a place too far down to be listed when somebody only looks at the list', () => {
    const many = placesOf({
      places: Array.from({ length: 90 }, (_, at) => row(`b${at}`, 'building', `Building ${at + 1}`)),
    });
    mount(<Field places={many} value={{ is: 'place', ref: 'place:b80' }} onEnter={() => undefined} />);
    act(() => field().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
    expect(options().length).toBeGreaterThan(10);
    press(field(), 'Enter');
    expect(said).not.toHaveBeenCalled();
    expect(field().value).toBe('Building 81');
  });

  it('takes a text left in it only where it names one place, and says of any other that it was not taken', () => {
    useToasts.setState({ toasts: [], history: [], unread: 0 });
    mount(<Field />);
    type(field(), 'building c');
    act(() => field().blur());
    expect(said.mock.calls).toEqual([[{ is: 'place', ref: 'place:c' }]]);
    expect(useToasts.getState().toasts).toEqual([]);

    type(field(), 'Buildnig 7');
    act(() => field().blur());
    expect(said).toHaveBeenCalledTimes(1);
    expect(useToasts.getState().toasts.map((one) => one.title)).toEqual(['“Buildnig 7” was not chosen']);
    expect(field().value).toBe('HQ / Building C');
  });

  it('is emptied by deleting the text and Enter, never by opening the list', () => {
    mount(<Field value={{ is: 'place', ref: 'place:c' }} />);
    type(field(), '');
    press(field(), 'Enter');
    expect(said.mock.calls).toEqual([[null]]);
  });

  it('stays where nothing fits, and says why', () => {
    const next = vi.fn();
    mount(<Field onEnter={next} />);
    type(field(), 'Floor [1-3]');
    expect(document.body.textContent).toMatch(/One thing is in one place/);
    expect(press(field(), 'Enter')).toBe(true);
    expect(next).not.toHaveBeenCalled();
    expect(field().value).toBe('Floor [1-3]');
  });

  it('takes one row for one press: a key held down does nothing more', () => {
    const next = vi.fn();
    mount(<Field offer={{ is: 'place', ref: 'place:c' }} onEnter={next} />);
    press(field(), 'Enter', { repeat: true });
    expect(said).not.toHaveBeenCalled();
    expect(next).not.toHaveBeenCalled();
  });

  it('leaves the keys with Ctrl to the page, and what is typed goes along with them', () => {
    const keys = vi.fn();
    mount(
      <div onKeyDown={(event) => keys(event.key, event.ctrlKey)}>
        <Field />
      </div>,
    );
    type(field(), 'building c');
    // Taking back while typing is of the text.
    press(field(), 'z', { ctrlKey: true });
    expect(keys).not.toHaveBeenCalled();
    press(field(), 'Enter', { ctrlKey: true });
    expect(said.mock.calls).toEqual([[{ is: 'place', ref: 'place:c' }]]);
    press(field(), 'z', { ctrlKey: true });
    expect(keys.mock.calls).toEqual([
      ['Enter', true],
      ['z', true],
    ]);
  });

  it('is used with the mouse alone', () => {
    const next = vi.fn();
    mount(<Field onEnter={next} />);
    act(() => field().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
    const building = options().find((option) => option.textContent?.startsWith('Building C'));
    click(building);
    expect(said.mock.calls).toEqual([[{ is: 'place', ref: 'place:c' }]]);
    expect(next).toHaveBeenCalledTimes(1);
  });
});
