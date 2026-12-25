/**
 * A document the backend rendered, on screen before it is saved.
 *
 * The incident review and the shift handover are both produced by the engine
 * (`incidents.export`, `handover.export`) in Markdown, CSV, HTML or JSON, so
 * this dialog renders nothing itself: it shows exactly the text that will be
 * written to the file, which is the only way a person can check a document
 * before pasting it into a ticket.
 *
 * HTML is shown in a sandboxed frame rather than as source, because the point
 * of the HTML form is that it prints — and a self-contained document with no
 * scripts is exactly what is safe to put in a frame with scripting off. That
 * frame allows nothing, so it cannot be asked to print either: Print hands
 * the same text to a frame made for it (`PrintFrame.tsx`).
 */

import { Copy, Download, Printer } from 'lucide-react';
import { useState } from 'react';
import type { Format } from '@/api/types/ops';
import { Button } from '@/design/Button';
import { CodeBlock } from '@/design/CodeBlock';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { download } from '@/lib/download';
import { formatBytes, plural } from '@/lib/format';
import { useRendered, type ExportMethod } from './data';
import styles from './Export.module.css';
import { utcOffsetMinutes } from './moments';
import { usePrintFrame } from './PrintFrame';

const FORMATS: readonly { value: Format; label: string; about: string }[] = [
  { value: 'markdown', label: 'Markdown', about: 'For a ticket, a wiki or a pull request.' },
  { value: 'html', label: 'HTML', about: 'Self-contained, with its own styling. Prints well.' },
  { value: 'csv', label: 'CSV', about: 'The tables only, for a spreadsheet.' },
  { value: 'json', label: 'JSON', about: 'The document’s structure, with raw timestamps.' },
];

export interface ExportDialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description: string;
  method: ExportMethod;
  /** Everything but the format and the clock: the id, or the period. */
  params: Record<string, unknown>;
  /**
   * A moment the document is about. Its times are printed in this computer's
   * clock as it was then: the engine may run elsewhere, and a review of July
   * printed in December is about July.
   */
  at: number;
}

export function ExportDialog({
  open,
  onClose,
  title,
  description,
  method,
  params,
  at,
}: ExportDialogProps) {
  const [format, setFormat] = useState<Format>('markdown');
  const { printDocument, printFrame } = usePrintFrame();
  const rendered = useRendered(
    method,
    open ? { ...params, format, utc_offset_minutes: utcOffsetMinutes(at) } : null,
  );
  const about = FORMATS.find((entry) => entry.value === format)?.about ?? '';
  const document_ = rendered.data;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      description={description}
      size="lg"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Close
          </Button>
          {format === 'html' && (
            <Button
              variant="secondary"
              icon={Printer}
              disabled={!document_}
              onClick={() => {
                if (document_) printDocument(document_.content);
              }}
            >
              Print
            </Button>
          )}
          <Button
            variant="secondary"
            icon={Copy}
            disabled={!document_}
            onClick={async () => {
              if (!document_) return;
              if (await copyText(document_.content)) toast.success('Copied');
              else toast.error('This browser refused the clipboard');
            }}
          >
            Copy
          </Button>
          <Button
            variant="primary"
            icon={Download}
            disabled={!document_}
            onClick={() => {
              // Says what became of it: a download that could not be handed
              // to the browser is an error, not "Saved".
              if (document_) download(document_.filename, document_.content);
            }}
          >
            Download
          </Button>
        </>
      }
    >
      <div className={styles.body}>
        <Field label="Format" hint={about}>
          <Select
            value={format}
            options={FORMATS.map((entry) => ({ value: entry.value, label: entry.label }))}
            onChange={(event) => setFormat(event.target.value as Format)}
          />
        </Field>

        {rendered.isPending && (
          <div aria-busy="true">
            <Skeleton height={220} shape="block" />
          </div>
        )}
        {rendered.isError && <p className={styles.error}>{rendered.error.message}</p>}
        {document_ && (
          <>
            <p className={styles.file}>
              <span className="mono">{document_.filename}</span> ·{' '}
              {formatBytes(new Blob([document_.content]).size)} · {plural(document_.rows, 'data row')}
            </p>
            {format === 'html' ? (
              <iframe
                className={styles.frame}
                title={`${document_.title} (preview)`}
                sandbox=""
                srcDoc={document_.content}
              />
            ) : (
              <CodeBlock
                code={document_.content}
                title={document_.filename}
                maxHeight={340}
                copyable={false}
              />
            )}
          </>
        )}
        {printFrame}
      </div>
    </Dialog>
  );
}
