/**
 * One device's configuration: what it says now, what it said before, and
 * what changed in between.
 *
 * Left: every stored version, newest first — its number, when it came, the
 * lines it added and removed, whose doing it was. Right: one of them, opened
 * on what it changed, with its whole text beside that; or a comparison — with
 * any other version, with another device, or with what the device has saved.
 * Everything on screen is in the address (`place.ts`), so it can be handed
 * to somebody else and gone back from.
 *
 * Running and startup are two histories, each with its own numbers. Counting
 * them together made one change look like two.
 *
 * The one thing this view must never do is make a device that has never been
 * captured look like a device with an empty configuration. The first has no
 * version, no timestamp and no checksum; the second is a stored version with
 * a time, a checksum and nothing in it. A device whose versions have all been
 * deleted is a third thing. They get different screens, and why nothing is
 * stored is the engine's to say.
 */

import { Camera, FileClock, FileX, GitCompare, SaveOff, Trash } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ConfigKind, ConfigVersion, Coverage, UnsavedReport } from '@/api/types/config';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Splitter } from '@/design/Splitter';
import { cx } from '@/lib/cx';
import { plural } from '@/lib/format';
import { DevicePane, UnsavedPane } from './Compare';
import { useHistory, useVersion } from './data';
import { DeleteVersions } from './DeleteVersions';
import { DevicePicker } from './DevicePicker';
import type { HistoryPlace } from './place';
import styles from './History.module.css';
import { VersionList } from './VersionList';
import { VersionPane, type Go } from './VersionPane';
import { KIND_LABEL, whyNothing } from './vocab';

export interface HistoryTabProps {
  coverage: Coverage[] | undefined;
  loading: boolean;
  /** What is on screen, and how to go somewhere else (both live in the URL). */
  place: HistoryPlace;
  go: Go;
  unsaved: UnsavedReport | undefined;
  /** Whether this build has a change engine to hand a version to. */
  canRestore: boolean;
  /** Starts a backup of one device: the way out of "never captured". */
  onBackUp: (deviceId: string) => void;
  backingUp: boolean;
}

