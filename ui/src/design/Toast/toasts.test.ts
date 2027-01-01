/**
 * The toast store's two ways in: a toast, which is shown and kept, and a
 * recorded line, which is only kept — for an alert that rang with its strip
 * on screen, where a toast as well would be a second sign for the same thing.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { notifications, toast, useToasts } from './toasts';

beforeEach(() => {
  useToasts.setState({ toasts: [], history: [], unread: 0 });
});

afterEach(() => {
  vi.useRealTimers();
});

describe('the bell', () => {
  it('recording adds to the bell without showing a toast', () => {
    notifications.record('error', 'Critical alert: Device down', { description: 'CORE-SW1' });
    expect(useToasts.getState().toasts).toEqual([]);
    expect(useToasts.getState().unread).toBe(1);
    expect(useToasts.getState().history).toMatchObject([
      { tone: 'error', title: 'Critical alert: Device down', description: 'CORE-SW1' },
    ]);

    // A toast is still both shown and kept, newest first.
    toast.success('Acknowledged');
    expect(useToasts.getState().toasts.map((item) => item.title)).toEqual(['Acknowledged']);
    expect(useToasts.getState().history.map((item) => item.title)).toEqual(['Acknowledged', 'Critical alert: Device down']);
    expect(useToasts.getState().unread).toBe(2);

    notifications.markAllRead();
    expect(useToasts.getState().unread).toBe(0);
  });

  it('keeps the last fifty of the hundreds a network that loses its core rings for, each its own line with its time', () => {
    const at = Date.UTC(2026, 11, 24, 3, 12);
    vi.useFakeTimers({ now: at });
    const ids = Array.from({ length: 300 }, (_, index) => notifications.record('error', `Critical alert: Access switch ${index}`));
    const { history, unread } = useToasts.getState();
    expect(new Set(ids).size).toBe(300);
    expect(history.map((item) => [item.id, item.at])).toEqual(ids.slice(-50).reverse().map((id) => [id, at]));
    expect(unread).toBe(300);
  });
});
