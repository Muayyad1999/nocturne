// @vitest-environment happy-dom
/** Which axis a chart is given, and that it is told what was done to the thing it is of. */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MetricSeries } from '@/api/types/monitor';
import type { TimeSeriesChartProps } from '@/design/TimeSeriesChart';
import { newWorld } from '../../../tests/support/radioClient';
import { mount, unmount } from '../../../tests/support/radioScreen';
import { MetricChart } from './MetricChart';

vi.mock('@/api/client', async () => (await import('../../../tests/support/radioClient')).client);

let given: TimeSeriesChartProps;
vi.mock('@/design/TimeSeriesChart', () => ({
  TimeSeriesChart: (props: TimeSeriesChartProps) => {
    given = props;
    return null;
  },
}));

let answers: (number | null)[][] = [];

beforeEach(() => {
  newWorld().overrides['metrics.query_many'] = (params) =>
    (params as { series: { device_id: string; metric: string; instance: string }[] }).series.map(
      (series, index) =>
        ({
          ...series,
          points: (answers[index] ?? []).flatMap((value, at) => (value === null ? [] : [[at * 60_000, value]])),
          step_s: 60,
          rollup: 'raw',
          recorded: true,
        }) as MetricSeries,
    );
});
afterEach(unmount);

const lines = (metric: string, count = 1) =>
  Array.from({ length: count }, (_, index) => ({ device_id: `d${index}`, metric, instance: 'wlan1' }));

describe('the axis of a chart', () => {
  it('follows the data where zero says nothing: from zero, a move of 50 MHz would be a flat line', async () => {
    answers = [[5745, 5745, 5795]];
    await mount(<MetricChart title="Frequency" lines={lines('radio.freq_mhz')} since={0} step_s={60} />);
    expect([given.min, given.max]).toEqual([5735, 5805]);
  });

  it('holds every line that is on it', async () => {
    answers = [
      [-58, -60],
      [-71, -69],
    ];
    await mount(<MetricChart title="Signal" lines={lines('radio.signal_dbm', 2)} since={0} step_s={60} />);
    expect([given.min, given.max]).toEqual([-74, -55]);
  });

  it('is left to the chart while there is no figure to follow', async () => {
    answers = [[]];
    await mount(<MetricChart title="Signal" lines={lines('radio.signal_dbm')} since={0} step_s={60} />);
    expect([given.min, given.max]).toEqual([undefined, undefined]);
  });

  it('is as it always was for everything else', async () => {
    answers = [[12, 40]];
    await mount(<MetricChart title="CPU" lines={lines('cpu.pct')} since={0} step_s={60} />);
    expect([given.min, given.max]).toEqual([undefined, 100]);
  });
});

describe('what was done to the thing', () => {
  it('is handed to the chart, which marks it', async () => {
    const marks = [{ at: 60_000, label: 'to 5795/40' }];
    answers = [[-58, -60]];
    await mount(<MetricChart title="Signal" lines={lines('radio.signal_dbm')} since={0} step_s={60} marks={marks} />);
    expect(given.marks).toEqual(marks);
  });
});