export function HistoryTab({
  coverage,
  loading,
  place: asked,
  go,
  unsaved,
  canRestore,
  onBackUp,
  backingUp,
}: HistoryTabProps) {
  const { device: deviceId, kind } = asked;
  const row = coverage?.find((entry) => entry.device_id === deviceId);
  // Some devices keep what is entered by themselves. Nothing is said about saving on one
  // of them, nor about a second configuration, whatever a link asks for.
  const alone = row?.saves_itself === true && !row.startup;
  const place = alone && asked.view === 'unsaved' ? { ...asked, view: null } : asked;
  const history = useHistory(deviceId, kind);
  const versions = useMemo(() => history.data?.pages.flat() ?? [], [history.data]);
  const name = row?.name ?? 'this device';

  // A version belongs to one history. An address that names only the version, or the
  // wrong device beside it, is put right: its text must not stand under another name.
  const listed = versions.some((entry) => entry.id === place.version);
  const settled = deviceId === null || !history.isPending;
  const lookup = useVersion(settled && !listed ? place.version : null);
  const named = lookup.data?.[0];
  const strayed = named !== undefined && (named.device_id !== deviceId || named.kind !== kind);
  useEffect(() => {
    if (strayed) go({ device: named.device_id, kind: named.kind }, 'refine');
  }, [strayed, named, go]);

  // Another device, or the other configuration: nothing that was open is about it. What
  // was looked for in the one can be looked for in the other.
  const another = (changes: Partial<HistoryPlace>) =>
    go({ version: null, against: null, view: null, other: null, hideOwn: false, line: null, ...changes });

  const waiting = unsaved?.devices.find((entry) => entry.device_id === deviceId);

  return (
    <div className={styles.history}>
      <div className={styles.toolbar}>
        <DevicePicker
          coverage={coverage}
          value={deviceId}
          onChange={(device) => another({ device })}
          kind={kind}
        />
        {!(alone && kind === 'running') && (
          <Select
            aria-label="Which configuration"
            className={styles.kind}
            value={kind}
            onChange={(event) => another({ kind: event.target.value as ConfigKind })}
            size="sm"
            options={[
              { value: 'running', label: KIND_LABEL.running },
              { value: 'startup', label: KIND_LABEL.startup },
            ]}
          />
        )}
        {deviceId && versions.length > 0 && (
          <Button
            size="sm"
            variant={place.view === 'device' ? 'secondary' : 'ghost'}
            icon={GitCompare}
            onClick={() => go({ view: 'device', against: null, line: null })}
          >
            Compare with another device…
          </Button>
        )}
        {waiting && place.view !== 'unsaved' && (
          <Button
            size="sm"
            variant="ghost"
            icon={SaveOff}
            className={styles.unsavedLink}
            onClick={() => go({ view: 'unsaved', against: null, line: null })}
          >
            {plural(waiting.added + waiting.removed, 'unsaved line')}
          </Button>
        )}
      </div>
      {deviceId === null && place.version === null ? (
        <EmptyState
          icon={FileClock}
          title="Pick a device"
          description="Every capture Nocturne has taken of a device is kept, so you can read what it says now and see what changed since last week."
        />
      ) : strayed || (deviceId === null ? lookup.isPending : loading || history.isPending) ? (
        <div className={styles.loading}>
          <Skeleton shape="block" height={28} />
          <Skeleton shape="block" height={320} />
        </div>
      ) : deviceId === null ? (
        // The address names a version and not whose it is, and nobody can say whose.
        lookup.isError ? (
          <NotLookedUp error={lookup.error} onRetry={() => void lookup.refetch()} />
        ) : (
          <EmptyState
            icon={FileX}
            title="That version is not stored"
            description="It was deleted, by hand or because newer versions took its place. Pick the device to see what is still stored of it."
          />
        )
      ) : history.isError && versions.length === 0 ? (
        <ErrorState
          title="The versions could not be listed"
          error={history.error}
          onRetry={() => void history.refetch()}
        />
      ) : versions.length === 0 ? (
        <NothingStored
          row={row}
          kind={kind}
          deviceId={deviceId}
          onBackUp={onBackUp}
          backingUp={backingUp}
        />
      ) : (
        <Loaded
          key={`${deviceId}:${kind}`}
          coverage={coverage}
          deviceId={deviceId}
          deviceName={name}
          alone={alone}
          versions={versions}
          total={Math.max(row?.[kind]?.versions ?? 0, versions.length)}
          onMore={history.hasNextPage ? () => void history.fetchNextPage() : undefined}
          loadingMore={history.isFetchingNextPage}
          place={place}
          go={go}
          canRestore={canRestore}
          onBackUp={onBackUp}
          backingUp={backingUp}
        />
      )}
    </div>
  );
}

