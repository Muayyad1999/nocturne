/**
 * One radio link: its two ends side by side, what is recommended and on what
 * grounds, what has been shown to work on it, what it has been doing, and
 * where it has been.
 *
 * Nothing on this page changes a radio. What can be asked for from here is a
 * plan, which is read and approved in Changes.
 */

import { useQueryClient } from '@tanstack/react-query';
import { ArrowLeft, Ellipsis, SlidersHorizontal, Trash } from 'lucide-react';
import { useState } from 'react';
import { invalidateMethods, useEvent, useHasMethod, useRpcMutation } from '@/api/hooks';
import type { MonitorRadioUpdatedEvent } from '@/api/types/monitor';
import type { LinkDetail, LinkSaveParams, RadioLink } from '@/api/types/radio';
import { Page } from '@/app/Page';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { Toolbar } from '@/design/Toolbar';
import { formatDateTime } from '@/lib/time';
import shared from '../Monitoring.module.css';
import { Ask, type Asked } from './Asks';
import type { Names } from './can';
import { nothingReads } from './coverage';
import {
  useDeviceNames,
  useLedger,
  useMoves,
  usePlansChanges,
  useRadioLink,
  useRadioSettings,
  useRadioStatus,
  useReadAgain,
  useTypesReadRadios,
  useSurveys,
} from './data';
import { EndCard } from './EndCard';
import { EvidencePanel } from './Evidence';
import { HistoryPanel } from './History';
import { Ladder } from './Ladder';
import { LinkCharts } from './LinkCharts';
import { LinkSettings } from './LinkSettings';
import { HeldBy, Notices, NotRead, ReadButton, Unverified } from './parts';
import styles from './Radio.module.css';
import { RecommendationPanel } from './Recommendation';
import { airText, CONTROL, endName, NEITHER_READ, ONE_SIDED, sentence, STATE, stateDetail } from './words';

export interface RadioLinkPageProps {
  id: string;
  onBack: () => void;
}

export function RadioLinkPage({ id, onBack }: RadioLinkPageProps) {
  const link = useRadioLink(id);
  // Held here because the news that a link was deleted can be faster than the
  // answer to whoever deleted it, and takes everything below away, with what
  // was still to be done there.
  const remove = useRpcMutation<unknown, { id: string }>('radio.link.delete', {
    invalidates: ['radio.links', 'radio.status'],
    errorToast: 'The link was not deleted',
  });
  const leaving = remove.variables?.id === id && (remove.isPending || remove.isSuccess);

  // Deleted while the page was open: what was read before is of nothing now.
  const gone = link.error?.code === 'not_found' && !leaving;
  if (!link.data || gone) {
    return (
      <Page>
        <Toolbar>
          <Button size="sm" icon={ArrowLeft} onClick={onBack}>
            Back
          </Button>
        </Toolbar>
        {gone ? (
          <EmptyState
            icon={Trash}
            title="This link is no longer there"
            description="It was deleted, or it was never in this inventory."
            action={
              <Button variant="primary" onClick={onBack}>
                Show every link
              </Button>
            }
          />
        ) : link.error ? (
          <ErrorState title="This link could not be read" error={link.error} onRetry={() => void link.refetch()} />
        ) : (
          <>
            <Skeleton shape="block" height={32} width={360} />
            <Skeleton shape="block" height={280} />
            <Skeleton shape="block" height={160} />
          </>
        )}
      </Page>
    );
  }

  return (
    <LinkView
      detail={link.data}
      stale={link.error && !leaving ? { message: link.error.message, at: link.dataUpdatedAt } : null}
      leaving={leaving}
      onBack={onBack}
      onDelete={() => remove.mutate({ id }, { onSuccess: onBack })}
    />
  );
}

