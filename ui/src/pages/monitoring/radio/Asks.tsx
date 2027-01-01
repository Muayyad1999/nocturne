/**
 * The questions behind the buttons of a link's page.
 *
 * Each one makes a change and opens it in Changes, where it is planned from
 * live reads and approved or thrown away. So a dialog here says what is asked
 * for and what it costs, and confirms nothing: the confirmation is the
 * approval of the plan, which shows the exact lines.
 */

import { useMemo, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { failedLine } from '@/api/errors';
import type {
  Channel,
  DrillProposeParams,
  GuardRemoveProposeParams,
  LedgerGuard,
  LinkDetail,
  Move,
  PrepareProposeParams,
  RetuneProposeParams,
  Survey,
  SurveyRequestParams,
} from '@/api/types/radio';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { TagInput } from '@/design/TagInput';
import { formatDuration } from '@/lib/format';
import { formatDateTime, formatRelative } from '@/lib/time';
import shared from '../Monitoring.module.css';
import { drillCautions, homeOf, listOf, moveCautions, waitForTheSlave, whyNotThere, type Names, type Side } from './can';
import { useAsk } from './data';
import styles from './Radio.module.css';
import { airText, channelInFull, channelOf, channelSpan, channelText, megahertz, sameChannel } from './words';

export type Asked =
  | { kind: 'survey' | 'drill'; side: Side }
  | { kind: 'prepare'; add?: number[] }
  /** Without a channel the person chooses one. */
  | { kind: 'move'; to: Channel | null }
  | { kind: 'remove'; side: Side; entry: LedgerGuard };

export interface AskProps {
  asked: Asked;
  detail: LinkDetail;
  names: Names;
  surveys: readonly Survey[] | undefined;
  moves: readonly Move[] | undefined;
  ledger: readonly LedgerGuard[] | undefined;
  /** Whether the link is a lab's, whose reverts run by the lab's own clock. */
  lab: boolean;
  onClose: () => void;
}

export function Ask({ asked, ...rest }: AskProps) {
  switch (asked.kind) {
    case 'survey':
      return <SurveyAsk side={asked.side} {...rest} />;
    case 'drill':
      return <DrillAsk side={asked.side} {...rest} />;
    case 'prepare':
      return <PrepareAsk add={asked.add} {...rest} />;
    case 'move':
      return <MoveAsk to={asked.to} {...rest} />;
    case 'remove':
      return <RemoveAsk side={asked.side} entry={asked.entry} {...rest} />;
  }
}

type Common = Omit<AskProps, 'asked'>;

function AskDialog({
  title,
  children,
  ready = true,
  pending,
  error,
  onAsk,
  onClose,
}: {
  title: string;
  children: ReactNode;
  ready?: boolean;
  pending: boolean;
  error: Error | null;
  onAsk: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog
      open
      onClose={onClose}
      title={title}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" loading={pending} disabled={!ready} onClick={onAsk}>
            Make the plan
          </Button>
        </>
      }
    >
      <div className={styles.stack}>
        {children}
        <p className={styles.quiet}>
          This makes a plan and opens it in Changes. Nothing is sent to a device until you approve that plan.
        </p>
        {error && (
          <p className={shared.error} role="alert">
            {failedLine('The change could not be made', error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function Cautions({ items }: { items: readonly string[] }) {
  if (items.length === 0) return null;
  return (
    <ul className={styles.list}>
      {items.map((item) => (
        <li key={item}>{item}</li>
      ))}
    </ul>
  );
}

// ------------------------------------------------------------------ a survey

function SurveyAsk({ side, detail, names, surveys, onClose }: Common & { side: Side }) {
  const ask = useAsk<SurveyRequestParams>('radio.survey.request');
  const end = side === 0 ? 'master' : 'slave';
  const list = listOf(detail.ends[side].radio);
  const measured = surveys?.find((survey) => survey.end === end && survey.outage_s != null);

  return (
    <AskDialog
      title={`Survey the channels around ${names[side]}?`}
      pending={ask.pending}
      error={ask.error}
      onAsk={() => ask.run({ link_id: detail.link.id, end })}
      onClose={onClose}
    >
      <p className={styles.text}>
        <strong>The link goes down while {names[side]} listens,</strong> and no revert can cut that short.{' '}
        {measured
          ? `The last survey of this end took the link down for ${formatDuration((measured.outage_s ?? 0) * 1000)} (${formatRelative(measured.started_at)}).`
          : 'How long has not been measured at this end. The plan says what is known about it.'}
      </p>
      <p className={styles.text}>
        {list && list.numbers.length > 0
          ? `It hears what is on ${list.numbers.join(', ')} MHz${
              list.opaque.length > 0 ? ` and on what its list calls ${airText(list.opaque.join(', '))}` : ''
            }, at the time it runs: a survey at night says nothing about the evening.`
          : 'It hears what is on the frequencies in this radio’s own list, at the time it runs: a survey at night says nothing about the evening.'}
      </p>
    </AskDialog>
  );
}

// ---------------------------------------------------------------- the revert

function DrillAsk({ side, detail, names, onClose }: Common & { side: Side }) {
  const ask = useAsk<DrillProposeParams>('radio.drill.propose');
  return (
    <AskDialog
      title={`Test the revert on ${names[side]}?`}
      pending={ask.pending}
      error={ask.error}
      onAsk={() => ask.run({ link_id: detail.link.id, end: side === 0 ? 'master' : 'slave' })}
      onClose={onClose}
    >
      <p className={styles.text}>
        Before Nocturne changes a radio it leaves the device an order to undo the change by itself. This test leaves
        such an order that changes nothing, waits for it to run, and checks that it ran on time.
      </p>
      <p className={styles.text}>
        <strong>The link may drop for a moment:</strong> setting a radio to the value it already has may restart it. The
        plan says whether this test includes that step.
      </p>
      <Cautions items={drillCautions(detail, side, names)} />
    </AskDialog>
  );
}

// ---------------------------------------------------------- the slave's list

/** A control frequency as a person types it; the planner decides whether the radio may use it. */
function wholeMegahertz(text: string): number | null {
  const value = Number(text);
  return Number.isInteger(value) && value >= 100 && value <= 100_000 ? value : null;
}

function PrepareAsk({ add, detail, names, onClose }: Common & { add?: readonly number[] }) {
  const ask = useAsk<PrepareProposeParams>('radio.prepare.propose');
  const [tags, setTags] = useState<string[]>(() => (add ?? []).map(String));
  const [, slave] = detail.ends;
  const list = listOf(slave.radio);
  const wanted = tags.map(Number);

  const suggested = useMemo(
    () => [...new Set(waitForTheSlave(detail).map((channel) => channel.control_mhz))].slice(0, 6),
    [detail],
  );
  const offered = suggested.filter((frequency) => !wanted.includes(frequency));
  const width = channelOf(detail.ends[0].radio)?.width_mhz;

  return (
    <AskDialog
      title={`Add frequencies to the list of ${names[1]}?`}
      ready={wanted.length > 0}
      pending={ask.pending}
      error={ask.error}
      onAsk={() => ask.run({ link_id: detail.link.id, add: wanted })}
      onClose={onClose}
    >
      <p className={styles.text}>
        {list
          ? `${names[1]} looks for its master on ${[
              ...list.numbers.map((frequency) => `${frequency}`),
              ...list.opaque.map((entry) => `“${airText(entry)}”`),
            ].join(', ') || 'nothing'}${list.numbers.length > 0 ? ' (MHz)' : ''}.`
          : `The list of ${names[1]} was not read.`}
      </p>
      <Field
        label="Control frequencies to add, in MHz"
        hint="The frequency the radio is configured with, not the centre of a wide channel. Press Enter after each."
        required
      >
        <TagInput
          mono
          value={tags}
          onChange={setTags}
          placeholder="5785"
          validate={(tag) => {
            const frequency = wholeMegahertz(tag);
            if (frequency === null) return `${tag} is not a frequency in whole MHz.`;
            if (list?.numbers.includes(frequency)) return `${frequency} is on the list already.`;
            return null;
          }}
        />
      </Field>
      {offered.length > 0 && (
        <div className={styles.row}>
          <span className={styles.quiet}>From the latest evaluation:</span>
          {offered.map((frequency) => (
            <Button key={frequency} size="sm" onClick={() => setTags([...tags, String(frequency)])}>
              Add {megahertz(frequency)}
            </Button>
          ))}
        </div>
      )}
      {width != null && width > 20 && (
        <p className={styles.text}>
          The link is {megahertz(width)} wide, so the plan adds the other parts of each channel as well: a survey covers
          only what the slave’s list walks.
        </p>
      )}
      <p className={styles.text}>
        <strong>Nocturne adds to this list and never removes from it.</strong> Every entry makes each later
        reconnection a little slower, for good: what is added here is taken out by hand or not at all.
      </p>
    </AskDialog>
  );
}

// -------------------------------------------------------------------- a move

function MoveAsk({ to, detail, names, moves, ledger, onClose }: Common & { to: Channel | null }) {
  const ask = useAsk<RetuneProposeParams>('radio.retune.propose');
  const [text, setText] = useState('');
  const present = channelOf(detail.ends[0].radio);
  const home = homeOf(moves);

  const frequency = text.trim() ? wholeMegahertz(text.trim()) : null;
  const chosen =
    to ?? (present && frequency !== null ? { ...present, control_mhz: frequency } : null);
  const refused =
    chosen === null
      ? text.trim()
        ? 'A frequency in whole MHz, such as 5785.'
        : null
      : whyNotThere(detail, names, chosen, home, ledger);

  const walked = listOf(detail.ends[1].radio)?.numbers ?? [];
  // A return needs nothing of the slave's list, so the list need not have it, and is not said to.
  const beside = home !== null && !walked.includes(home.control_mhz);
  const picks = present
    ? [...new Set([...(home ? [home.control_mhz] : []), ...walked])]
        .filter((mhz) => mhz !== present.control_mhz)
        .slice(0, 8)
    : [];
  const evaluation = detail.evaluation;
  const old = evaluation && Date.now() - evaluation.at > 24 * 3_600_000;

  return (
    <AskDialog
      title={to ? `Move to ${channelText(to)}?` : `Move ${names[0]} to another channel?`}
      ready={chosen !== null && refused === null}
      pending={ask.pending}
      error={ask.error}
      onAsk={() => chosen && ask.run({ link_id: detail.link.id, to: chosen })}
      onClose={onClose}
    >
      {to === null && present && (
        <>
          <Field
            label="Control frequency, in MHz"
            hint={
              chosen
                ? `${channelInFull(chosen)}, from ${channelSpan(chosen)}. The width stays ${present.width_mhz} MHz.`
                : `The link is on ${channelInFull(present)}. A move keeps its width.`
            }
            error={refused ?? undefined}
            required
          >
            <Input
              mono
              trailing="MHz"
              value={text}
              onChange={(event) => setText(event.target.value)}
              inputMode="numeric"
              autoComplete="off"
              data-autofocus
            />
          </Field>
          {picks.length > 0 && (
            <div className={styles.row}>
              <span className={styles.quiet}>{beside ? `Left last, or on the list of ${names[1]}:` : `${names[1]} looks on:`}</span>
              {picks.map((mhz) => (
                <Button key={mhz} size="sm" onClick={() => setText(String(mhz))}>
                  {mhz}
                  {home?.control_mhz === mhz ? ' (left last)' : ''}
                </Button>
              ))}
            </div>
          )}
        </>
      )}
      {to !== null && (
        <p className={styles.text}>
          {names[0]} moves{present ? ` from ${channelInFull(present)}` : ''} to {channelInFull(to)}: {channelSpan(to)}.
        </p>
      )}
      {to !== null && refused && (
        <p className={shared.error} role="alert">
          {refused}
        </p>
      )}
      <p className={styles.text}>
        <strong>The link is down until {names[1]} finds the new channel.</strong> If it does not come back in time, the
        master returns to {present ? channelText(present) : 'the present channel'} by itself. The plan says how long
        that can take.
      </p>
      <Cautions items={moveCautions(detail, names, chosen, home, ledger)} />
      {to !== null && old && sameChannel(to, evaluation.best) && (
        <p className={styles.quiet}>
          The recommendation is from {formatDateTime(evaluation.at)}. It is worked out again before the plan is made.
        </p>
      )}
      {to === null && (
        <p className={styles.quiet}>
          No survey is needed for a channel of your own choosing. The plan is refused where the radio’s own list does
          not allow the whole channel, or does not say that it is free of radar.
        </p>
      )}
    </AskDialog>
  );
}

// ------------------------------------------------------------- a leftover one

function RemoveAsk({ side, entry, detail, names, lab, onClose }: Common & { side: Side; entry: LedgerGuard }) {
  const ask = useAsk<GuardRemoveProposeParams>('radio.guard.remove.propose');
  // The device that is there now: the entry may name one that was deleted and added again.
  const device_id = detail.ends[side].end.device_id ?? entry.device_id;
  return (
    <AskDialog
      title={`Remove the leftover revert on ${names[side]}?`}
      pending={ask.pending}
      error={ask.error}
      onAsk={() => ask.run({ device_id, name: entry.name })}
      onClose={onClose}
    >
      <p className={styles.text}>
        <Link className={shared.deviceLink} to={`/changes/${encodeURIComponent(entry.change_id)}`}>
          A change
        </Link>{' '}
        armed it{' '}
        {lab
          ? `to run ${formatDuration(entry.due_at - entry.armed_at)} later by the lab’s own clock`
          : `on ${formatDateTime(entry.armed_at)}, to run at ${formatDateTime(entry.due_at)}`}
        , and nothing has shown it gone since. If it runs,{' '}
        {entry.restores.length === 0
          ? 'it changes nothing on the radio.'
          : `it sets ${entry.restores.map(({ property, value }) => `${property} to ${airText(value)}`).join(' and ')}.`}
      </p>
      <p className={styles.text}>
        <strong>Removing it cannot be undone.</strong> It is one line, sent as soon as you approve the plan. Until it is
        gone, nothing else is planned for this link.
      </p>
    </AskDialog>
  );
}
