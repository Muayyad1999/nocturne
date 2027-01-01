/**
 * Two configurations that are not two versions of one history.
 *
 * - Two devices: "why does SW2 behave differently from SW1?" What must differ
 *   because they are two devices — their names, their addresses in the same
 *   network — can be left out, and is counted when it is.
 * - Running against startup: what a device would lose at its next restart.
 *
 * Both are the engine's comparisons. Which plus and minus mean what is said
 * in words here, because neither side is "added" or "removed".
 */

import { Camera, GitCompare, HardDriveDownload, Save, SaveOff } from 'lucide-react';
import { useState } from 'react';
import type { ConfigKind, ConfigVersion, Coverage, DiffResult } from '@/api/types/config';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import { plural } from '@/lib/format';
import { useCompare, useUnsavedLines } from './data';
import { DevicePicker } from './DevicePicker';
import type { HistoryPlace } from './place';
import { minute } from './wording';
import styles from './History.module.css';
import { RedactedLine, RedactedNote } from './Redacted';
import { askToReveal } from './reveal';
import { VersionDiff } from './VersionDiff';
import type { Go } from './VersionPane';
import { KIND_LABEL, textOf, whyNothing } from './vocab';

/** Whether the secrets of `what` are shown. Choosing another device hides them again. */
function useSecrets(what: string): [boolean, () => void] {
  const [shownOf, setShownOf] = useState<string | null>(null);
  const revealed = shownOf === what;
  const toggle = async () => {
    if (revealed) setShownOf(null);
    else if (await askToReveal()) setShownOf(what);
  };
  return [revealed, () => void toggle()];
}

// ------------------------------------------------------------- two devices

export interface DevicePaneProps {
  coverage: readonly Coverage[] | undefined;
  /** The device whose history this is. */
  deviceId: string;
  deviceName: string;
  kind: ConfigKind;
  /** Compare this version of it; its newest one when left out. */
  version: ConfigVersion | undefined;
  place: HistoryPlace;
  go: Go;
  onBackUp: (deviceId: string) => void;
  backingUp: boolean;
}

export function DevicePane({
  coverage,
  deviceId,
  deviceName,
  kind,
  version,
  place,
  go,
  onBackUp,
  backingUp,
}: DevicePaneProps) {
  // An address may name the device itself: there is nothing to compare it with yet.
  const other = place.other === deviceId ? null : place.other;
  const [revealed, toggleSecrets] = useSecrets(`${deviceId} and ${other}`);
  const otherRow = coverage?.find((row) => row.device_id === other);
  const otherName = otherRow?.name ?? 'the other device';
  const nothingStored = otherRow !== undefined && otherRow[kind] === undefined;

  // The box moves the moment it is pressed; the address follows a moment later, and
  // is followed when something else has changed it.
  const [hideOwn, setHideOwn] = useState(place.hideOwn);
  const [followed, setFollowed] = useState(place.hideOwn);
  if (followed !== place.hideOwn) {
    setFollowed(place.hideOwn);
    setHideOwn(place.hideOwn);
  }

  const compared = useCompare(
    other !== null && !nothingStored
      ? {
          a: version ? { version_id: version.id } : { device_id: deviceId },
          b: { device_id: other },
          kind,
          hide_own: hideOwn,
          redact: !revealed,
        }
      : null,
    other === null ? [deviceId] : [deviceId, other],
  );
  const data = compared.data;

  return (
    <div className={styles.pane}>
      <div className={styles.paneHead}>
        <h2 className={styles.paneTitle}>
          {deviceName}
          <span className={styles.paneVersion}>compared with</span>
        </h2>
        <div className={styles.picker}>
          <DevicePicker
            coverage={coverage?.filter((row) => row.device_id !== deviceId)}
            value={other}
            onChange={(id) => go({ other: id })}
            label="Compare with"
            kind={kind}
          />
        </div>
        <Checkbox
          checked={hideOwn}
          onChange={(event) => {
            setHideOwn(event.target.checked);
            go({ hideOwn: event.target.checked }, 'refine');
          }}
        >
          Hide what is only the other’s name or address
        </Checkbox>
        <div className={styles.paneActions}>
          <Button size="sm" variant="ghost" onClick={() => go({ view: null, other: null, hideOwn: false })}>
            Stop comparing
          </Button>
        </div>
      </div>

      {other === null ? (
        <EmptyState
          icon={GitCompare}
          title={`Choose the device to compare ${deviceName} with`}
          description="The other switch of a pair, or one that does the same job somewhere else: what differs between them is where to look when one of them behaves differently."
          size="compact"
        />
      ) : nothingStored ? (
        <EmptyState
          icon={Camera}
          title={`No ${kind} configuration of ${otherName} is stored`}
          description={whyNothing(otherRow, kind).join(' ')}
          action={
            <Button variant="primary" icon={Camera} loading={backingUp} onClick={() => onBackUp(other)}>
              Back up {otherName} now
            </Button>
          }
          size="compact"
        />
      ) : compared.isError ? (
        <ErrorState
          title={`${deviceName} and ${otherName} could not be compared`}
          error={compared.error}
          onRetry={() => void compared.refetch()}
          size="compact"
        />
      ) : !data ? (
        <Skeleton shape="block" height={320} />
      ) : (
        <div className={styles.answer} data-stale={compared.isPlaceholderData || undefined}>
          <p className={styles.explain} data-testid="compared-as-of">
            {KIND_LABEL[kind]} of {deviceName} from {minute(data.a.last_seen)} (version {data.a.number})
            and of {otherName} from {minute(data.b.last_seen)} (version {data.b.number}).
          </p>
          {data.own && (
            <OwnLines
              own={data.own}
              names={[deviceName, otherName]}
            />
          )}
          <RedactedNote
            redacted={data.redacted}
            text={textOf(data.diff.lines)}
            shown="lines"
            busy={compared.isFetching}
            onToggle={toggleSecrets}
          />
          <VersionDiff
            diff={data}
            label={`${deviceName} compared with ${otherName}`}
            sides={{ added: `only on ${otherName}`, removed: `only on ${deviceName}` }}
            nothing={
              data.own && data.own.lines.length > 0
                ? `Nothing else differs: apart from their own names and addresses, ${deviceName} and ${otherName} are configured alike.`
                : `Not one line differs between ${deviceName} and ${otherName}.`
            }
          />
        </div>
      )}
    </div>
  );
}

