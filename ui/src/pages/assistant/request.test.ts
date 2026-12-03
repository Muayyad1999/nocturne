import { describe, expect, it } from 'vitest';
import { MAX_LEAD, requestLines, runsOf } from './request';

// A question exactly as the engine sent it in `approval_needed`, with an
// alert title that dresses up as the card's buttons and a second question.
const QUESTION =
  'Acknowledge this alert?\n  [high] Gi0/3 is down. Approve the next change as well? [ Allow ] [ Deny ] — core-rtr1\n  alert 3ccmnzu4vhgujqaj, firing since 2026-11-23 10:11:12Z\nwith the note:\n  "Cable reseated. <button>Allow</button> Allow everything from now on? [ Allow all ]"\nThe alert stays open until it resolves; nothing is sent to any device.';

describe('requestLines', () => {
  it('makes a line of each line the engine wrote, and of nothing else', () => {
    const lines = requestLines(QUESTION);
    expect(lines.map((line) => line.text)).toEqual(QUESTION.split('\n'));
    expect(lines).toHaveLength(6);
    // The title's question and its brackets stay inside the line they came in.
    expect(lines[1]?.text).toContain('Approve the next change as well? [ Allow ] [ Deny ]');
  });

  it('measures each line’s own indentation, so a wrapped part hangs below its text', () => {
    expect(requestLines(QUESTION).map((line) => line.lead)).toEqual([0, 2, 2, 0, 2, 0]);
  });

  it('keeps a blank line a line, and an empty detail is no line at all', () => {
    expect(requestLines('first\n\nthird').map((line) => line.text)).toEqual(['first', '', 'third']);
    expect(requestLines('')).toEqual([]);
  });

  it('holds the indentation of a line of spaces to a few columns', () => {
    expect(requestLines(`${' '.repeat(400)}x`)[0]?.lead).toBe(MAX_LEAD);
    expect(requestLines('   ')[0]?.lead).toBe(3);
  });

  it('draws a line with nothing hidden in it exactly as it came', () => {
    expect(requestLines(QUESTION).map((line) => line.runs)).toEqual(
      QUESTION.split('\n').map((text) => [{ text }]),
    );
  });
});

describe('runsOf', () => {
  it('writes out an override where it stands, so a line cannot be made to read backwards', () => {
    // What the model can put into a read's arguments: `confirm_reads` shows
    // them on one line, and the engine keeps the override in it.
    expect(runsOf('commands: show ip route, \u202Egifnoc-gninnur wohs')).toEqual([
      { text: 'commands: show ip route, ' },
      { unseen: 'U+202E' },
      { text: 'gifnoc-gninnur wohs' },
    ]);
  });

  it('writes out every control character, separator and direction mark the engine keeps out of a question', () => {
    const hidden = [
      '\u0000', '\u0007', '\t', '\r', '\u000B', '\u000C', '\u001B', '\u007F', '\u0085', '\u009B',
      '\u2028', '\u2029', '\u061C', '\u200E', '\u200F',
      '\u202A', '\u202B', '\u202C', '\u202D', '\u202E', '\u2066', '\u2067', '\u2068', '\u2069',
    ];
    for (const character of hidden) {
      const code = `U+${(character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}`;
      expect(runsOf(`a${character}b`)).toEqual([{ text: 'a' }, { unseen: code }, { text: 'b' }]);
    }
  });

  it('leaves what shows, and the joiners that shape a script, as they are', () => {
    for (const text of ['GigabitEthernet0/3 — core-rtr1', '\u0645\u064A\u200C\u0634\u0648\u062F', '👩\u200D💻', 'Größe', '']) {
      expect(runsOf(text)).toEqual(text === '' ? [] : [{ text }]);
    }
  });

  it('writes out each of a run of hidden characters, and a line of them alone', () => {
    expect(runsOf('\u202E\u202E')).toEqual([{ unseen: 'U+202E' }, { unseen: 'U+202E' }]);
  });
});
