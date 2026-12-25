/**
 * "Note for the shift": the shift log on any page, by a key or the palette.
 *
 * The page a person is on says what they are looking at (`aboutAddress`), so
 * a line written there is about that device, that alert or that incident
 * without being told, and a press takes it off again.
 *
 * It draws nothing until it is asked for, and it registers nothing in a build
 * that has no shift log. Mounting it is all a frame has to do:
 *
 *   const ShiftLogKey = lazy(() => import('@/pages/ops/ShiftLogKey'));
 *   <Suspense fallback={null}><ShiftLogKey /></Suspense>
 */

import { PenLine } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useLocation } from 'react-router';
import { rpc } from '@/api/client';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { Device } from '@/api/types/core';
import type { LogLine } from '@/api/types/ops';
import { registerCommand } from '@/app/CommandPalette/commands';
import { destination } from '@/app/destinations';
import { Dialog } from '@/design/Dialog';
import { toast } from '@/design/Toast';
import { LogComposer } from './LogComposer';
import { aboutAddress, type About } from './logLine';

export default function ShiftLogKey() {
  const has = useHasMethod('ops.log.add') === true;
  const location = useLocation();
  const [about, setAbout] = useState<About | null>(null);
  // Read when the key is pressed, so the command need not be registered anew
  // for every page.
  const here = useRef(location);
  useEffect(() => {
    here.current = location;
  }, [location]);

  useEffect(() => {
    if (!has) return;
    return registerCommand({
      id: 'ops.log.write',
      title: 'Note for the shift',
      group: destination('ops').label,
      keywords: ['shift log', 'write down', 'called', 'phone', 'log line'],
      // H for the handover it goes into. Not L: a password manager fills in a
      // login with Ctrl+Shift+L, and no page can take that key from it.
      shortcut: 'mod+shift+h',
      icon: PenLine,
      run: () => setAbout(aboutAddress(here.current.pathname, here.current.search)),
    });
  }, [has]);

  if (about === null) return null;
  return <Write about={about} onAbout={setAbout} onClose={() => setAbout(null)} />;
}

function Write({
  about,
  onAbout,
  onClose,
}: {
  about: About;
  onAbout: (about: About) => void;
  onClose: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  // Names for the ids of the address. Without them the line is written all
  // the same: the engine knows the records by their ids.
  const devices = useRpc<Device[]>('devices.list', undefined, {
    enabled: about.device_id !== undefined,
  });
  const incident = useRpc<{ title: string }>(
    'incidents.get',
    about.incident_id === undefined ? undefined : { id: about.incident_id },
    { enabled: about.incident_id !== undefined },
  );
  const device = devices.data?.find((entry) => entry.id === about.device_id);
  // An address can name a device that is gone. A line cannot be about it.
  const gone = devices.data !== undefined && about.device_id !== undefined && device === undefined;
  const subject: About = gone ? { ...about, device_id: undefined } : about;

  const names = [
    subject.device_id && (device?.name ?? 'the device on this page'),
    subject.alert_id && 'the alert on this page',
    subject.incident_id && (incident.data ? `“${incident.data.title}”` : 'the incident on this page'),
  ].filter((name) => typeof name === 'string' && name !== '');

  const written = (line: LogLine) => {
    onClose();
    toast.success('It is in the shift log', {
      description:
        line.incident_ids.length > 0
          ? 'It also stands on the timeline of the incident it belongs to.'
          : undefined,
      action: {
        label: 'Undo',
        onSelect: () => {
          rpc('ops.log.delete', { id: line.id }).catch((error: unknown) =>
            toast.error('The line could not be removed', {
              description: error instanceof Error ? error.message : undefined,
            }),
          );
        },
      },
    });
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title="Note for the shift"
      description="One line with its time. It goes into the handover."
      size="md"
    >
      <LogComposer
        ref={field}
        autoFocus
        about={subject}
        aboutLabel={names.length > 0 ? <b>{names.join(' and ')}</b> : undefined}
        onNotAbout={() => {
          onAbout({});
          field.current?.focus();
        }}
        onWritten={written}
      />
    </Dialog>
  );
}
