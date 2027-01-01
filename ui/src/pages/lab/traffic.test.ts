import { describe, expect, it } from 'vitest';
import { flowOf, markingName, patternWords, type FlowDraft } from './traffic';

const draft: FlowDraft = {
  src: 'PC1',
  dst: '10.0.0.9',
  rate: '2.5',
  unit: '1000000',
  shape: 'steady',
  period: '60',
  on: '5',
  off: '20',
  dscp: '46',
};

describe('the form that adds traffic', () => {
  it('describes it as the lab takes it', () => {
    expect(flowOf(draft)).toEqual({
      flow: { src: 'PC1', dst_ip: '10.0.0.9', bps: 2_500_000, pattern: 'constant', dscp: 46 },
    });
    expect(flowOf({ ...draft, rate: '2,5' })).toMatchObject({ flow: { bps: 2_500_000 } });
    expect(flowOf({ ...draft, shape: 'waves' })).toMatchObject({ flow: { pattern: { sine: { period_s: 60 } } } });
    expect(flowOf({ ...draft, shape: 'bursts' })).toMatchObject({
      flow: { pattern: { burst: { on_s: 5, off_s: 20 } } },
    });
  });

  it('says what is wrong, and where', () => {
    for (const rate of ['', '0', '-3', '1e9', 'fast', '5000000']) {
      expect(flowOf({ ...draft, rate })).toMatchObject({ field: 'bps' });
    }
    expect(flowOf({ ...draft, dst: ' ' })).toMatchObject({ field: 'dst_ip' });
    expect(flowOf({ ...draft, src: '' })).toMatchObject({ field: 'src' });
    expect(flowOf({ ...draft, shape: 'waves', period: '0' })).toMatchObject({ field: 'period' });
    expect(flowOf({ ...draft, shape: 'bursts', on: '0' })).toMatchObject({ field: 'on' });
    expect(flowOf({ ...draft, shape: 'bursts', off: '' })).toMatchObject({ field: 'off' });
  });
});

it('a marking has its name, and one without a name its number', () => {
  expect(markingName(46)).toBe('EF');
  expect(markingName(undefined)).toBe('DF');
  expect(markingName(5)).toBe('DSCP 5');
  expect(patternWords({ burst: { on_s: 5, off_s: 20 } })).toBe('in bursts, 5 s on and 20 s off');
});
