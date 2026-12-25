/**
 * Billing a period.
 *
 * `isp.invoice.run` previews unless it is explicitly told `dry_run: false`,
 * and the preview writes nothing at all — every row comes back with
 * `invoice_id: null`. That is the whole shape of this dialog: it can only
 * preview until there is a preview to act on, and the preview is labelled as
 * one in a block that cannot be mistaken for an outcome. Issuing is a second,
 * separate act with a typed confirmation, because an issued invoice is frozen
 * for good: a wrong one is voided with a reason and reissued, which is a
 * trail, not an undo. It can be asked for with the run, or for the drafts the
 * run has made, once somebody has read them ({@link IssueDraftsDialog}).
 *
 * Two things the preview shows that a total would hide:
 *
 * * **what it comes to, per currency** — customers billed in dinars and
 *   customers billed in dollars are two figures, and the run does not add
 *   them;
 * * **everybody who had a plan in the period and is not billed, by name and
 *   why.** Somebody who left on the 20th is billed to the 20th like anybody
 *   else; a suspended account is left out until it is ticked here, with what
 *   its bill would be beside the tick; a plan sold by the quarter or the year
 *   is billed for a period of its own, which can be drafted from its row.
 *   `invoices + skipped` is how many were looked at, always.
 *
 * The period is a month of the **business's** calendar and it is sent by
 * name (`month: "2026-10"`): the engine knows where the business's midnight
 * is and resolves it, so two operators in two time zones bill the same
 * instants, and a plan that starts on the 1st is not caught by the month
 * before. The dates shown are what the engine answered with, in the calendar
 * it says it read them in.
 */

import { Play, Send } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { RunResult, RunRow, RunSkip, Skipped } from '@/api/types/isp';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm, Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Select } from '@/design/Select';
import { toast } from '@/design/Toast';
import { formatCount, plural } from '@/lib/format';
import {
  chargeText,
  draftsOfRun,
  invoiceName,
  runCountsText,
  runHasWork,
  runOutcome,
  skipsInOrder,
  stretchText,
} from './billing-rows';
import { monthWindow, offsetName, periodText, recentMonths } from './calendar';
import { sentence } from './closing';
import { useCalendar, usePreviewRun, useRunBilling } from './data';
import { DraftDialog, type DraftStart } from './DraftDialog';
import { Amount, Figures, Words } from './Figures';
import { IssueDraftsDialog } from './IssueDraftsDialog';
import { formatMoney, totalsLine } from './money';
import { STATE_WORDS } from './records';
import styles from './isp.module.css';

export interface RunDialogProps {
  open: boolean;
  onClose: () => void;
  onOpenInvoice: (id: string) => void;
}

/** A dialog of its own each time it opens: nobody ticked, and no old preview. */
export function RunDialog({ open, ...rest }: RunDialogProps) {
  return open ? <Run {...rest} /> : null;
}

