/**
 * Issuing several drafts in one go.
 *
 * A run leaves its drafts to be read, and then each of them had to be opened,
 * issued and closed: nine customers, nine times. Here they are one list, with
 * what they come to per currency — read by the engine in a dry run, so what
 * is on screen is what would be issued and nothing here adds anything up.
 *
 * * **A tick each**, all of them ticked: whoever wants to look at one again
 *   takes it out of this round and leaves it a draft.
 * * **What cannot be issued is in the list with its reason**, and stops none
 *   of the others.
 * * **The word is typed**, as it is for a run that issues at once: an issued
 *   invoice is frozen for good, and thirty of them are thirty documents a
 *   wrong press would have to void one by one.
 *
 * One due date can be given for all of them. It is a day of each invoice's
 * own calendar to the engine, so it is sent as the middle of that day: two
 * calendars never disagree about the day at noon.
 */

import { Send } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { IssueResult } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm, Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { formatCount, plural } from '@/lib/format';
import { named } from './bidi';
import { invoicePeriod, issueHeadline } from './billing-rows';
import { DAY_MS, dayStart, dayText } from './calendar';
import { sentence } from './closing';
import { useCalendar, useIssueInvoices, useIssuePreview } from './data';
import { Amount, Dated, Figures } from './Figures';
import { totalsLine } from './money';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface IssueDraftsDialogProps {
  open: boolean;
  /** The drafts to look at, all of them ticked to begin with. */
  ids: readonly string[];
  onClose: () => void;
  onOpenInvoice: (id: string) => void;
  /** What was issued, for a screen behind this one that names the drafts. */
  onIssued?: (result: IssueResult) => void;
}

/** A dialog of its own each time it opens: every draft ticked, and no old answer. */
export function IssueDraftsDialog({ open, ids, ...rest }: IssueDraftsDialogProps) {
  // The list the button counted is kept while the dialog is open: the drafts
  // behind it are read again as soon as one of them is issued.
  return open && ids.length > 0 ? <IssueDrafts ids={ids} {...rest} /> : null;
}

