// @vitest-environment happy-dom

import { useRef } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mount, press, unmount } from '../shared/testingDom';
import { letters, useLetterKeys, useLetters, useVerbs, type Verb } from './verbs';

const did: string[] = [];
const verb = (key: string, what: string): Verb => ({ key, label: what, run: () => did.push(what) });

function Part({ name, verbs, rank }: { name: string; verbs: Verb[]; rank?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useVerbs(verbs, { part: ref, ...(rank === undefined ? {} : { rank }) });
  return (
    <div ref={ref} id={name} tabIndex={0}>
      <input id={`${name}-field`} />
      <div role="dialog" id={`${name}-dialog`} />
    </div>
  );
}

function Page({ parts }: { parts: { name: string; verbs: Verb[]; rank?: number }[] }) {
  useLetterKeys({ undo: () => did.push('undo'), redo: () => did.push('redo') });
  return parts.map((part) => <Part key={part.name} {...part} />);
}

const at = (id: string) => document.getElementById(id);

beforeEach(() => {
  did.length = 0;
  letters.switch(true);
});
afterEach(() => {
  unmount();
  useLetters.setState({ sets: [], on: true, help: false, askedFrom: null });
});

describe('one letter, one verb', () => {
  it('means the part the focus is in, and the list before the tree with the focus in neither', () => {
    mount(
      <Page
        parts={[
          { name: 'list', verbs: [verb('e', 'edit the device')], rank: 1 },
          { name: 'tree', verbs: [verb('e', 'edit the place'), verb('m', 'move the place')] },
        ]}
      />,
    );
    press(at('tree'), 'e');
    press(at('list'), 'e');
    press(document.body, 'e');
    // A letter only the other part has still does what it does there.
    press(at('list'), 'm');
    expect(did).toEqual(['edit the place', 'edit the device', 'edit the device', 'move the place']);
  });

  it('is silent while somebody types, and in a dialog', () => {
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    expect(press(at('list-field'), 'p')).toBe(false);
    expect(press(at('list-dialog'), 'p')).toBe(false);
    expect(did).toEqual([]);
  });

  it('does it once however long the letter is held down', () => {
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    press(at('list'), 'p');
    press(at('list'), 'p', { repeat: true });
    press(at('list'), 'p', { repeat: true });
    expect(did).toEqual(['place']);
  });

  it('can be switched off as a whole, but taking back stays', () => {
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    letters.switch(false);
    press(at('list'), 'p');
    press(at('list'), '?');
    press(at('list'), 'z', { ctrlKey: true });
    press(at('list'), 'Z', { ctrlKey: true, shiftKey: true });
    press(at('list'), 'y', { ctrlKey: true });
    expect(did).toEqual(['undo', 'redo', 'redo']);
    expect(useLetters.getState().help).toBe(false);
  });

  it('leaves the text of a field to the field', () => {
    mount(<Page parts={[{ name: 'list', verbs: [] }]} />);
    expect(press(at('list-field'), 'z', { ctrlKey: true })).toBe(false);
    expect(did).toEqual([]);
  });

  it('does what the page says now, not what it said when it opened', () => {
    const later = vi.fn();
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    mount(<Page parts={[{ name: 'list', verbs: [{ key: 'p', label: 'place', run: later }] }]} />);
    press(at('list'), 'p');
    expect(later).toHaveBeenCalledOnce();
    expect(did).toEqual([]);
  });

  it('forgets the verbs of a page that is left', () => {
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    mount(<Page parts={[]} />);
    press(document.body, 'p');
    expect(did).toEqual([]);
  });

  it('shows on ? which letters there are', () => {
    mount(<Page parts={[{ name: 'list', verbs: [verb('p', 'place')] }]} />);
    press(at('list'), '?', { shiftKey: true });
    expect(useLetters.getState().help).toBe(true);
  });
});
