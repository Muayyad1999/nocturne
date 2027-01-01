/** Where a list comes in: pasted, typed, dropped or chosen as a file; and the ones that wait. */

import { FileUp } from 'lucide-react';
import { useRef, useState, type ClipboardEvent } from 'react';
import { Button } from '@/design/Button';
import { Textarea } from '@/design/Textarea';
import { matchesShortcut } from '@/lib/keyboard';
import type { Source as Read } from './useReading';
import { Waiting } from './Waiting';
import styles from './paste.module.css';

/** As the engine takes them: 8 MB of a file. */
export const MOST_BYTES = 8 * 1024 * 1024;

/** A file as it is, in whatever encoding: the engine finds out which. */
export async function base64Of(file: Blob): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let text = '';
  // In parts: a call with a million arguments is refused.
  for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(text);
}

export interface SourceProps {
  busy: boolean;
  /** Why the last one could not be read. */
  error: string | null;
  onRead: (source: Read) => void;
  onGoOn: (id: string) => void;
}

export function Source({ busy, error, onRead, onGoOn }: SourceProps) {
  const [text, setText] = useState('');
  const [over, setOver] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const take = async (file: File) => {
    setWrong(null);
    if (file.size > MOST_BYTES) {
      setWrong(`“${file.name}” is larger than 8 MB. Save only the sheet that is meant.`);
      return;
    }
    try {
      onRead({ file: { name: file.name, base64: await base64Of(file) } });
    } catch {
      setWrong(`“${file.name}” could not be read. Is it still there, and not open elsewhere?`);
    }
  };
  const read = () => {
    setWrong(null);
    if (text.trim() !== '') onRead({ text });
  };
  /** What is pasted into the empty field is the list: it is read at once. */
  const onPaste = (event: ClipboardEvent) => {
    const [file] = event.clipboardData.files;
    const pasted = event.clipboardData.getData('text/plain');
    if (file && pasted === '') {
      event.preventDefault();
      void take(file);
    } else if (text.trim() === '' && pasted.trim().includes('\n')) {
      event.preventDefault();
      setText(pasted);
      setWrong(null);
      onRead({ text: pasted });
    }
  };
  const said = wrong ?? error;

  return (
    <div className={styles.source}>
      <Waiting onGoOn={onGoOn} />
      {/*
        While something is dragged over the zone the file input lies over all
        of it, so the drop lands on the input: the desktop application on
        Linux lets a page read a dropped file in no other way. The same as in
        the import of devices.
      */}
      <div
        className={styles.drop}
        data-over={over}
        onDragOver={(event) => {
          event.preventDefault();
          setOver(true);
        }}
        onDragLeave={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          const isOutside =
            event.clientX <= box.left || event.clientX >= box.right || event.clientY <= box.top || event.clientY >= box.bottom;
          if (event.target === fileRef.current || isOutside) setOver(false);
        }}
        onDrop={(event) => {
          setOver(false);
          if (event.target === fileRef.current) return;
          event.preventDefault();
          const file = event.dataTransfer.files[0];
          if (file) void take(file);
        }}
        onMouseMove={() => {
          if (over) setOver(false);
        }}
      >
        <label className={styles.dropLabel} htmlFor="list-to-read">
          The list
        </label>
        <Textarea
          id="list-to-read"
          className={styles.field}
          mono
          autoFocus
          rows={12}
          dir="auto"
          spellCheck={false}
          placeholder={'Name\tBuilding\tCloset\tHangs on\tPort\nSW-B2\tBuilding B\tCloset 2A\nATTIC-B\tBuilding B\tAttic\tSW-B2\t7'}
          invalid={said !== null}
          aria-describedby={said === null ? undefined : 'list-wrong'}
          value={text}
          onPaste={onPaste}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (!matchesShortcut(event.nativeEvent, 'mod+enter')) return;
            event.preventDefault();
            read();
          }}
        />
        {said !== null && (
          <p id="list-wrong" role="alert" className={styles.wrong}>
            {said}
          </p>
        )}
        <div className={styles.dropRow}>
          <Button variant="primary" loading={busy} disabled={text.trim() === ''} title="Ctrl+Enter" onClick={read}>
            Read it
          </Button>
          <Button icon={FileUp} disabled={busy} onClick={() => fileRef.current?.click()}>
            Choose a file
          </Button>
          <span className={styles.quiet}>or drop one here: CSV, or text of any kind. Nothing is written yet.</span>
          <input
            ref={fileRef}
            className={styles.file}
            type="file"
            accept=".csv,.tsv,.txt,.tab,text/*"
            tabIndex={-1}
            aria-hidden="true"
            title="A file with a list"
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (file) void take(file);
              event.target.value = '';
            }}
          />
        </div>
      </div>

      <section className={styles.forms} aria-label="What can be read">
        <h2>What can be read</h2>
        <dl>
          <dt>A table from a spreadsheet</dt>
          <dd>Copy the cells and paste them, with or without headings. Columns in any order; what one is can be said afterwards.</dd>
          <dt>Buildings and rooms</dt>
          <dd>
            <code>HQ / Building B / Floor 2</code>, one a line, or a list in which the lower levels are indented.
          </dd>
          <dt>Cables, in one line</dt>
          <dd>
            <code>SW-B2 1-24 to Panel A 1-24 blue 1m</code>
          </dd>
        </dl>
      </section>
    </div>
  );
}
