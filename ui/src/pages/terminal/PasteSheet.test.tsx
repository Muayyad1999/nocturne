// @vitest-environment happy-dom
/**
 * What the paste sheet says about each line, as far as a DOM without styles
 * can show. The classes and reasons are a real policy's
 * (`nocturne-drivers`, `policy.rs`); `tests/terminal.spec.ts` asks the real
 * engine for them.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { TerminalLineClass } from '@/api/types/terminal';
import { PasteSheet } from './PasteSheet';
import type { PasteQuestion } from './pasteFunnel';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const READ: TerminalLineClass = { line: 'radio print', class: 'read_only', reason: 'read-only command' };
const CHANGE: TerminalLineClass = {
  line: 'radio set wlan1',
  class: 'change',
  reason: "`radio set wlan1` is not on this platform's read-only list",
};
const SURVEY: TerminalLineClass = {
  line: 'radio scan wlan1',
  class: 'disruptive',
  reason: '`radio scan wlan1` takes the radio off the air while it runs, and everything behind it; Nocturne does not do that in this version',
};
const RELOAD: TerminalLineClass = {
  line: 'reload',
  class: 'dangerous',
  reason: '`reload` can take the device, its configuration or its software away',
};

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
});

/** The sheet over these lines: its words, its rows as `line, tag, tooltip`, and the button that says yes. */
async function sheet(...classes: TerminalLineClass[]) {
  const request: PasteQuestion = {
    sessionId: 's1',
    source: 'paste',
    title: 'AP1',
    text: classes.map((entry) => entry.line).join('\n'),
    classes,
    targets: 1,
  };
  await act(async () => {
    root.render(<PasteSheet request={request} onCancel={() => undefined} onConfirm={() => undefined} />);
  });
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!dialog) throw new Error('no sheet is open');
  return {
    text: dialog.textContent ?? '',
    rows: [...dialog.querySelectorAll('li')].map((row) => {
      const tag = row.querySelector('[title]');
      return [row.querySelector('code')?.textContent, tag?.textContent ?? null, tag?.getAttribute('title') ?? null];
    }),
    yes: dialog.querySelector<HTMLElement>('[data-autofocus]')?.dataset.variant,
  };
}

describe('the paste sheet', () => {
  it('names the class of every line that is not a read, with the reason of its own', async () => {
    const { rows } = await sheet(READ, CHANGE, SURVEY, RELOAD);
    expect(rows).toEqual([
      ['radio print', null, null],
      ['radio set wlan1', 'changes', CHANGE.reason],
      ['radio scan wlan1', 'disruptive', SURVEY.reason],
      ['reload', 'dangerous', RELOAD.reason],
    ]);
  });

  it('says of a survey what it does to the radio, and marks the yes as one that takes something down', async () => {
    const survey = await sheet(SURVEY);
    expect(survey.text).toContain(`One line, and it is disruptive. ${SURVEY.reason}.`);
    expect(survey.yes).toBe('danger');
    // As for a line that takes the device away, and unlike a change.
    expect((await sheet(RELOAD)).yes).toBe('danger');
    expect((await sheet(READ, CHANGE)).yes).toBe('primary');
  });
});