function LinkView({
  detail,
  stale,
  leaving,
  onBack,
  onDelete,
}: {
  detail: LinkDetail;
  /** The latest read of the page itself failed: what is shown is from `at`. */
  stale: { message: string; at: number } | null;
  /** The link is being deleted from here. */
  leaving: boolean;
  onBack: () => void;
  onDelete: () => void;
}) {
  const { link } = detail;
  const queryClient = useQueryClient();
  const [asked, setAsked] = useState<Asked | null>(null);
  const [editing, setEditing] = useState(false);
  const { devices, names: inventory } = useDeviceNames();
  const status = useRadioStatus();
  const settings = useRadioSettings();
  const surveys = useSurveys(link.id);
  const moves = useMoves(link.id);
  const ledger = useLedger();
  const readAgain = useReadAgain();
  const canRead = useHasMethod('radio.links.refresh') === true;
  const canSave = useHasMethod('radio.link.save') === true;
  const canDelete = useHasMethod('radio.link.delete') === true;
  const plans = usePlansChanges();
  const types = useTypesReadRadios();
  const neitherRead = detail.ends.every(({ read_at, peers_read_at }) => read_at == null && peers_read_at == null);

  const names: Names = [endName(link.ends[0], inventory), endName(link.ends[1], inventory)];
  const ours = link.ends.map((end) => end.device_id).filter((device) => device != null);
  const lab = (devices ?? []).some((device) => ours.includes(device.id) && device.lab);
  const unverified = detail.ends.some((end) => end.unverified);
  const state = STATE[link.state];

  // The charts and the week are the monitor's series: new samples are there
  // when it says that one of these two radios was read.
  useEvent<MonitorRadioUpdatedEvent>('monitor.radio.updated', ({ device_id }) => {
    if (ours.includes(device_id)) void invalidateMethods(queryClient, ['metrics.query_many', 'metrics.series']);
  });

  const askToDelete = async () => {
    const ok = await confirm({
      title: `Delete the link ${airText(link.name)}?`,
      description:
        'Nocturne forgets the link, the history of its channels and what a person said about it. The radios are not touched. The two are not paired again by themselves: pair them by hand to have the link back.',
      confirmLabel: 'Delete the link',
      tone: 'danger',
    });
    if (ok) onDelete();
  };

  return (
    <Page>
      <div className={styles.link}>
        <div className={shared.deviceHead}>
          <Button size="sm" icon={ArrowLeft} onClick={onBack}>
            Back
          </Button>
          <h2 className={styles.name}>{airText(link.name)}</h2>
          <StatusPill tone={state.tone} title={stateDetail(link, neitherRead)}>
            {state.label}
          </StatusPill>
          {lab && <LabPill />}
          {neitherRead ? (
            <Badge variant="outline" title={NEITHER_READ}>
              neither end read
            </Badge>
          ) : (
            seenFromOneEnd(detail) && (
              <Badge variant="outline" title={ONE_SIDED}>
                one end only
              </Badge>
            )
          )}
          <div className={styles.headActions}>
            {canRead && types.any !== false && ours.length > 0 && (
              <ReadButton
                label="Read again…"
                reading={readAgain}
                onRead={() =>
                  void readAgain.run(
                    names.filter((_, side) => link.ends[side as 0 | 1].device_id != null).join(' and '),
                    ours,
                  )
                }
              />
            )}
            {canSave && (
              <Button size="sm" icon={SlidersHorizontal} onClick={() => setEditing(true)}>
                Settings…
              </Button>
            )}
            {canDelete && (
              <DropdownMenu
                aria-label="More for this link"
                trigger={<IconButton size="sm" icon={Ellipsis} aria-label="More" loading={leaving} />}
                items={[
                  link.state === 'executing'
                    ? { label: 'Not deleted while a change of it runs', disabled: true, onSelect: () => undefined }
                    : { label: 'Delete the link…', icon: Trash, tone: 'danger', onSelect: () => void askToDelete() },
                ]}
              />
            )}
          </div>
        </div>

        <div className={styles.stackTight}>
          <p className={styles.quiet}>
            {types.any === false && neitherRead ? nothingReads(false) : stateDetail(link, neitherRead)}
            {/* What could be written matters to whoever can ask for a change. */}
            {plans && ` ${CONTROL[link.control].detail}`}
          </p>
          <Paired detail={detail} />
        </div>

        {types.any === false && !neitherRead && <p className={styles.quiet}>{nothingReads(true)}</p>}
        {stale && (
          <p className={shared.error} role="status">
            This page could not be brought up to date ({stale.message}). What it shows is from <TimeAgo at={stale.at} />.
          </p>
        )}
        <Notices status={status} linkId={link.id} />
        {link.state === 'held' && (
          <HeldBy reasons={link.held_by} action={canSave && mayAccept(detail) ? <AcceptLink id={link.id} /> : undefined} />
        )}
        {unverified && <Unverified what={status.data?.unverified} />}
        {(detail.gaps?.length ?? 0) > 0 && (
          <div className={styles.stackTight}>
            <p className={styles.quiet}>What could not be asked, and is therefore not known here:</p>
            <ul className={`${styles.list} ${styles.quiet}`}>
              {detail.gaps?.map((gap) => <li key={gap}>{sentence(gap)}</li>)}
            </ul>
          </div>
        )}

        <NotRead what="Whether a revert was left armed on one of these radios" query={ledger} />
        <div className={styles.ends}>
          <EndCard detail={detail} side={0} names={names} ledger={ledger.data} lab={lab} onAsk={setAsked} />
          <EndCard detail={detail} side={1} names={names} ledger={ledger.data} lab={lab} onAsk={setAsked} />
        </div>
        {!plans && (
          <p className={styles.quiet}>
            This copy of Nocturne has no way to plan a change of a radio link: no survey, no revert test and no move can
            be asked for here.
          </p>
        )}

        <RecommendationPanel
          detail={detail}
          names={names}
          moves={moves.rows}
          ledger={ledger.data}
          settings={settings.data}
          onAsk={setAsked}
        />
        <LinkCharts detail={detail} names={names} moves={moves.rows} />
        <EvidencePanel detail={detail} names={names} surveys={surveys} lab={lab} />
        {/* Its steps are changes: where none can be asked for, no step is the next one. */}
        {(plans || detail.proofs.length > 0) && <Ladder detail={detail} names={names} />}
        <HistoryPanel moves={moves} />
      </div>

      {asked && (
        <Ask
          asked={asked}
          detail={detail}
          names={names}
          surveys={surveys.data?.rows}
          moves={moves.rows}
          ledger={ledger.data}
          lab={lab}
          onClose={() => setAsked(null)}
        />
      )}
      {editing && <LinkSettings link={link} names={names} onClose={() => setEditing(false)} />}
    </Page>
  );
}

