import { describe, expect, it } from 'vitest';
import type { MetricSeries } from '@/api/types/monitor';
import { classifyHours, countKinds, groupByDay, HOUR, hoursOfTheWeek, HOURS_SHOWN } from './week';

const NOW = new Date(2026, 11, 18, 20, 17, 0).getTime();
const hours = hoursOfTheWeek(NOW);

function series(points: [number, number][]): MetricSeries {
  return { device_id: 'd', metric: 'radio.freq_mhz', instance: 'wlan1', points, step_s: 3600, rollup: '1h', recorded: points.length > 0 };
}

describe('the hours of the week', () => {
  it('are the last seven days, the hour that is running last', () => {
    expect(hours).toHaveLength(HOURS_SHOWN);
    expect(hours.at(-1)).toBeLessThanOrEqual(NOW);
    expect(NOW - (hours.at(-1) ?? 0)).toBeLessThan(HOUR);
    expect((hours.at(-1) ?? 0) - (hours[0] ?? 0)).toBe((HOURS_SHOWN - 1) * HOUR);
  });

  it('stand under the day of the clock on the wall, each of them once', () => {
    const days = groupByDay(hours);
    expect(days.flatMap((day) => day.hours)).toEqual(hours.map((_, index) => index));
    for (const day of days) {
      for (const index of day.hours) expect(new Date(hours[index] ?? 0).getDate()).toBe(new Date(day.at).getDate());
    }
  });
});

describe('what is known of an hour', () => {
  const [a = 0, b = 0, c = 0, d = 0, e = 0] = hours;
  const some = [a, b, c, d, e];

  it('is one of five things, and nothing recorded is not a quiet one', () => {
    const kinds = classifyHours(
      some,
      {
        frequency: series([[a, 5745], [b, 5500], [c, 5745]]),
        peers: series([[a, 1], [b, 1], [c, 0], [d, 1]]),
      },
      5745,
    );
    expect(kinds).toEqual(['here', 'elsewhere', 'alone', 'unplaced', 'none']);
  });

  it('is not this channel when the link moved in the middle of it', () => {
    // The store averages an hour: half of it on 5745 and half on 5500 is neither.
    expect(classifyHours([a], { frequency: series([[a, 5622.5]]) }, 5745)).toEqual(['elsewhere']);
  });

  it('is not this channel while nobody knows which one this is', () => {
    expect(classifyHours([a, b], { frequency: series([[a, 5745]]) }, null)).toEqual(['unplaced', 'none']);
  });

  it('is found by the hour a bucket falls in, wherever in it the bucket starts', () => {
    expect(classifyHours([a], { frequency: series([[a + 1_000, 5745]]) }, 5745)).toEqual(['here']);
  });

  it('is counted by kind', () => {
    expect(countKinds(['here', 'here', 'alone', 'none'])).toEqual({ here: 2, elsewhere: 0, unplaced: 0, alone: 1, none: 1 });
  });
});
