import { describe, expect, it } from 'vitest';
import type { LinkPolicy } from '@/api/types/radio';
import { EMPTY_END, endInput, endProblem, isMac, pairProblem, parseRate, parseSpectrum, policyForm, policyOf, spectrumText } from './linkForm';

describe('a committed rate', () => {
  it('is typed in megabits, with either decimal mark', () => {
    expect(parseRate(' 40 ')).toEqual({ bps: 40_000_000 });
    expect(parseRate('2,5')).toEqual({ bps: 2_500_000 });
  });

  it('left empty is no commitment, which is not a commitment of nothing', () => {
    expect(parseRate('')).toEqual({ bps: null });
    expect(parseRate('0')).toHaveProperty('error');
    expect(parseRate('-3')).toHaveProperty('error');
    expect(parseRate('fast')).toHaveProperty('error');
  });
});

describe('spectrum a link must not use', () => {
  it('is a range, or one frequency', () => {
    expect(parseSpectrum('5600-5650')).toEqual([5600, 5650]);
    expect(parseSpectrum(' 5600 \u2013 5650 ')).toEqual([5600, 5650]);
    expect(parseSpectrum('5785')).toEqual([5785, 5785]);
    expect(parseSpectrum('5650-5600')).toBeNull();
    expect(parseSpectrum('56oo')).toBeNull();
  });

  it('is written back as it was typed', () => {
    expect(['5600-5650', '5785'].map((text) => spectrumText(parseSpectrum(text) ?? [0, 0]))).toEqual(['5600-5650', '5785']);
  });
});

describe('the settings of a link', () => {
  const policy: LinkPolicy = { committed_down_bps: 40_000_000, committed_up_bps: null, exclude_mhz: [[5600, 5650]], evaluate: true };

  it('survive the form unchanged', () => {
    expect(policyOf(policyForm(policy))).toEqual(policy);
  });

  it('are sent as nothing when a field is emptied: left out, the old value would stay', () => {
    const emptied = policyOf({ ...policyForm(policy), down: '', exclude: [] });
    expect(emptied).toEqual({ committed_down_bps: null, committed_up_bps: null, exclude_mhz: [], evaluate: true });
  });

  it('are not sent while one of them is wrong', () => {
    expect(policyOf({ ...policyForm(policy), up: 'x' })).toBeNull();
    expect(policyOf({ ...policyForm(policy), exclude: ['5600-5650', 'radar'] })).toBeNull();
  });
});

describe('two radios paired by hand', () => {
  const a = { ...EMPTY_END, device_id: 'd1', interface: 'wlan1' };
  const far = { ...EMPTY_END, known: false, mac: '48:8F:5A:11:22:33' };

  it('need to be named, each in the way it can be', () => {
    expect(endProblem(EMPTY_END)).toBe('Choose the device.');
    expect(endProblem({ ...a, interface: ' ' })).toBe('Name the radio interface.');
    expect(endProblem(a)).toBeNull();
    expect(endProblem({ ...far, mac: '48:8f' })).toContain('Give the MAC address');
    expect(endProblem(far)).toBeNull();
  });

  it('may be named by an address in any of the usual ways of writing one', () => {
    for (const mac of ['48:8F:5A:11:22:33', '48-8f-5a-11-22-33', '488f.5a11.2233', '488f5a112233']) expect(isMac(mac)).toBe(true);
    for (const mac of ['48:8f:5a:11:22', '48:8f-5a:11:22:33', 'zz:8f:5a:11:22:33', '']) expect(isMac(mac)).toBe(false);
  });

  it('are not the same radio, and not two that nobody can read', () => {
    expect(pairProblem(a, { ...a })).toBe('These are the same radio.');
    expect(pairProblem(a, { ...a, interface: 'wlan2' })).toBeNull();
    expect(pairProblem(a, far)).toBeNull();
    expect(pairProblem(far, { ...far, mac: '48:8F:5A:11:22:44' })).toContain('At least one of the two must be in the inventory');
    // Both forms start empty: that is unfinished, not one radio twice.
    expect(pairProblem(EMPTY_END, EMPTY_END)).toBeNull();
  });

  it('are sent without what does not belong to the kind of end', () => {
    expect(endInput({ ...a, mac: 'typed before', seen_as: 'x' })).toEqual({ device_id: 'd1', interface: 'wlan1' });
    expect(endInput({ ...far, seen_as: ' barn ' })).toEqual({ mac: '48:8F:5A:11:22:33', seen_as: 'barn' });
    expect(endInput(far)).toEqual({ mac: '48:8F:5A:11:22:33' });
  });
});
