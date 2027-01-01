/**
 * Whether a lab runs, in the words the list and the editor share. A lab that
 * is being started is a third thing: everything it shows is still that of a
 * stopped one, and pressing Stop ends the start.
 */

import { CircleStop, Hourglass, Play } from 'lucide-react';
import type { MouseEvent } from 'react';
import type { RpcError } from '@/api/errors';
import { StatusPill } from '@/design/StatusPill';
import { toast } from '@/design/Toast';

export interface RunStateProps {
  running: boolean;
  /** Somebody, here or elsewhere, has started it and it does not run yet. */
  starting: boolean;
}

export function RunState({ running, starting }: RunStateProps) {
  if (running) {
    return (
      <StatusPill tone="ok" icon={Play}>
        Running
      </StatusPill>
    );
  }
  if (starting) {
    return (
      <StatusPill tone="info" icon={Hourglass} title="Its devices are booting and finding each other">
        Starting
      </StatusPill>
    );
  }
  return (
    <StatusPill tone="idle" icon={CircleStop}>
      Stopped
    </StatusPill>
  );
}

/** Why a start did not end in a running lab. Somebody who stopped it got what he asked for. */
export function notStarted(error: RpcError): void {
  if (error.code === 'cancelled') toast.info('The lab was stopped before it ran');
  else toast.error('The lab did not start', { description: error.message });
}

/**
 * Start turns into Stop under the pointer as soon as the engine has begun, and
 * whoever double-clicks Start must not have stopped the lab with it.
 */
export function secondOfDoubleClick(event: MouseEvent): boolean {
  return event.detail > 1;
}