/** Nobody could be asked about a version, which is not the same as the version being gone. */
function NotLookedUp({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  return (
    <ErrorState title="That version could not be looked up" error={error} onRetry={onRetry} size="compact" />
  );
}

/**
 * Nothing is stored. This is not an empty configuration and it does not
 * pretend to be one: there is no version, no time and no checksum. Whether
 * nobody has looked, the device would not say, or somebody deleted what there
 * was is said with it, and the way out is one button.
 */
function NothingStored({
  row,
  kind,
  deviceId,
  onBackUp,
  backingUp,
}: {
  row: Coverage | undefined;
  kind: ConfigKind;
  deviceId: string;
  onBackUp: (deviceId: string) => void;
  backingUp: boolean;
}) {
  const deleted = row?.absent?.[kind]?.deleted === true;
  return (
    <EmptyState
      icon={Camera}
      title={
        !row
          ? // The coverage could not be read: whether there ever was one is not known.
            `No ${kind} configuration of this device is stored`
          : deleted
            ? `No ${kind} configuration from ${row.name} is stored any more`
            : `No ${kind} configuration has ever been captured from ${row.name}`
      }
      description={
        <>
          {!deleted && (
            <span className={styles.emptyLine}>
              This device has no stored {kind} configuration at all — which is different from having an
              empty one.
            </span>
          )}
          {whyNothing(row, kind).map((reason) => (
            <span key={reason} className={styles.emptyLine}>
              {reason}
            </span>
          ))}
        </>
      }
      action={
        <Button variant="primary" icon={Camera} loading={backingUp} onClick={() => onBackUp(deviceId)}>
          Back up this device now
        </Button>
      }
    />
  );
}

interface LoadedProps {
  coverage: readonly Coverage[] | undefined;
  deviceId: string;
  deviceName: string;
  /** The device has one configuration only. */
  alone: boolean;
  versions: ConfigVersion[];
  total: number;
  onMore?: () => void;
  loadingMore: boolean;
  place: HistoryPlace;
  go: Go;
  canRestore: boolean;
  onBackUp: (deviceId: string) => void;
  backingUp: boolean;
}

function Loaded({
  coverage,
  deviceId,
  deviceName,
  alone,
  versions,
  total,
  onMore,
  loadingMore,
  place: at,
  go,
  canRestore,
  onBackUp,
  backingUp,
}: LoadedProps) {
  const newest = versions[0];
  // An address may ask for a version against itself. That is just the version.
  const place = at.against === (at.version ?? newest?.id) ? { ...at, against: null } : at;
  const { kind } = place;
  const version = useListed(versions, place.version ?? newest?.id ?? null);
  const asked = useListed(versions, place.against);
  const against =
    asked.version?.device_id === deviceId && asked.version.kind === kind ? asked.version : undefined;
  const [deleting, setDeleting] = useState<'old' | ConfigVersion | null>(null);
  const right = useRef<HTMLDivElement>(null);
  /** Under the list, on a narrow window, what somebody opened there would be out of sight. */
  const intoView = () => right.current?.scrollIntoView?.({ block: 'nearest' });

  /** The two versions the address compares, the older one first. */
  const pair =
    place.against !== null && version.version !== undefined ? [place.against, version.version.id] : [];
  const comparing = pair.length === 2;

  // A box is ticked the moment it is pressed; the address follows a moment later.
  // When something else changes the address (a link, Back, another version that is
  // opened), the boxes follow it. One tick alone is in no address, and stays.
  const [ticks, setTicks] = useState<number[]>(pair);
  const [followed, setFollowed] = useState(pair.join());
  if (followed !== pair.join()) {
    setFollowed(pair.join());
    if (comparing || ticks.length === 2) setTicks(pair);
  }

  const onTick = (id: number) => {
    const rest = ticks.filter((entry) => entry !== id);
    if (rest.length < ticks.length) {
      setTicks(rest);
      if (comparing) go({ against: null, view: null });
      return;
    }
    // A second one, or a third in place of the older of the two.
    const next = [...ticks.slice(-1), id].sort((a, b) => a - b);
    setTicks(next);
    if (next.length === 2) {
      go({ version: next[1], against: next[0], view: null, line: null });
      intoView();
    }
  };

  const beside = versions.findIndex((entry) => entry.id === version.version?.id);
  const failed = version.failed ?? asked.failed;
  /** The address names a version, and that one is there: no other one is shown in its place. */
  const found = place.version === null || version.version !== undefined;

  return (
    <>
      <Splitter
        sized="first"
        defaultSize={320}
        minSize={240}
        maxSize={520}
        storageId="config.history"
        handleLabel="Resize the version list"
        className={cx(
          styles.split,
          (place.view === 'unsaved' || place.view === 'device') && styles.aside,
        )}
      >
        <VersionList
          versions={versions}
          total={total}
          shown={
            place.view === 'unsaved' || (place.view === 'device' && place.version === null)
              ? []
              : comparing
                ? pair
                : version.version
                  ? [version.version.id]
                  : []
          }
          onOpen={(id) => {
            go({
              version: id === newest?.id ? null : id,
              against: null,
              // Reading whole texts one after another is a way to work; so is reading changes.
              view: place.view === 'text' ? 'text' : null,
              other: null,
              line: null,
            });
            intoView();
          }}
          ticked={ticks}
          onTick={onTick}
          onMore={onMore}
          loadingMore={loadingMore}
          actions={[
            {
              label: 'Compare with another device…',
              icon: GitCompare,
              onSelect: () => go({ view: 'device', against: null, line: null }),
            },
            { label: 'Back this device up now', icon: Camera, onSelect: () => onBackUp(deviceId) },
            { type: 'separator' },
            {
              label: 'Delete old versions…',
              icon: Trash,
              tone: 'danger',
              onSelect: () => setDeleting('old'),
            },
          ]}
        />
        <div ref={right} className={styles.right}>
          {place.view === 'unsaved' ? (
            <UnsavedPane
              deviceId={deviceId}
              deviceName={deviceName}
              go={go}
              onBackUp={onBackUp}
              backingUp={backingUp}
            />
          ) : place.view === 'device' && found ? (
            <DevicePane
              coverage={coverage}
              deviceId={deviceId}
              deviceName={deviceName}
              kind={kind}
              version={place.version === null ? undefined : version.version}
              place={place}
              go={go}
              onBackUp={onBackUp}
              backingUp={backingUp}
            />
          ) : place.view !== 'device' && version.version && (against || place.against === null) ? (
            <VersionPane
              key={version.version.id}
              deviceName={deviceName}
              kind={kind}
              version={version.version}
              newest={version.version.id === newest?.id}
              before={beside < 0 ? undefined : versions[beside + 1]}
              against={against}
              place={place}
              go={go}
              canRestore={canRestore}
              onDelete={() => setDeleting(version.version ?? null)}
            />
          ) : version.loading || asked.loading ? (
            <div className={styles.pane}>
              <Skeleton shape="block" height={28} />
              <Skeleton shape="block" height={320} />
            </div>
          ) : failed ? (
            <div className={styles.pane}>
              <NotLookedUp error={failed.error} onRetry={() => void failed.refetch()} />
            </div>
          ) : (
            <div className={styles.pane}>
              <EmptyState
                icon={FileX}
                title="That version is not in this history"
                description="It was deleted, by hand or because newer versions took its place, or it was never one of this device."
                action={
                  <Button onClick={() => go({ version: null, against: null, line: null })}>
                    Open the newest one
                  </Button>
                }
                size="compact"
              />
            </div>
          )}
        </div>
      </Splitter>
      {deleting !== null && (
        <DeleteVersions
          deviceId={deviceId}
          deviceName={deviceName}
          kind={kind}
          only={deleting === 'old' ? undefined : deleting}
          alone={alone}
          onClose={() => setDeleting(null)}
          onDeleted={(ids) => {
            setDeleting(null);
            const lost = [place.version, place.against].some((id) => id !== null && ids.includes(id));
            setTicks(lost ? [] : ticks.filter((id) => !ids.includes(id)));
            if (lost) go({ version: null, against: null, line: null }, 'refine');
          }}
        />
      )}
    </>
  );
}

/** A version of this history by its id: from the loaded pages, or asked for by itself. */
function useListed(versions: readonly ConfigVersion[], id: number | null) {
  const listed = id === null ? undefined : versions.find((entry) => entry.id === id);
  const asked = useVersion(id !== null && listed === undefined ? id : null);
  return {
    version: listed ?? asked.data?.[0],
    loading: id !== null && listed === undefined && asked.isPending,
    /** Nobody could be asked, which is not the same as the version being gone. */
    failed: listed === undefined && asked.isError ? asked : undefined,
  };
}