function Run({ onClose, onOpenInvoice }: Omit<RunDialogProps, 'open'>) {
  const calendar = useCalendar();
  const months = useMemo(() => recentMonths(Date.now(), calendar), [calendar]);
  // Last month by default: the one that has just ended is the one to bill.
  const [chosen, setMonth] = useState('');
  const month = chosen !== '' ? chosen : (months[1]?.value ?? months[0]?.value ?? '');
  /** The suspended accounts somebody ticked, for this month's bill only. */
  const [ticked, setTicked] = useState<readonly string[]>([]);
  const [result, setResult] = useState<RunResult | null>(null);
  const [drafting, setDrafting] = useState<{ customerId: string; start: DraftStart } | null>(null);
  const [issuing, setIssuing] = useState<readonly string[]>([]);

  const preview = usePreviewRun();
  const run = useRunBilling();

  // Only to say which days the month is: what is sent is the month's name.
  const window = monthWindow(month, calendar);
  const outcome = result ? runOutcome(result) : null;
  const error = preview.error ?? run.error;
  const drafts = result ? draftsOfRun(result) : [];

  const askPreview = (suspended: readonly string[]) => {
    if (month === '') return;
    run.reset();
    preview.mutate(
      { month, dry_run: true, suspended_ids: [...suspended] },
      { onSuccess: setResult },
    );
  };

  /** A tick changes what the run comes to, so the run is worked out again. */
  const tick = (id: string, on: boolean) => {
    const next = on ? [...ticked, id] : ticked.filter((known) => known !== id);
    setTicked(next);
    askPreview(next);
  };

  const write = (issue: boolean) => {
    if (month === '') return;
    void (async () => {
      const totals = result ? totalsLine(result.totals) : '';
      const ok = await confirm(
        issue
          ? {
              title: `Issue ${plural(result?.invoices.length ?? 0, 'invoice')}?`,
              description: `Each one is given its number and frozen: nothing recalculates an issued invoice. A wrong one is voided with a reason and reissued, which stays in the trail. This run comes to ${totals}.`,
              confirmLabel: 'Issue them',
              confirmText: 'issue',
            }
          : {
              title: `Create ${plural(result?.invoices.length ?? 0, 'draft')}?`,
              description: `Drafts can still be changed and are not issued to anybody. This run comes to ${totals}.`,
              confirmLabel: 'Create the drafts',
            },
      );
      if (!ok) return;
      run.mutate(
        { month, dry_run: false, issue, suspended_ids: [...ticked] },
        {
          onSuccess: (written) => {
            setResult(written);
            toast.success(runOutcome(written).headline, { description: sentence(written.note) });
          },
        },
      );
    })();
  };

  const openInvoice = (id: string) => {
    onClose();
    onOpenInvoice(id);
  };
  const draft = (customerId: string, stretch: { first_day: string; last_day: string }, plan?: string) =>
    setDrafting({
      customerId,
      start: {
        firstDay: stretch.first_day,
        lastDay: stretch.last_day,
        ...(plan === undefined ? {} : { plan }),
      },
    });
  const rowTools: RowTools = {
    ticked,
    busy: preview.isPending || run.isPending,
    onTick: tick,
    onDraft: draft,
    onOpenInvoice: openInvoice,
    onLeave: onClose,
  };
  const written = outcome !== null && !outcome.preview;

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title="Bill a period"
      description="One invoice per customer, out of what their subscriptions say they agreed to — not out of today's tariffs. Whoever had a plan in the period is named, billed or not. It previews first, and nothing is written until you say so."
      footer={
        <>
          <Button onClick={onClose}>Close</Button>
          <Button
            icon={Play}
            loading={preview.isPending}
            disabled={month === ''}
            onClick={() => askPreview(ticked)}
          >
            {result === null ? 'Preview' : 'Preview again'}
          </Button>
          {written ? (
            drafts.length > 0 && (
              <Button variant="primary" icon={Send} autoFocus onClick={() => setIssuing(drafts)}>
                Issue {drafts.length === 1 ? 'this draft' : `these ${formatCount(drafts.length)} drafts`}…
              </Button>
            )
          ) : (
            <>
              <Button
                loading={run.isPending && !run.variables?.issue}
                disabled={!runHasWork(result) || preview.isPending}
                onClick={() => write(false)}
              >
                Create drafts
              </Button>
              <Button
                variant="primary"
                loading={run.isPending && run.variables?.issue === true}
                disabled={!runHasWork(result) || preview.isPending}
                onClick={() => write(true)}
              >
                Create and issue
              </Button>
            </>
          )}
        </>
      }
    >
      <div className={styles.form}>
        <Field
          label="Period"
          hint={
            window && calendar !== null
              ? `${periodText(window.start, window.end, calendar)}, days of the business’s calendar (${offsetName(calendar)}). A plan that began or ended in it is charged for its days; one sold by the quarter or the year is billed for a period of its own.`
              : 'A month of the business’s calendar.'
          }
        >
          <Select
            value={month}
            onChange={(event) => {
              setMonth(event.target.value);
              setTicked([]);
              setResult(null);
              preview.reset();
              run.reset();
            }}
            options={months}
          />
        </Field>

        {error && <p className={styles.error}>{error.message}</p>}

        {result && outcome && (
          <div className={outcome.preview ? styles.preview : styles.written} role="status">
            <p className={styles.previewTitle}>{outcome.headline}</p>
            <p className={styles.note}>{sentence(outcome.note)}</p>
            <div className={styles.inlineGroup}>
              <span className={styles.statLabel}>Comes to</span>
              <Figures totals={outcome.totals} layout="inline" empty="nothing at all" />
            </div>
            <p className={styles.quiet}>
              {outcome.period} in {offsetName(result.utc_offset_minutes)}. {runCountsText(outcome)}
            </p>
            {outcome.warnings.map((warning) => (
              <p key={warning} className={styles.warning}>
                {warning}
              </p>
            ))}
          </div>
        )}

        {result && result.invoices.length > 0 && (
          <div className={styles.scroll}>
            <table className={styles.lines}>
              <thead>
                <tr>
                  <th>Customer</th>
                  <th>What it charges</th>
                  <th>Total</th>
                </tr>
              </thead>
              <tbody>
                {result.invoices.map((row) => (
                  <Billed key={row.customer_id} row={row} preview={result.dry_run} tools={rowTools} />
                ))}
              </tbody>
            </table>
          </div>
        )}

        {result && result.skipped.length > 0 && (
          <div>
            <p className={styles.note}>
              Left out of this run. These are not zeroes — nothing was billed for them, and each
              says why:
            </p>
            <div className={styles.scroll}>
              <table className={`${styles.lines} ${styles.reasons}`}>
                <tbody>
                  {skipsInOrder(result.skipped).map((skip) => (
                    <LeftOut
                      key={skip.customer_id}
                      skip={skip}
                      preview={result.dry_run}
                      tools={rowTools}
                    />
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {result === null && (
          <p className={styles.quiet}>
            <Words>nothing has been asked for yet — a preview reads the ledger and writes nothing</Words>
          </p>
        )}
      </div>

      <DraftDialog
        open={drafting !== null}
        customerId={drafting?.customerId ?? null}
        start={drafting?.start}
        onClose={() => setDrafting(null)}
        onOpenInvoice={openInvoice}
      />
      <IssueDraftsDialog
        open={issuing.length > 0}
        ids={issuing}
        onClose={() => setIssuing([])}
        onOpenInvoice={openInvoice}
      />
    </Dialog>
  );
}

/** What a row of the run can do. */
interface RowTools {
  ticked: readonly string[];
  busy: boolean;
  onTick: (customerId: string, on: boolean) => void;
  onDraft: (
    customerId: string,
    stretch: { first_day: string; last_day: string },
    plan?: string,
  ) => void;
  onOpenInvoice: (id: string) => void;
  /** Closes the dialog, for a link that leads out of it. */
  onLeave: () => void;
}

function CustomerName({ id, name, onLeave }: { id: string; name: string; onLeave: () => void }) {
  return (
    <Link className={styles.lineDescription} to={`/isp/customer/${id}`} onClick={onLeave}>
      {name}
    </Link>
  );
}

function Billed({ row, preview, tools }: { row: RunRow; preview: boolean; tools: RowTools }) {
  const { invoice_id: invoice, customer_id: customer } = row;
  return (
    <tr>
      <td>
        <CustomerName id={customer} name={row.customer_name} onLeave={tools.onLeave} />
        {row.state !== 'active' && (
          <Badge tone={STATE_WORDS[row.state].tone} variant="outline">
            {STATE_WORDS[row.state].label}
          </Badge>
        )}
        {invoice !== null && (
          <span className={styles.lineSubtitle}>
            <button
              type="button"
              className={styles.rowLink}
              onClick={() => tools.onOpenInvoice(invoice)}
            >
              {row.number === null ? 'a draft' : `invoice ${invoiceName(row)}`}
            </button>
          </span>
        )}
        {row.not_issued !== null && (
          <span className={styles.lineSubtitle}>
            still a draft, not issued: {row.not_issued}
          </span>
        )}
        {preview && tools.ticked.includes(customer) && (
          <Checkbox
            checked
            disabled={tools.busy}
            onChange={() => tools.onTick(customer, false)}
          >
            Bill them although they are suspended
          </Checkbox>
        )}
      </td>
      <td>
        {row.charges.map((charge, index) => (
          <span key={index} className={styles.lineSubtitle}>
            {chargeText(charge)}
            {row.lines > 1 && ` — ${formatMoney(charge.amount)}`}
          </span>
        ))}
        <NotCharged customerId={customer} skipped={row.skipped_subscriptions} tools={tools} />
        {row.earlier && (
          <span className={styles.lineSubtitle}>
            {stretchText(row.earlier)} is on no bill either.{' '}
            <button
              type="button"
              className={styles.linkButton}
              onClick={() => row.earlier && tools.onDraft(customer, row.earlier)}
            >
              Draft it…
            </button>
          </span>
        )}
        {row.warnings.map((warning) => (
          <span key={warning} className={styles.lineSubtitle}>
            {sentence(warning)}
          </span>
        ))}
      </td>
      <td>
        <Amount money={row.total} />
      </td>
    </tr>
  );
}

function LeftOut({ skip, preview, tools }: { skip: RunSkip; preview: boolean; tools: RowTools }) {
  const { invoice_id: invoice, customer_id: customer } = skip;
  return (
    <tr>
      <td>
        <CustomerName id={customer} name={skip.customer_name} onLeave={tools.onLeave} />
        <span className={styles.lineSubtitle}>{sentence(skip.reason)}</span>
        {preview && skip.code === 'suspended' && skip.would_be && (
          <Checkbox
            checked={tools.ticked.includes(customer)}
            disabled={tools.busy}
            onChange={(event) => tools.onTick(customer, event.target.checked)}
          >
            Bill them all the same: {formatMoney(skip.would_be)}
          </Checkbox>
        )}
        {invoice !== null && (
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => tools.onOpenInvoice(invoice)}
          >
            Open {skip.number === null ? 'the draft' : invoiceName(skip)}
          </button>
        )}
        <NotCharged customerId={customer} skipped={skip.skipped_subscriptions} tools={tools} />
      </td>
    </tr>
  );
}

/** The plans of a customer the run did not charge, each with the way to do it. */
function NotCharged({
  customerId,
  skipped,
  tools,
}: {
  customerId: string;
  skipped: readonly Skipped[];
  tools: RowTools;
}) {
  return skipped.map((plan) => {
    const { own_period: own, on } = plan;
    return (
      <span key={plan.subscription_id} className={styles.lineSubtitle}>
        {plan.tariff_name} was not charged: {plan.reason}{' '}
        {own ? (
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => tools.onDraft(customerId, own, plan.subscription_id)}
          >
            Draft {stretchText(own)}…
          </button>
        ) : on ? (
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => tools.onOpenInvoice(on.id)}
          >
            Open {on.number === null ? 'the draft' : invoiceName(on)}
          </button>
        ) : null}
      </span>
    );
  });
}