function IssueDrafts({
  ids: given,
  onClose,
  onOpenInvoice,
  onIssued,
}: Omit<IssueDraftsDialogProps, 'open'>) {
  const [ids] = useState(given);
  const [left, setLeft] = useState<ReadonlySet<string>>(new Set());
  const [due, setDue] = useState('');
  const [issued, setIssued] = useState<IssueResult | null>(null);
  const calendar = useCalendar();
  const issue = useIssueInvoices();

  const dueStart = dayStart(due, calendar);
  const dueAt = dueStart === null ? null : dueStart + DAY_MS / 2;
  const dueUnread = due.trim() !== '' && dueAt === null;
  const params = useMemo(
    () => (dueUnread ? null : { ids: [...ids], ...(dueAt === null ? {} : { due_at: dueAt }) }),
    [ids, dueAt, dueUnread],
  );
  // Every draft is asked about once, ticked or not: a tick is a choice made
  // here, and changes what is sent and not what could be issued.
  const preview = useIssuePreview(params, !issue.isPending && issued === null);
  const rows = preview.data?.invoices ?? [];
  const refused = preview.data?.not_issued ?? [];
  const ticked = rows.filter((row) => !left.has(row.invoice_id));
  // The sums are the engine's as long as nothing is taken out of them.
  const chosen = useIssuePreview(
    params === null || ticked.length === rows.length || ticked.length === 0
      ? null
      : { ...params, ids: ticked.map((row) => row.invoice_id) },
    !issue.isPending && issued === null,
  );
  const totals =
    ticked.length === rows.length ? preview.data?.totals : ticked.length === 0 ? [] : chosen.data?.totals;

  const tick = (id: string, on: boolean) => {
    const next = new Set(left);
    if (on) next.delete(id);
    else next.add(id);
    setLeft(next);
  };

  const submit = () => {
    if (params === null || !totals) return;
    void (async () => {
      const ok = await confirm({
        title: `Issue ${plural(ticked.length, 'invoice')}?`,
        description: `Each one is given its number and frozen: nothing recalculates an issued invoice. A wrong one is voided with a reason and reissued, which stays in the trail. Together they come to ${totalsLine(totals)}.`,
        confirmLabel: 'Issue them',
        confirmText: 'issue',
      });
      if (ok) send();
    })();
  };

  const send = (dateConfirmed = false) =>
    issue.mutate(
      {
        ...params,
        ids: ticked.map((row) => row.invoice_id),
        dry_run: false,
        ...(dateConfirmed ? { date_confirmed: true } : {}),
      },
      {
        onSuccess: (result) => {
          setIssued(result);
          onIssued?.(result);
          toast.success(issueHeadline(result), { description: sentence(result.note) });
        },
      },
    );

  const openInvoice = (id: string) => {
    onClose();
    onOpenInvoice(id);
  };

  if (issued) {
    return (
      <Dialog
        open
        onClose={onClose}
        size="lg"
        title={issueHeadline(issued)}
        description={sentence(issued.note)}
        footer={
          <Button autoFocus onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className={styles.form}>
          <div className={styles.written}>
            <div className={styles.inlineGroup}>
              <span className={styles.statLabel}>Comes to</span>
              <Figures totals={issued.totals} layout="inline" empty="nothing at all" />
            </div>
          </div>
          <Warnings warnings={issued.warnings} />
          <NotIssued result={issued} onOpenInvoice={openInvoice} />
          {issued.invoices.length > 0 && (
            <div className={styles.scroll}>
              <table className={styles.lines}>
                <thead>
                  <tr>
                    <th>Invoice</th>
                    <th>Customer</th>
                    <th>Total</th>
                  </tr>
                </thead>
                <tbody>
                  {issued.invoices.map((row) => (
                    <tr key={row.invoice_id}>
                      <td>
                        <button
                          type="button"
                          className={styles.rowLink}
                          onClick={() => openInvoice(row.invoice_id)}
                        >
                          <span className={styles.amount}>{row.number}</span>
                        </button>
                      </td>
                      <td>
                        {row.customer_name}
                        <span className={styles.lineSubtitle}>
                          <Dated>{`due ${dayText(row.due_at, row.utc_offset_minutes)}`}</Dated>
                        </span>
                      </td>
                      <td>
                        <Amount money={row.total} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title={ids.length === 1 ? 'Issue this draft' : `Issue these ${formatCount(ids.length)} drafts`}
      description="Each is given its number and frozen, one after the other. One that cannot be issued stays a draft, says why, and stops none of the others."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={Send}
            loading={issue.isPending}
            disabled={ticked.length === 0 || !totals || preview.isFetching}
            onClick={submit}
          >
            Issue {formatCount(ticked.length)}…
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={issue.error} onDateRight={() => send(true)} pending={issue.isPending} />
        <Refused error={chosen.error} />

        <Field
          label="Due date"
          error={dueUnread ? 'That is not a date.' : undefined}
          hint="The same for all of them. Leave it empty for your payment terms (ISP → Settings)."
        >
          <Input type="date" value={due} onChange={(event) => setDue(event.target.value)} />
        </Field>

        {preview.isError ? (
          <ErrorState
            size="compact"
            title="These drafts cannot be issued like this"
            error={preview.error}
            onRetry={() => void preview.refetch()}
          />
        ) : !preview.data ? (
          <Skeleton shape="block" height={220} />
        ) : (
          <>
            <div className={styles.preview} role="status">
              <p className={styles.previewTitle}>{issueHeadline(preview.data)}</p>
              <div className={styles.inlineGroup}>
                <span className={styles.statLabel}>
                  {formatCount(ticked.length)} ticked, together
                </span>
                {totals ? (
                  <Figures totals={totals} layout="inline" empty="nothing is ticked" />
                ) : (
                  <Skeleton width={120} />
                )}
              </div>
            </div>
            <Warnings warnings={preview.data.warnings} />
            <NotIssued result={preview.data} onOpenInvoice={openInvoice} />
            {rows.length > 0 && (
              <div className={styles.scroll}>
                <table className={styles.lines}>
                  <thead>
                    <tr>
                      <th>
                        <Checkbox
                          aria-label="All of them"
                          checked={ticked.length === rows.length}
                          indeterminate={ticked.length > 0 && ticked.length < rows.length}
                          onChange={(event) =>
                            setLeft(
                              event.target.checked
                                ? new Set()
                                : new Set(rows.map((row) => row.invoice_id)),
                            )
                          }
                        />
                      </th>
                      <th>Customer</th>
                      <th>Total</th>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((row) => (
                      <tr key={row.invoice_id}>
                        <td>
                          <Checkbox
                            aria-label={`Issue the draft for ${row.customer_name}`}
                            checked={!left.has(row.invoice_id)}
                            onChange={(event) => tick(row.invoice_id, event.target.checked)}
                          />
                        </td>
                        <td>
                          <button
                            type="button"
                            className={styles.rowLink}
                            onClick={() => openInvoice(row.invoice_id)}
                          >
                            {row.customer_name}
                          </button>
                          {/* Under the name, not beside it: on a phone a
                              column of dates pushed the sums out of sight. */}
                          <span className={styles.lineSubtitle}>
                            <Dated>{invoicePeriod(row)}</Dated>
                          </span>
                        </td>
                        <td>
                          <Amount money={row.total} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {refused.length === 0 && rows.length === 0 && (
              <p className={styles.note}>There is nothing here to issue.</p>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

function Warnings({ warnings }: { warnings: readonly string[] }) {
  return warnings.map((warning) => (
    <p key={warning} className={styles.warning}>
      {sentence(warning)}
    </p>
  ));
}

/** The drafts that stay drafts, each with the reason and the way to it. */
function NotIssued({
  result,
  onOpenInvoice,
}: {
  result: IssueResult;
  onOpenInvoice: (id: string) => void;
}) {
  if (result.not_issued.length === 0) return null;
  const one = result.not_issued.length === 1;
  return (
    <div className={styles.warning}>
      <p className={styles.note}>
        {plural(result.not_issued.length, 'draft')}{' '}
        {result.dry_run
          ? `cannot be issued as ${one ? 'it stands' : 'they stand'}:`
          : `${one ? 'was' : 'were'} not issued:`}
      </p>
      <ul className={styles.list}>
        {result.not_issued.map((row) => (
          <li key={row.invoice_id}>
            <button
              type="button"
              className={styles.linkButton}
              onClick={() => onOpenInvoice(row.invoice_id)}
            >
              {row.number ?? named(row.customer_name)}
            </button>
            : <Dated>{sentence(row.reason)}</Dated>
          </li>
        ))}
      </ul>
    </div>
  );
}
