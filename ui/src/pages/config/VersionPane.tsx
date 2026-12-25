/**
 * One stored version: what it changed against the one before it, and beside
 * that its whole text.
 *
 * A version opens on what it changed, because that is the question somebody
 * reading a history has. The first one has nothing before it and opens on its
 * text. Two versions ticked in the list are shown here too: the same view,
 * against a version the reader chose.
 */

import { Ellipsis, FileText, GitCompare, Pin, PinOff, RotateCcw } from 'lucide-react';
import { useState } from 'react';
import { useNavigate } from 'react-router';
import type { ConfigKind, ConfigVersion } from '@/api/types/config';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { ErrorState } from '@/design/ErrorState';
import type { MenuEntry } from '@/design/Menu';
import { Skeleton } from '@/design/Skeleton';
import { TabPanel, Tabs } from '@/design/Tabs';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { formatBytes, plural } from '@/lib/format';
import { useDiff, usePin, useRestore, useUnpin } from './data';
import type { HistoryPlace } from './place';
import { againstSentence, cameSentence, madeBy, minute, neededBy, noLongerKept } from './wording';
import styles from './History.module.css';
import { RedactedNote } from './Redacted';
import { askToReveal } from './reveal';
import { VersionDiff } from './VersionDiff';
import { ChangeNote, LinesChanged } from './VersionList';
import { KIND_LABEL, originSentence, textOf } from './vocab';
import { WholeText } from './WholeText';

export type Go = (changes: Partial<HistoryPlace>, how?: 'step' | 'refine') => void;

export interface VersionPaneProps {
  deviceName: string;
  kind: ConfigKind;
  version: ConfigVersion;
  newest: boolean;
  /** The version before it, when it is loaded. */
  before: ConfigVersion | undefined;
  /** The version it is compared with when that is not the one before it. */
  against: ConfigVersion | undefined;
  place: HistoryPlace;
  go: Go;
  /** Whether this build has a change engine to hand the version to. */
  canRestore: boolean;
  /** Opens the deletion of this one version. */
  onDelete: () => void;
}

export function VersionPane({
  deviceName,
  kind,
  version,
  newest,
  before,
  against,
  place,
  go,
  canRestore,
  onDelete,
}: VersionPaneProps) {
  /** Shown with its secrets, in whichever of the two views. */
  const [revealed, setRevealed] = useState(false);
  const comparing = place.against !== null;
  const view = place.view === 'text' || place.view === 'changed' ? place.view : null;
  const current = view ?? (comparing || version.previous_id !== undefined ? 'changed' : 'text');

  const toggleSecrets = async () => {
    if (revealed) setRevealed(false);
    else if (await askToReveal()) setRevealed(true);
  };

  const title = comparing
    ? `Version ${version.number} compared with version ${against?.number ?? '…'}`
    : `Version ${version.number}`;

  return (
    <div className={styles.pane}>
      <div className={styles.paneHead}>
        <h2 className={styles.paneTitle}>
          {title}
          <span className={styles.paneVersion}>{KIND_LABEL[kind].toLowerCase()}</span>
          {newest && !comparing && <Badge tone="accent">Newest</Badge>}
        </h2>
        <div className={styles.paneActions}>
          {comparing ? (
            <Button size="sm" variant="ghost" onClick={() => go({ against: null, view: null })}>
              Stop comparing
            </Button>
          ) : (
            <VersionActions
              version={version}
              deviceName={deviceName}
              kind={kind}
              newest={newest}
              canRestore={canRestore}
              onDelete={onDelete}
            />
          )}
        </div>
      </div>

      {!comparing && <VersionFacts version={version} newest={newest} before={before} />}

      <Tabs
        id="config-version"
        aria-label={`Version ${version.number}`}
        className={styles.views}
        value={current}
        onChange={(next) => go({ view: next === 'text' ? 'text' : 'changed', line: null })}
        tabs={[
          {
            id: 'changed',
            label: comparing ? 'What differs' : 'What it changed',
            icon: GitCompare,
            badge:
              !comparing && version.added !== undefined ? <LinesChanged version={version} /> : undefined,
          },
          { id: 'text', label: 'Whole text', icon: FileText },
        ]}
      />
      <TabPanel tabs="config-version" value={current} className={styles.view}>
        {current === 'changed' ? (
          <Changed
            version={version}
            olderId={place.against ?? version.previous_id ?? null}
            olderNumber={comparing ? against?.number : version.previous_number}
            comparing={comparing}
            revealed={revealed}
            onSecrets={() => void toggleSecrets()}
          />
        ) : (
          <WholeText
            key={version.id}
            version={version}
            kind={kind}
            place={place}
            go={go}
            revealed={revealed}
            onSecrets={() => void toggleSecrets()}
          />
        )}
      </TabPanel>
    </div>
  );
}

function Changed({
  version,
  olderId,
  olderNumber,
  comparing,
  revealed,
  onSecrets,
}: {
  version: ConfigVersion;
  olderId: number | null;
  olderNumber: number | undefined;
  comparing: boolean;
  revealed: boolean;
  onSecrets: () => void;
}) {
  const diff = useDiff(olderId, version.id, !revealed);

  if (olderId === null) {
    return (
      <p className={styles.explain} data-testid="nothing-before">
        {version.number === 1
          ? 'This is the first version that was stored, so there is nothing it can have changed.'
          : `${noLongerKept(version.number, 0)}, so what version ${version.number} changed can no longer be shown.`}{' '}
        Its whole text is beside this.
      </p>
    );
  }
  if (diff.isError) {
    return (
      <ErrorState
        title="The two versions could not be compared"
        error={diff.error}
        onRetry={() => void diff.refetch()}
        size="compact"
      />
    );
  }
  if (!diff.data) return <Skeleton shape="block" height={320} />;
  return (
    <>
      {!comparing && olderNumber !== undefined && (
        <p className={styles.explain}>{againstSentence(version, olderNumber)}</p>
      )}
      <RedactedNote
        redacted={diff.data.redacted}
        text={textOf(diff.data.diff.lines)}
        shown="lines"
        busy={diff.isFetching}
        onToggle={onSecrets}
      />
      <VersionDiff
        diff={diff.data}
        label={`Version ${version.number} compared with version ${olderNumber ?? diff.data.a.number}`}
      />
    </>
  );
}

