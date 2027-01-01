/** A terminal on a device, from a list of things: it opens and is shown where terminals are. */

import { useNavigate } from 'react-router';
import { useHasMethod, useRpcMutation } from '@/api/hooks';
import type { SessionInfo, TerminalOpenParams } from '@/api/types/terminal';
import { useTerminalLayout } from '@/pages/terminal/layout';

export function useTerminal(): ((deviceIds: readonly string[]) => void) | undefined {
  const navigate = useNavigate();
  const canOpen = useHasMethod('terminal.open') === true;
  const open = useRpcMutation<SessionInfo, TerminalOpenParams>('terminal.open', {
    invalidates: ['terminal.list'],
    errorToast: 'Could not open a terminal',
  });
  if (!canOpen) return undefined;
  return (deviceIds) => {
    void (async () => {
      const opened = await Promise.allSettled(deviceIds.map((device_id) => open.mutateAsync({ device_id })));
      const sessions = opened.flatMap((one) => (one.status === 'fulfilled' ? [one.value.id] : []));
      if (sessions.length === 0) return;
      for (const id of sessions) useTerminalLayout.getState().open(id);
      await navigate('/terminal');
    })();
  };
}
