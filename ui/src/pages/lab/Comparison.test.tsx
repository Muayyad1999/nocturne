import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { CompareRow, CompareTable } from '@/api/types/lab';
import { Side } from './Comparison';

// It ticks, and a page that is only written out has nothing that ticks.
vi.mock('@/design/TimeAgo', () => ({ TimeAgo: () => 'a while ago' }));

const same: CompareRow = {
  key: '10',
  device: ['STAFF', 'active'],
  copy: ['STAFF', 'active'],
  state: 'same',
};
const nameless: CompareRow = {
  key: '998',
  device: ['CAMERAS', 'active'],
  copy: ['VLAN0998', 'active'],
  state: 'different',
};

function shown(rows: CompareRow[], more: Partial<CompareTable> = {}): string {
  const count = (state: CompareRow['state']) => rows.filter((row) => row.state === state).length;
  const table: CompareTable = {
    kind: 'vlans',
    command: 'show vlan brief',
    columns: ['VLAN', 'Name', 'Status'],
    device_at: 1,
    copy_at: 1,
    rows,
    same: count('same'),
    explained: count('explained'),
    different: count('different'),
    left_out: 0,
    left_out_differing: 0,
    ...more,
  };
  return renderToStaticMarkup(<Side table={table} device="south-core" copy="SOUTH-CORE" />);
}

describe('a copy beside its device', () => {
  it('says what differs before the two sides, where no scroll bar hides it', () => {
    const html = shown([nameless, same]);
    expect(html.indexOf('Differs')).toBeGreaterThan(html.indexOf('998'));
    expect(html.indexOf('Differs')).toBeLessThan(html.indexOf('CAMERAS'));
  });

  it('spends no column on a table whose heading has said that all is the same', () => {
    const html = shown([same]);
    expect(html).toContain('the same');
    expect(html).not.toContain('Compared');
  });

  it('says how many rows that differ it does not show', () => {
    expect(shown([nameless])).not.toContain('not shown');
    expect(shown([nameless], { left_out_differing: 1 })).toContain('1 more row differs and is not shown');
    expect(shown([nameless], { left_out_differing: 700 })).toContain('700 more rows differ and are not shown');
  });

  it('compares nothing where one of the two was never read, and says which', () => {
    const html = shown([], { copy_at: null });
    expect(html).not.toContain('<table>');
    expect(html).toContain('was never read');
    expect(html).not.toContain('the same');
  });
});