/** Pin, restore, delete. */
function VersionActions({
  version,
  deviceName,
  kind,
  newest,
  canRestore,
  onDelete,
}: {
  version: ConfigVersion;
  deviceName: string;
  kind: ConfigKind;
  newest: boolean;
  canRestore: boolean;
  onDelete: () => void;
}) {
  const navigate = useNavigate();
  const pin = usePin();
  const unpin = useUnpin();
  const restore = useRestore();

  const togglePin = async () => {
    if (!version.pinned) {
      pin.mutate({ version_id: version.id, reason: 'Kept by hand from the Configuration screen' });
      return;
    }
    // Another feature may rely on this version: a change needs it for its way back.
    const needed = neededBy(version).length > 0;
    const ok =
      !needed ||
      (await confirm({
        title: `Unpin version ${version.number}?`,
        description:
          'A change of yours keeps this version so that it can be rolled back. Without the pin it is deleted once it is old enough, and the change can no longer be undone.',
        confirmLabel: 'Unpin',
        tone: 'danger',
      }));
    if (ok) unpin.mutate({ version_id: version.id });
  };

  const onRestore = async () => {
    const ok = await confirm({
      title: `Restore version ${version.number}?`,
      description: `Nocturne drafts a change that would make the running configuration of ${deviceName} equal to its ${KIND_LABEL[kind].toLowerCase()} of ${minute(version.first_seen)}. Nothing is sent to the device: the change is planned, read and approved like any other.`,
      confirmLabel: 'Draft the change',
    });
    if (!ok) return;
    restore.mutate(
      { version_id: version.id },
      {
        onSuccess: (handover) => {
          toast.success('A change was drafted', {
            description: 'Read the commands it would send, then approve it.',
            action: { label: 'Open the change', onSelect: () => navigate(`/changes/${handover.change_id}`) },
          });
        },
      },
    );
  };

  const stays = version.pinned ? 'it is pinned' : newest ? 'it is the newest' : null;
  const more: MenuEntry[] = [
    {
      label: stays ? `Delete this version (stays: ${stays})` : 'Delete this version…',
      tone: 'danger',
      disabled: stays !== null,
      onSelect: onDelete,
    },
  ];

  return (
    <>
      <Button
        size="sm"
        variant="ghost"
        icon={version.pinned ? PinOff : Pin}
        loading={pin.isPending || unpin.isPending}
        onClick={() => void togglePin()}
      >
        {version.pinned ? 'Unpin' : 'Pin'}
      </Button>
      {canRestore && (
        <Button
          size="sm"
          variant="secondary"
          icon={RotateCcw}
          loading={restore.isPending}
          onClick={() => void onRestore()}
        >
          Restore this version…
        </Button>
      )}
      <DropdownMenu
        aria-label="More for this version"
        items={more}
        placement="bottom-end"
        trigger={<IconButton icon={Ellipsis} size="sm" aria-label="More for this version" />}
      />
    </>
  );
}

/** Since when, until when, whose doing, how big, and what it hashes to. */
function VersionFacts({
  version,
  newest,
  before,
}: {
  version: ConfigVersion;
  newest: boolean;
  before: ConfigVersion | undefined;
}) {
  const change = madeBy(version);
  const needed = neededBy(version);
  return (
    <dl className={styles.meta} data-testid="version-meta">
      <div>
        <dt>First seen</dt>
        <dd title={cameSentence(version, before) || undefined}>
          {minute(version.first_seen)} <TimeAgo at={version.first_seen} className={styles.quiet} />
        </dd>
      </div>
      <div>
        <dt>Newest until</dt>
        <dd>
          {newest || version.replaced_at === undefined ? (
            <>
              now, last seen <TimeAgo at={version.last_seen} />
            </>
          ) : (
            <>
              {minute(version.replaced_at)} <TimeAgo at={version.replaced_at} className={styles.quiet} />
            </>
          )}
        </dd>
      </div>
      <div>
        <dt>How it came</dt>
        <dd>{change ? <ChangeNote change={change} /> : originSentence(version.origin)}</dd>
      </div>
      <div>
        <dt>Size</dt>
        <dd>
          {plural(version.lines, 'line')}, {formatBytes(version.bytes)}
          <code className={styles.sha} title={`Checksum ${version.sha256}`}>
            {version.sha256.slice(0, 12)}
          </code>
        </dd>
      </div>
      {needed.length > 0 ? (
        <div>
          <dt>Kept for</dt>
          <dd>
            {needed.map((entry) => (
              <ChangeNote key={entry.id} change={entry} className={styles.needed} />
            ))}
          </dd>
        </div>
      ) : (
        version.pinned && (
          <div>
            <dt>Pinned</dt>
            <dd>{version.pin_reasons?.join('; ') ?? 'never deleted'}</dd>
          </div>
        )
      )}
    </dl>
  );
}
