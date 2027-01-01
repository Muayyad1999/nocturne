// @vitest-environment happy-dom
/**
 * The name under what somebody writes. The shift log and the notes of a
 * handover stand on one page and both ask for it: one of them going out under
 * a name the other does not show would be a line nobody meant to sign so.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { storageKey } from '@/lib/storage';
import { rememberAuthor, useAuthor } from './author';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;

function Name() {
  const [author] = useAuthor();
  return <b>{author || 'nobody'}</b>;
}

const shown = () => [...host.querySelectorAll('b')].map((name) => name.textContent);

beforeEach(() => {
  localStorage.clear();
  rememberAuthor('');
  host = document.createElement('div');
  root = createRoot(host);
  act(() =>
    root.render(
      <>
        <Name />
        <Name />
      </>,
    ),
  );
});
afterEach(() => act(() => root.unmount()));

it('is the same in both places that ask for it, whichever it was typed in', () => {
  expect(shown()).toEqual(['nobody', 'nobody']);
  act(() => rememberAuthor('Sara'));
  expect(shown()).toEqual(['Sara', 'Sara']);
});

it('follows the other window of this browser', () => {
  act(() => rememberAuthor('Sara'));
  localStorage.setItem(storageKey('ops.author'), JSON.stringify('Hasan'));
  act(() => {
    window.dispatchEvent(new Event('storage'));
  });
  expect(shown()).toEqual(['Hasan', 'Hasan']);
});
