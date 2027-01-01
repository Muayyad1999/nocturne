/** Listens for the letters, and shows on `?` which there are. */

import { useEffect } from 'react';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Kbd } from '@/design/Kbd';
import { Switch } from '@/design/Switch';
import type { Door } from '../door/useDoor';
import { useMine } from '../shared/usePlaces';
import { inOrder, letters, useLetterKeys, useLetters, type Verb } from './verbs';
import styles from './Letters.module.css';

/** What `places.mine` keeps it under. */
const SHOW = 'letters';

export function Letters({ door }: { door: Door }) {
  const { mine, set } = useMine();
  const { sets, on, help, askedFrom } = useLetters();
  const kept = mine?.shows[SHOW] !== false;
  useEffect(() => letters.switch(kept), [kept]);
  useLetterKeys({ undo: () => void door.undoLast(), redo: () => void door.redoLast() });

  // One letter stands once, with what it does where the focus was.
  const verbs = new Map<string, Verb>();
  for (const verb of inOrder(sets, askedFrom).flatMap((set) => set.verbs)) {
    if (!verbs.has(verb.key)) verbs.set(verb.key, verb);
  }

  return (
    <Dialog
      open={help}
      onClose={() => letters.help(false)}
      title="Keys on this page"
      size="sm"
      footer={
        <Button variant="primary" data-autofocus="" onClick={() => letters.help(false)}>
          Close
        </Button>
      }
    >
      <dl className={styles.keys} data-off={!on || undefined}>
        {[...verbs].map(([key, { label }]) => (
          <div key={key}>
            <dt>
              <Kbd shortcut={key} />
            </dt>
            <dd>{label}</dd>
          </div>
        ))}
        <div>
          <dt>
            <Kbd shortcut="?" />
          </dt>
          <dd>This list</dd>
        </div>
      </dl>
      <dl className={styles.keys}>
        <div>
          <dt>
            <Kbd shortcut="mod+z" />
          </dt>
          <dd>Take back your last step</dd>
        </div>
        <div>
          <dt>
            <Kbd shortcut="mod+shift+z" />
          </dt>
          <dd>Do it again</dd>
        </div>
      </dl>
      <Switch checked={on} onChange={(event) => void set({ shows: { [SHOW]: event.target.checked } })}>
        Letter keys
      </Switch>
      <p className={styles.note}>Off is for whoever speaks to the computer: no word spoken sets anything off then.</p>
    </Dialog>
  );
}
