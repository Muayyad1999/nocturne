/**
 * The toast store's two ways in: a toast, which is shown and kept, and a
 * recorded line, which is only kept — for an alert that rang with its strip
 * on screen, where a toast as well would be a second sign for the same thing.
 */

import { beforeEach, describe, expect, it } from 'vitest';
import { notifications, toast, useToasts } from './toasts';

beforeEach(() => {
  useToasts.setState({ toasts: [], history: [], unread: 0 });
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
});
