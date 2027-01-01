import { describe, expect, it } from 'vitest';
import { EMPTY } from '@/lib/format';
import { CH_5795 } from '../../../../tests/support/radioChanges';
import { figureRows } from './figures';

const rows = (claimed: unknown, recomputed: unknown) =>
  figureRows(claimed, recomputed).map((row) => [row.label, row.claimed, row.recomputed, row.compared]);

describe('the proposer’s figures beside the engine’s', () => {
  it('names what the score names, with its unit', () => {
    expect(
      rows(
        { channel: CH_5795, q: 0.875, down_bps: 45_000_000, ends: { master: { busy_snr_db: 21.5, signal_dbm: -58 } } },
        { channel: CH_5795, q: 0.875, down_bps: 45_000_000, ends: { master: { busy_snr_db: 21.5, signal_dbm: -58 } } },
      ),
    ).toEqual([
      ['Channel', '5805/40', '5805/40', 'the same'],
      ['Share of its need it would get', '0.875', '0.875', 'the same'],
      ['Downlink', '45\u00a0Mb/s', '45\u00a0Mb/s', 'the same'],
      ['Signal to noise, busy · master', '21.5\u00a0dB', '21.5\u00a0dB', 'the same'],
      ['Signal · master', '−58.0\u00a0dBm', '−58.0\u00a0dBm', 'the same'],
    ]);
  });

  it('marks the figures that differ and leaves the others alone', () => {
    expect(rows({ q: 1, gain: 0.42 }, { q: 1, gain: 0.31 })).toEqual([
      ['Share of its need it would get', '1', '1', 'the same'],
      ['Gain', '0.420', '0.310', 'differs'],
    ]);
  });

  it('says which side has no figure, instead of leaving the row out or calling it another figure', () => {
    expect(rows({ gain: 0.42 }, { harm: 0 })).toEqual([
      ['Taken from other links', 'not given', '0', 'one side only'],
      ['Gain', '0.420', 'not worked out', 'one side only'],
    ]);
  });

  it('keeps a figure it has no word for under its own name', () => {
    expect(rows({ new_figure: 3 }, { new_figure: 3 })[0]?.[0]).toBe('new figure');
  });

  it('shows whatever shape arrives, and nothing where there is nothing', () => {
    expect(rows(undefined, null)).toEqual([]);
    expect(rows('a word', 'a word')).toEqual([['Figure', 'a word', 'a word', 'the same']]);
    expect(rows({ list: [] }, { list: [1, 2] })).toEqual([['list', 'none', '1, 2', 'differs']]);
    expect(rows({ found: false, missing: null }, { found: true, missing: null })).toEqual([
      ['found', 'no', 'yes', 'differs'],
      ['missing', EMPTY, EMPTY, 'the same'],
    ]);
  });

  it('tells the candidates of a list apart by their place', () => {
    const labels = rows({ best: [{ q: 1 }, { q: 0.5 }] }, { best: [{ q: 1 }, { q: 0.5 }] }).map(([label]) => label);
    expect(new Set(labels).size).toBe(2);
  });
});