/**
 * A pair that a person made does not say whether both ends were ever seen.
 * The list knows; here it shows in an end that no radio was read of.
 */
const seenFromOneEnd = ({ link, ends }: LinkDetail) =>
  link.pairing.confidence === 'one_sided' ||
  (link.pairing.confidence === 'manual' && ends.some(({ radio }) => radio == null));

/**
 * A sector with one station awake looks exactly like a link, so a link whose
 * master was seen with more than one is held until a person says that it is
 * one. While the master still serves several it is none, whoever says so.
 */
function mayAccept({ link, ends: [master] }: LinkDetail): boolean {
  const many = link.pairing.seen_many_at;
  const count = master.radio?.peers;
  // Stations are counted by the radio itself or by the rows of its peers, and
  // a count is as late as the read it comes from. Not every radio gives one.
  const latest = count == null ? master.peers_read_at : Math.max(master.read_at ?? 0, master.peers_read_at ?? 0);
  return many != null && (count ?? 0) <= 1 && (latest == null || latest > many);
}

/** Whoever saves a link has looked at it, also when nothing of it is changed. */
function AcceptLink({ id }: { id: string }) {
  const save = useRpcMutation<RadioLink, LinkSaveParams>('radio.link.save', {
    invalidates: ['radio.'],
    errorToast: 'The link was not accepted',
  });
  return (
    <Button
      size="sm"
      title="Says that these two radios serve only each other. Nothing is sent to them."
      loading={save.isPending}
      onClick={() => save.mutate({ id })}
    >
      Accept the link
    </Button>
  );
}

const SOURCE = {
  confirmed: 'Both ends say that they belong together.',
  one_sided: ONE_SIDED,
  manual: 'A person paired these two radios.',
} as const;

/** What the pair rests on: two radios that see each other are not always a link. */
function Paired({ detail }: { detail: LinkDetail }) {
  const { pairing } = detail.link;
  return (
    <details className={styles.disclosure}>
      <summary>How the two were paired</summary>
      <div className={styles.stackTight}>
        <p className={styles.quiet}>
          {SOURCE[pairing.confidence]} Paired {formatDateTime(pairing.at)}
          {pairing.source === 'auto' ? ', from the reads' : ''}.
        </p>
        {pairing.evidence.length > 0 && (
          <ul className={`${styles.list} ${styles.quiet}`}>
            {pairing.evidence.map((fact) => (
              <li key={fact}>{sentence(fact)}</li>
            ))}
          </ul>
        )}
        {pairing.seen_many_at != null && (
          <p className={styles.quiet}>
            The master was seen with more than one peer <TimeAgo at={pairing.seen_many_at} />.
          </p>
        )}
      </div>
    </details>
  );
}
