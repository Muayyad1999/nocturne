// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, expect, it, vi } from 'vitest';
import { useToasts } from '@/design/Toast';
import { byName, click, mount, settle, unmount } from '../shared/testingDom';
import { ForgetButton } from './About';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));
vi.mock('@/design/Dialog', async (original) => ({ ...(await original<object>()), confirm: async () => true }));

afterEach(() => {
  unmount();
  act(() => useToasts.setState({ toasts: [], history: [], unread: 0 }));
});

it('says that a list that waited is gone with the text that was forgotten', async () => {
  backend.rpc.mockResolvedValue({ instead: 'removed on 1 Jan 2027', steps: 2, lists: 1 });
  mount(<ForgetButton of="place:b2a" what="notes" name="Closet 2A" />);
  click(byName('button', 'Forget'));
  await settle();
  expect(useToasts.getState().toasts[0]?.description).toBe(
    '“removed on 1 Jan 2027” stands there now. It went out of 2 steps of the history and 1 pasted list that waited: paste that one again without it.',
  );
});
