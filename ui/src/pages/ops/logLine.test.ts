/** A line of the shift log: what is sent, and what the page says it is about. */

import { describe, expect, it } from 'vitest';
import type { LogLine } from '@/api/types/ops';
import { aboutAddress, freshLine, isTyped, lineAgain, lineToSend } from './logLine';

const NOW = new Date(2026, 11, 25, 4, 30).getTime();

describe('a line that is being typed', () => {
  it('is sent with its writer and without a time when it happened now', () => {
    expect(lineToSend({ ...freshLine(), text: ' Guard at the gate ' }, 'Sara', {}, NOW)).toEqual({
      send: { text: 'Guard at the gate', author: 'Sara' },
    });
  });

  it('can be a call with nothing said yet, and a time that has passed', () => {
    const typed = { text: '', called: 'CampusFibre', time: '04:22' };
    expect(lineToSend(typed, 'Sara', { device_id: 'd1' }, NOW)).toEqual({
      send: {
        text: '',
        author: 'Sara',
        called: 'CampusFibre',
        at: new Date(2026, 11, 25, 4, 22).getTime(),
        device_id: 'd1',
      },
    });
  });

  it('says what is missing instead of being sent half', () => {
    expect(lineToSend({ ...freshLine(), text: '   ' }, 'Sara', {}, NOW)).toEqual({ missing: 'words' });
    expect(lineToSend({ ...freshLine(), text: 'x', time: '4 o’clock' }, 'Sara', {}, NOW)).toEqual({
      missing: 'time',
    });
    expect(lineToSend({ ...freshLine(), text: 'x' }, '  ', {}, NOW)).toEqual({ missing: 'author' });
  });

  it('is kept only in a shape that can be shown again', () => {
    expect(isTyped(freshLine())).toBe(true);
    expect(isTyped({ text: 'x' })).toBe(false);
    expect(isTyped(null)).toBe(false);
  });
});

describe('what a page is about', () => {
  it('is the device, the alert or the incident its address names', () => {
    expect(aboutAddress('/devices/d%201', '')).toEqual({ device_id: 'd 1' });
    expect(aboutAddress('/devices/d1/interfaces', '')).toEqual({ device_id: 'd1' });
    expect(aboutAddress('/config/history', '?device=d2&kind=running')).toEqual({ device_id: 'd2' });
    expect(aboutAddress('/monitoring/alerts', '?alert=a1&device=d2')).toEqual({
      device_id: 'd2',
      alert_id: 'a1',
    });
    expect(aboutAddress('/ops/incidents', '?incident=i1')).toEqual({ incident_id: 'i1' });
  });

  it('is nothing where the address names nothing', () => {
    expect(aboutAddress('/', '')).toEqual({});
    expect(aboutAddress('/devices', '?q=B-SW')).toEqual({});
    // Another page's word for something else.
    expect(aboutAddress('/logs', '?incident=i1&alert=3')).toEqual({});
    // Typed by hand, and not an address of anything.
    expect(aboutAddress('/devices/%E0%A4', '')).toEqual({});
  });
});

describe('a line that was removed by mistake', () => {
  it('comes back with everything it said', () => {
    const line: LogLine = {
      id: 'l1',
      at: NOW,
      text: 'they splice until 05:00',
      called: 'CampusFibre',
      author: 'Sara',
      device: { id: 'd1', name: 'B-AGG', lab: false },
      alert: { id: 'a1', title: 'B-AGG is down' },
      incident_ids: ['i1'],
      created_at: NOW + 1,
    };
    expect(lineAgain(line)).toEqual({
      text: 'they splice until 05:00',
      at: NOW,
      author: 'Sara',
      called: 'CampusFibre',
      device_id: 'd1',
      alert_id: 'a1',
      incident_id: 'i1',
    });
  });
});
