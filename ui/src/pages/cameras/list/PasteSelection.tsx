/** Selecting by a list somebody has: names, numbers, addresses, labels. */

import { useState } from 'react';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import type { CameraList, CameraRow } from '@/api/types/cameras/list';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Textarea } from '@/design/Textarea';
import { toast } from '@/design/Toast';
import { ADD } from '../words/add';
import { SELECTION } from '../words/list';
import styles from './List.module.css';

/** What `cameras.list` takes at once. */
const AT_ONCE = 1_000;

/** One thing a line; in one single line also between commas and semicolons. */
export function linesOf(text: string): string[] {
  const lines = text.split(/[\r\n\t]+/).map((line) => line.trim());
  const filled = lines.filter(Boolean);
  return filled.length === 1 && filled[0]
    ? filled[0].split(/[,;]/).map((part) => part.trim()).filter(Boolean)
    : filled;
}

export interface PasteSelectionProps {
  onClose: () => void;
  onFound: (rows: readonly CameraRow[]) => void;
}

export function PasteSelection({ onClose, onFound }: PasteSelectionProps) {
  const [text, setText] = useState('');
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string>();
  const [left, setLeft] = useState<readonly string[]>([]);

  const run = async () => {
    const lines = linesOf(text);
    if (lines.length === 0) return;
    setRunning(true);
    setError(undefined);
    try {
      const rows = new Map<string, CameraRow>();
      const nothing: string[] = [];
      for (let at = 0; at < lines.length; at += AT_ONCE) {
        const answer = await rpc<CameraList>('cameras.list', {
          any: lines.slice(at, at + AT_ONCE),
          limit: AT_ONCE,
        });
        for (const row of answer.rows) rows.set(row.device_id, row);
        nothing.push(...(answer.fits_nothing ?? []));
      }
      onFound([...rows.values()]);
      toast.success(SELECTION.pasted(rows.size));
      if (nothing.length === 0) onClose();
      else setLeft(nothing);
    } catch (caught) {
      setError(toRpcError(caught).message);
    } finally {
      setRunning(false);
    }
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title={SELECTION.pasteTitle}
      description={SELECTION.pasteHelp}
      footer={
        <>
          <Button onClick={onClose}>{left.length > 0 ? ADD.close : ADD.cancel}</Button>
          <Button variant="primary" loading={running} disabled={text.trim() === ''} onClick={() => void run()}>
            {SELECTION.pasteRun}
          </Button>
        </>
      }
    >
      <Field label={SELECTION.pasteField} error={error}>
        <Textarea data-autofocus mono rows={8} value={text} onChange={(event) => setText(event.target.value)} />
      </Field>
      {left.length > 0 && (
        <div className={styles.left} role="status">
          <p>{SELECTION.fitsNothing(left.length)}</p>
          <ul>
            {left.map((line, index) => (
              <li key={`${index} ${line}`}>{line}</li>
            ))}
          </ul>
        </div>
      )}
    </Dialog>
  );
}
