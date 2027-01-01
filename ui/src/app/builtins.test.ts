// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { formatDateTime } from '@/lib/time';
import { engineStatus } from './builtins';

const SINCE = Date.UTC(2026, 11, 31, 3, 12, 40);

describe('engineStatus', () => {
  it('says since when nothing has arrived', () => {
    const item = engineStatus('offline', 'http', SINCE, true);
    expect(item.label).toBe('Engine offline');
    expect(item.detail).toBe(`Nothing has arrived since ${formatDateTime(SINCE)}. Reconnecting…`);
    expect(engineStatus('offline', 'http', null, null).detail).toBe('The connection was lost. Reconnecting…');
  });

  it('says since when it is connected', () => {
    const item = engineStatus('online', 'http', SINCE, true);
    expect(item).toMatchObject({
      tone: 'ok',
      label: 'Engine online',
      detail: `Connected to the Nocturne server since ${formatDateTime(SINCE)}`,
    });
  });

  it('owns up to a server whose silence means nothing, and does not speak of it on the desktop', () => {
    expect(engineStatus('online', 'http', SINCE, false).detail).toContain('noticed late');
    expect(engineStatus('online', 'tauri', SINCE, null).detail).toBe(
      `Connected to the built-in engine since ${formatDateTime(SINCE)}`,
    );
  });
});