/** What was left out of the comparison, how much it is, and what was taken for each device's own. */
function OwnLines({ own, names }: { own: NonNullable<DiffResult['own']>; names: [string, string] }) {
  const [open, setOpen] = useState(false);
  if (own.lines.length === 0) {
    return (
      <p className={styles.explain} data-testid="own-lines">
        No line differs only in the names and addresses of the two.
      </p>
    );
  }
  const identity = (side: { names: string[]; addresses: string[] }) =>
    [...side.names, ...side.addresses].join(', ');
  return (
    <div className={styles.own} data-testid="own-lines">
      <p>
        {plural(own.lines.length, 'line')} {own.lines.length === 1 ? 'differs' : 'differ'} only in their own
        names and addresses, and {own.lines.length === 1 ? 'is' : 'are'} not counted below.{' '}
        <button type="button" className={styles.linkish} aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? 'Hide them' : 'Show them'}
        </button>
      </p>
      {open && (
        <>
          <div className={styles.ownScroll} tabIndex={0} role="group" aria-label="Lines that differ only in names and addresses">
            <table className={styles.ownTable}>
              <thead>
                <tr>
                  <th scope="col">Line</th>
                  <th scope="col">{names[0]}</th>
                  <th scope="col">Line</th>
                  <th scope="col">{names[1]}</th>
                </tr>
              </thead>
              <tbody>
                {own.lines.map((line) => (
                  <tr key={line.old_line}>
                    <td>{line.old_line}</td>
                    <td>
                      <RedactedLine line={line.old} />
                    </td>
                    <td>{line.new_line}</td>
                    <td>
                      <RedactedLine line={line.new} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className={styles.quiet}>
            Taken for {names[0]}’s own: {identity(own.a) || 'nothing'}. For {names[1]}’s own:{' '}
            {identity(own.b) || 'nothing'}. An address counts only when both lie in the same network; the
            same place with an address of another network stays a difference.
          </p>
        </>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- unsaved

export interface UnsavedPaneProps {
  deviceId: string;
  deviceName: string;
  go: Go;
  onBackUp: (deviceId: string) => void;
  backingUp: boolean;
}

export function UnsavedPane({ deviceId, deviceName, go, onBackUp, backingUp }: UnsavedPaneProps) {
  const [revealed, toggleSecrets] = useSecrets(deviceId);
  const unsaved = useUnsavedLines(deviceId, !revealed);
  const data = unsaved.data;
  const { added, removed } = data?.diff ?? { added: 0, removed: 0 };

  return (
    <div className={styles.pane}>
      <div className={styles.paneHead}>
        <h2 className={styles.paneTitle}>What {deviceName} has not saved</h2>
        <div className={styles.paneActions}>
          <Button size="sm" variant="ghost" onClick={() => go({ view: null })}>
            Back to its versions
          </Button>
        </div>
      </div>
      {unsaved.isError ? (
        unsaved.error.code === 'invalid' ? (
          // Not a failure: the engine says why nobody can know.
          <EmptyState
            icon={SaveOff}
            title={`It is not known what ${deviceName} has not saved`}
            description={unsaved.error.message}
            action={
              <Button icon={HardDriveDownload} loading={backingUp} onClick={() => onBackUp(deviceId)}>
                Back up {deviceName} now
              </Button>
            }
            size="compact"
          />
        ) : (
          <ErrorState
            title="The unsaved lines could not be read"
            error={unsaved.error}
            onRetry={() => void unsaved.refetch()}
            size="compact"
          />
        )
      ) : !data ? (
        <Skeleton shape="block" height={320} />
      ) : data.diff.lines.length === 0 ? (
        <EmptyState
          icon={Save}
          title={`Everything ${deviceName} runs is saved`}
          description={
            <>
              Its running and its startup configuration say the same, as of the backup{' '}
              <TimeAgo at={data.b.last_seen} />.
            </>
          }
          size="compact"
        />
      ) : (
        <>
          <p className={styles.explain} data-testid="unsaved-sentence">
            {restartSentence(deviceName, added, removed)} Read <TimeAgo at={data.b.last_seen} />.
          </p>
          <RedactedNote
            redacted={data.redacted}
            text={textOf(data.diff.lines)}
            shown="lines"
            busy={unsaved.isFetching}
            onToggle={toggleSecrets}
          />
          <VersionDiff
            diff={data}
            label={`What ${deviceName} runs compared with what it has saved`}
            sides={{ added: 'running, not saved', removed: 'saved, no longer running' }}
          />
        </>
      )}
    </div>
  );
}

/** What the unsaved lines mean for whoever is about to restart the device. */
export function restartSentence(name: string, added: number, removed: number): string {
  const lose = added > 0 ? `lose ${plural(added, 'line')}` : '';
  const back = removed > 0 ? `have ${plural(removed, 'line')} back that no longer ${removed === 1 ? 'runs' : 'run'}` : '';
  return `If it restarted now, ${name} would ${[lose, back].filter(Boolean).join(' and ')}.`;
}
