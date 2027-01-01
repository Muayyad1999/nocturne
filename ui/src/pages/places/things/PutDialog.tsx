/** `P`: where these things are. */

import { useState } from 'react';
import type { ThingRow } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { useDoor } from '../door/useDoor';
import { useLate } from '../door/useLate';
import { type Choice, choiceText } from '../pick/choice';
import { PlacePicker } from '../pick/PlacePicker';
import type { Places } from '../shared/places';
import { listed } from '../shared/text';
import { useMine } from '../shared/usePlaces';

export interface PutDialogProps {
  things: readonly Pick<ThingRow, 'ref' | 'name'>[];
  places: Places;
  onClose: () => void;
  onDone: () => void;
  /** What stands there already, as somewhere to begin. */
  to?: Choice;
  lab?: string;
}

export function PutDialog({ things, places, onClose, onDone, to: first, lab }: PutDialogProps) {
  const { mine } = useMine();
  const door = useDoor();
  const [to, setTo] = useState<Choice | null>(first ?? null);
  const [busy, setBusy] = useState(false);
  const late = useLate(to, onDone);

  const put = async () => {
    if (!to || busy) return;
    setBusy(true);
    const outcome = await door.put(things, to, choiceText(to, places, 'last'), late());
    setBusy(false);
    if (outcome.is === 'done') onDone();
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={things.length === 1 ? `Where is ${things[0]?.name ?? ''}?` : `Where are these ${things.length}?`}
      {...(things.length > 1 ? { description: listed(things.map((thing) => thing.name), 6) } : {})}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" loading={busy} disabled={to === null} onClick={() => void put()}>
            Place
          </Button>
        </>
      }
    >
      <Field label="Place">
        <PlacePicker
          places={places}
          value={to}
          onChange={setTo}
          onEnter={(took) => {
            if (!took) void put();
          }}
          recent={mine?.recent}
          favourites={mine?.favourites}
          lab={lab}
        />
      </Field>
    </Dialog>
  );
}
