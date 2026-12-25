// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { DiffLine, DiffResult, SectionChange } from '@/api/types/config';
import { VersionDiff, type VersionDiffProps } from './VersionDiff';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function diff(
  lines: DiffLine[],
  extra: Partial<Pick<DiffResult, 'sections' | 'own'>> = {},
): VersionDiffProps['diff'] {
  const count = (tag: string) => lines.filter((line) => line.tag === tag).length;
  return { diff: { lines, added: count('+'), removed: count('-') }, sections: [], ...extra };
}

function show(props: Partial<VersionDiffProps> & Pick<VersionDiffProps, 'diff'>): void {
  act(() => root.render(<VersionDiff label="Version 2 compared with version 1" {...props} />));
}

const press = (name: RegExp) => {
  const button = [...host.querySelectorAll('button')].find((entry) => name.test(entry.textContent ?? ''));
  if (!button) throw new Error(`no button ${name}`);
  act(() => button.click());
};
const rows = (kind?: string) =>
  [...host.querySelectorAll<HTMLElement>('tr')].filter((row) => !kind || row.dataset.kind === kind);

const EDIT: DiffLine[] = [
  { tag: ' ', text: 'interface Gi0/1', old_line: 5, new_line: 5 },
  { tag: '-', text: ' switchport access vlan 10', old_line: 6 },
  { tag: '+', text: ' switchport access vlan 20', new_line: 6 },
];

describe('a comparison', () => {
  it('counts lines added and removed, whatever the lengths of the two texts', () => {
    show({ diff: diff(EDIT) });
    const counts = host.querySelector('[data-testid="diff-counts"]')?.textContent;
    expect(counts).toContain('+1 added');
    expect(counts).toContain('−1 removed');
  });

  it('says what plus and minus stand for when neither side is the older one', () => {
    show({ diff: diff(EDIT), sides: { added: 'only on SW2', removed: 'only on SW1' } });
    const counts = host.querySelector('[data-testid="diff-counts"]')?.textContent;
    expect(counts).toContain('+ only on SW2');
    expect(counts).toContain('− only on SW1');
    expect(rows('add')[0]?.textContent).toContain('only on SW2: ');
    expect(host.textContent).not.toContain('added');
  });

  it('shows a line that is only the devices’ own as neither added nor removed, with both texts', () => {
    show({
      diff: diff([{ tag: ' ', text: 'hostname SW1', old_line: 3, new_line: 3 }, ...EDIT], {
        own: {
          lines: [{ old_line: 3, new_line: 3, old: 'hostname SW1', new: 'hostname SW2' }],
          a: { names: ['SW1'], addresses: [] },
          b: { names: ['SW2'], addresses: [] },
        },
      }),
    });
    expect(rows('own')).toHaveLength(1);
    expect(rows('own')[0]?.textContent).toContain('hostname SW1 ≈ hostname SW2');
    press(/Side by side/);
    const cells = [...(rows('own')[0]?.querySelectorAll('td') ?? [])].map((cell) => cell.textContent);
    expect(cells).toEqual(['3', 'hostname SW1', '3', 'hostname SW2']);
  });

  it('in which nothing differs says so in the words of whoever compares', () => {
    show({ diff: diff([]), nothing: 'Not one line differs between SW1 and SW2.' });
    expect(host.querySelector('[data-testid="no-difference"]')?.textContent).toBe(
      'Not one line differs between SW1 and SW2.',
    );
    expect([...host.querySelectorAll('button')]).toHaveLength(0);
  });

  // A thousand rows take a DOM without an engine seconds, on a busy machine more than a test is given.
  it('of thousands of lines draws the first ones, says so, and draws the rest when asked', { timeout: 60_000 }, () => {
    const lines = Array.from({ length: 1_200 }, (_, index) => ({
      tag: '+',
      text: `ip route 10.0.${index}.0`,
      new_line: index + 1,
    }));
    show({ diff: diff(lines) });
    expect(rows()).toHaveLength(1_000);
    // Grouped by thin spaces, as every count of this interface is.
    expect(host.querySelector('[data-testid="diff-cut"]')?.textContent?.replace(/\s/g, ' ')).toContain(
      'The first 1 000 of 1 200 lines',
    );
    press(/Show all of them/);
    expect(rows()).toHaveLength(1_200);
    expect(host.querySelector('[data-testid="diff-cut"]')).toBeNull();
  });

  it('across many sections names some of them, and all of them when asked', () => {
    const sections: SectionChange[] = Array.from({ length: 40 }, (_, index) => ({
      path: [`interface Gi0/${index + 1}`],
      added: 1,
      removed: 0,
    }));
    show({ diff: diff(EDIT, { sections }) });
    expect(host.querySelectorAll('[title^="interface"]')).toHaveLength(12);
    press(/28 more sections/);
    expect(host.querySelectorAll('[title^="interface"]')).toHaveLength(40);
  });

  it('remembers which of the two layouts a person reads in', () => {
    show({ diff: diff(EDIT) });
    press(/Side by side/);
    act(() => root.render(null));
    show({ diff: diff(EDIT) });
    expect(host.querySelector('table[data-split]')).not.toBeNull();
    // An edited line is one row there.
    expect(rows('change')).toHaveLength(1);
  });
});
