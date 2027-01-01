/**
 * One device: what it is, what it is made of, and what Nocturne last read
 * from it.
 *
 * Every tab reads from `collect.get`, which returns `null` for a kind that
 * was never collected. That is said in words — and a kind this device type
 * cannot collect at all says that instead. Nothing on this page invents a
 * zero for something the device did not answer.
 */

import {
  Archive,
  ArrowLeft,
  CircleAlert,
  Database,
  FileText,
  Network,
  Ellipsis,
  Pencil,
  Plug,
  RefreshCw,
  Server,
  Trash,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type {
  CollectAbsence,
  CollectFailure,
  ConnectionTest,
  CountResult,
  Credential,
  DeviceRow,
  DeviceUpdateParams,
  Health,
  Interface,
  Kind,
  KindStatus,
  ProfileList,
  Stored,
} from '@/api/types/core';
import { KINDS } from '@/api/types/core';
import { destination } from '@/app/destinations';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { ProgressBar } from '@/design/ProgressBar';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { TabPanel, Tabs } from '@/design/Tabs';
import { Textarea } from '@/design/Textarea';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { EMPTY, formatBytes, formatCount, formatDuration, formatPercent } from '@/lib/format';
import { Absent, useAbsences } from './Absent';
import { CollectBanner } from './CollectBanner';
import { KindTable } from './collected';
import {
  canCollect,
  collectableKinds,
  deviceStatus,
  effectiveProfile,
  KIND_DESCRIPTION,
  KIND_LABEL,
  KIND_PLURAL,
  SOURCE_LABEL,
  TRANSPORT_LABEL,
} from './device';
import { DeviceDrawer } from './DeviceDrawer';
import { InterfaceDrawer } from './InterfaceDrawer';
import { oneReason, ReadTrouble, useFailures } from './ReadTrouble';
import { TestResult, TestResultPending } from './TestResult';
import { useHasMethod } from '@/api/hooks';
import { useBackup, useCollect } from './useCollect';
import styles from './DeviceDetail.module.css';

const { label: areaLabel, path: areaPath } = destination('devices');

const TABS = [
  { id: 'summary', label: 'Summary', icon: Server },
  { id: 'interfaces', label: 'Interfaces', icon: Network },
  { id: 'data', label: 'Data', icon: Database },
  { id: 'notes', label: 'Notes', icon: FileText },
];

export default function DeviceDetail({ id }: { id: string }) {
  const navigate = useNavigate();
  const [tab, setTab] = useState('summary');
  /** Set while one collected kind is open from the Data tab. */
  const [openKind, setOpenKind] = useState<Kind | null>(null);
  const [editing, setEditing] = useState(false);
  const [test, setTest] = useState<ConnectionTest | null>(null);
  const [openInterface, setOpenInterface] = useState<Interface | null>(null);

  const inventory = useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed'],
  });
  const device = useRpc<DeviceRow>(
    'devices.get',
    { id },
    { invalidateOn: ['devices.changed', 'devices.state'] },
  );
  const status = useRpc<KindStatus[]>(
    'collect.status',
    { id },
    { invalidateOn: ['collect.updated'] },
  );
  const profiles = useRpc<ProfileList>('profiles.list', undefined, {
    invalidateOn: ['profiles.changed'],
  });
  const credentials = useRpc<Credential[]>('credentials.list', undefined, {
    invalidateOn: ['credentials.changed'],
  });

  const failures = useFailures(id);
  const absences = useAbsences(id);

  const collect = useCollect();
  const backup = useBackup();
  // `=== true` on purpose: until `app.methods` has answered, leave the
  // button out rather than show one that may fail with `unknown_method`.
  const canBackUp = useHasMethod('config.backup') === true;
  const runTest = useRpcMutation<ConnectionTest, { id: string }>('devices.test', {
    errorToast: 'The test could not be run',
  });
  const remove = useRpcMutation<CountResult, { ids: string[] }>('devices.delete', {
    invalidates: ['devices.'],
    errorToast: 'The device was not deleted',
  });

  const data = device.data;
  const profileId = data ? effectiveProfile(data)?.id : undefined;
  const profile = profiles.data?.profiles.find((row) => row.id === profileId);
  /**
   * The device names a device type this build does not have. Everything it
   * could collect is then unknown, not impossible — and the page says which.
   */
  const missingProfile = profileId !== undefined && profiles.data !== undefined && !profile;
  const profileName = (value: string) =>
    profiles.data?.profiles.find((row) => row.id === value)?.name ?? value;

  /** The kinds that can be read at all, by a command or from its agent. */
  const readable = useMemo(
    () => (data ? collectableKinds(data, profile?.collects) : undefined),
    [data, profile],
  );
  const collectable = useMemo(() => readable ?? new Set<Kind>(), [readable]);
  /** Whether "cannot be read" may be said of the kinds that are not in it. */
  const knownType = readable !== undefined;
  const collected = useMemo(
    () => new Map((status.data ?? []).map((entry) => [entry.kind, entry])),
    [status.data],
  );

  usePageHeader({
    title: data?.name ?? id,
    breadcrumbs: [{ label: areaLabel, to: areaPath }],
  });

  // A fresh test result belongs to the device it was run on.
  useEffect(() => {
    setTest(null);
    setOpenKind(null);
  }, [id]);

  const onDelete = async () => {
    if (!data) return;
    const confirmed = await confirm({
      title: `Delete ${data.name}?`,
      description:
        'It is removed from Nocturne together with everything collected from it, its configuration history and its metrics. The device itself is not touched.',
      confirmLabel: 'Delete',
      tone: 'danger',
      confirmText: data.protected ? data.name : undefined,
    });
    if (!confirmed) return;
    await remove.mutateAsync({ ids: [data.id] });
    toast.success(`Deleted ${data.name}`);
    void navigate(areaPath);
  };

  const onTest = async () => {
    setTest(null);
    setTab('summary');
    setTest(await runTest.mutateAsync({ id }));
  };

  if (device.isError) {
    return (
      <Page>
        <ErrorState
          title={
            device.error.code === 'not_found' ? 'That device is gone' : 'The device could not be loaded'
          }
          error={device.error}
          onRetry={() => void device.refetch()}
          actions={<Button onClick={() => void navigate(areaPath)}>Back to devices</Button>}
        />
      </Page>
    );
  }

  if (!data) {
    return (
      <Page>
        <Skeleton width={260} height={24} />
        <Skeleton width={420} height={14} />
        <Skeleton height={240} shape="block" />
      </Page>
    );
  }

  /** Of a kind that can be read no more, an old failure is nothing to repair. */
  const failureOf = (kind: Kind) =>
    knownType && !collectable.has(kind) ? undefined : failures.get(kind);
  const unread = KINDS.filter((kind) => failureOf(kind) !== undefined);
  const reason = oneReason(unread.flatMap((kind) => failureOf(kind) ?? []));

  const state = deviceStatus(data);
  const facts = data.state.facts;

  const identity: KeyValueItem[] = [
    { label: 'Address', value: data.address || null, mono: true },
    {
      label: 'Connection',
      value: `${TRANSPORT_LABEL[data.transport]}${data.port == null ? '' : ` · port ${data.port}`}`,
    },
    {
      label: 'Device type',
      value: !profileId ? null : missingProfile ? (
        <span className={styles.warnText}>{profileId} — not installed in this build</span>
      ) : (
        `${profileName(profileId)}${effectiveProfile(data)?.detected ? ' (detected)' : ''}`
      ),
    },
    { label: 'Site', value: data.site || null },
    { label: 'Role', value: data.role || null },
    { label: 'Tags', value: data.tags.length > 0 ? data.tags.join(', ') : null },
    {
      label: 'Credential',
      value: data.credential_id
        ? (credentials.data?.find((row) => row.id === data.credential_id)?.name ?? data.credential_id)
        : null,
    },
    {
      label: 'Jump host',
      value: data.jump_device_id ? <JumpHost id={data.jump_device_id} /> : null,
    },
    { label: 'Protected', value: data.protected ? 'Yes — changes need approval' : 'No' },
  ];

  const reachability: KeyValueItem[] = [
    { label: 'Last seen', value: data.state.last_seen ? <TimeAgo at={data.state.last_seen} /> : null },
    { label: 'Last checked', value: data.state.last_checked ? <TimeAgo at={data.state.last_checked} /> : null },
    {
      label: 'Round trip',
      value: data.state.rtt_ms == null ? null : `${data.state.rtt_ms.toFixed(1)} ms`,
    },
    { label: 'Monitoring', value: data.monitor.enabled ? `Every ${formatDuration(data.monitor.interval_s * 1000)}` : 'Off' },
    { label: 'Added', value: <TimeAgo at={data.created_at} /> },
  ];

  const hardware: KeyValueItem[] = [
    { label: 'Host name', value: facts?.hostname || null, mono: true },
    { label: 'Vendor', value: facts?.vendor || null },
    { label: 'Model', value: facts?.model || null, mono: true },
    { label: 'Operating system', value: facts?.os || null },
    { label: 'Version', value: facts?.os_version || null, mono: true },
    { label: 'Serial number', value: facts?.serial || null, mono: true },
    // Where a switch has no number that anybody could look a warranty up by,
    // this is what is printed on it.
    ...(facts?.extra?.base_mac
      ? [{ label: 'Address of the box', value: facts.extra.base_mac, mono: true }]
      : []),
    {
      label: 'Uptime',
      value: facts?.uptime_s == null ? null : formatDuration(facts.uptime_s * 1000),
    },
  ];

  return (
    <Page>
      <div className={styles.header}>
        <div className={styles.headRow}>
        <div className={styles.identity}>
          {/* The shell's header already carries the page's h1; this is the
              device's identity block, so it is one level down. */}
          <h2 className={styles.title}>{data.name}</h2>
          {data.lab && <LabPill />}
          <StatusPill tone={state.tone}>{state.label}</StatusPill>
          {data.protected && <Badge tone="maint" variant="outline">Protected</Badge>}
        </div>
        <div className={styles.actions}>
          <Button
            icon={Plug}
            loading={runTest.isPending}
            disabled={data.transport === 'none'}
            onClick={() => void onTest()}
          >
            Test
          </Button>
          <Button
            variant="primary"
            icon={RefreshCw}
            loading={collect.starting || collect.running}
            disabled={!canCollect(data)}
            onClick={() => collect.start([data.id])}
          >
            Collect
          </Button>
          <DropdownMenu
            aria-label="More device actions"
            placement="bottom-end"
            trigger={<IconButton aria-label="More device actions" icon={Ellipsis} />}
            items={[
              { label: 'Edit device…', icon: Pencil, onSelect: () => setEditing(true) },
              ...(canBackUp
                ? [
                    {
                      label: 'Back up its configuration',
                      icon: Archive,
                      disabled: data.transport === 'none',
                      onSelect: () => backup.start([data.id]),
                    } as const,
                  ]
                : []),
              { type: 'separator' },
              {
                label: 'Delete device…',
                icon: Trash,
                tone: 'danger',
                onSelect: () => void onDelete(),
              },
            ]}
          />
        </div>
        </div>
        <div className={styles.subtitle}>
          <span className="mono">{data.address || EMPTY}</span>
          <span className={styles.dot}>{TRANSPORT_LABEL[data.transport]}</span>
          {data.site && <span className={styles.dot}>{data.site}</span>}
          {data.role && <span className={styles.dot}>{data.role}</span>}
          {profileId && <span className={styles.dot}>{profileName(profileId)}</span>}
        </div>
      </div>

      {data.state.last_error && (
        <p className={styles.error}>
          <strong>Last error:</strong> {data.state.last_error}
        </p>
      )}

      <CollectBanner collection={collect} />

      {unread.length > 0 && tab === 'summary' && (
        <p className={styles.unread}>
          <span>
            <strong>The last read failed for:</strong>{' '}
            {unread.map((kind) => KIND_LABEL[kind]).join(', ')}.
            {reason && (
              <>
                {' '}
                Tried <TimeAgo at={reason.at} /> over{' '}
                {SOURCE_LABEL[reason.source] ?? reason.source}: {reason.message}.
              </>
            )}
          </span>
          <Button size="sm" onClick={() => setTab('data')}>
            See why
          </Button>
        </p>
      )}

      <Tabs
        id="device"
        aria-label="Device"
        tabs={TABS}
        value={tab}
        onChange={(next) => {
          setTab(next);
          setOpenKind(null);
        }}
      />

      {tab === 'summary' && (
        <TabPanel tabs="device" value="summary" className={styles.tabBody}>
          {runTest.isPending && (
            <div className={styles.testSlot}>
              <TestResultPending />
            </div>
          )}
          {!runTest.isPending && test && (
            <div className={styles.testSlot}>
              <TestResult result={test} profileName={profileName} />
            </div>
          )}

          <div className={styles.panels}>
            <Panel title="Device">
              <KeyValue items={identity} />
            </Panel>
            <Panel title="Reachability">
              <KeyValue items={reachability} />
            </Panel>
            <Panel
              title="Hardware and software"
              actions={
                data.state.facts_at ? (
                  <span className={styles.freshness}>
                    read <TimeAgo at={data.state.facts_at} />
                  </span>
                ) : undefined
              }
            >
              {facts ? (
                <KeyValue items={hardware} />
              ) : (
                <NeverCollected
                  kind="facts"
                  failure={failureOf('facts')}
                  absence={absences.get('facts')}
                  collectable={collectable.has('facts')}
                  knownType={knownType}
                  onCollect={() => collect.start([data.id], ['facts'])}
                />
              )}
            </Panel>
            <HealthPanel deviceId={data.id} />
            <div className={styles.wide}>
              <NeighboursPanel
                deviceId={data.id}
                kind="neighbors"
                failure={failureOf('neighbors')}
                absence={absences.get('neighbors')}
                collectable={collectable.has('neighbors')}
                knownType={knownType}
                onCollect={() => collect.start([data.id], ['neighbors'])}
              />
            </div>
          </div>
        </TabPanel>
      )}

      {tab === 'interfaces' && (
        <TabPanel tabs="device" value="interfaces" className={styles.tabBody}>
          <CollectedKind
            deviceId={data.id}
            kind="interfaces"
            failure={failureOf('interfaces')}
            absence={absences.get('interfaces')}
            collectable={collectable.has('interfaces')}
            knownType={knownType}
            onCollect={() => collect.start([data.id], ['interfaces'])}
            onRowActivate={(row) => setOpenInterface(row as Interface)}
            fill
          />
          <InterfaceDrawer
            open={openInterface !== null}
            row={openInterface}
            deviceId={data.id}
            onClose={() => setOpenInterface(null)}
          />
        </TabPanel>
      )}

      {tab === 'data' && openKind === null && (
        <TabPanel tabs="device" value="data" className={styles.tabBody}>
          <Toolbar>
            <span className={styles.freshness}>
              Everything Nocturne has read from this device.
              {data.transport === 'none'
                ? data.monitor.snmp
                  ? ' It has no login, so this is what its SNMP agent says.'
                  : ' It has neither a login nor SNMP, so there is nothing to read it over.'
                : profile
                  ? ` ${profile.name}${data.monitor.snmp ? ' and its SNMP agent' : ''} can read ${
                      collectable.size === KINDS.length
                        ? `all ${KINDS.length} kinds`
                        : `${formatCount(collectable.size)} of the ${KINDS.length} kinds`
                    }.`
                  : missingProfile
                    ? ` Its device type “${profileId}” is not installed, so what it can read is unknown.`
                    : ' Its device type has not been worked out yet.'}
            </span>
            <ToolbarSpacer />
            <Button
              icon={RefreshCw}
              loading={collect.starting || collect.running}
              disabled={!canCollect(data)}
              onClick={() => collect.start([data.id])}
            >
              Collect everything
            </Button>
          </Toolbar>
          <div className={styles.kinds}>
            {KINDS.map((kind) => (
              <KindCard
                key={kind}
                kind={kind}
                status={collected.get(kind)}
                failure={failureOf(kind)}
                absence={absences.get(kind)}
                collectable={collectable.has(kind)}
                knownType={knownType}
                busy={collect.running}
                onCollect={() => collect.start([data.id], [kind])}
                onOpen={() => setOpenKind(kind)}
              />
            ))}
          </div>
        </TabPanel>
      )}

      {tab === 'data' && openKind !== null && (
        <TabPanel tabs="device" value="data" className={styles.tabBody}>
          <Toolbar>
            <Button size="sm" icon={ArrowLeft} onClick={() => setOpenKind(null)}>
              All data
            </Button>
            <span className={styles.freshness}>{KIND_LABEL[openKind]}</span>
            <ToolbarSpacer />
            <Button
              size="sm"
              icon={RefreshCw}
              loading={collect.running}
              onClick={() => collect.start([data.id], [openKind])}
            >
              Collect this
            </Button>
          </Toolbar>
          <CollectedKind
            deviceId={data.id}
            kind={openKind}
            failure={failureOf(openKind)}
            absence={absences.get(openKind)}
            collectable={collectable.has(openKind)}
            knownType={knownType}
            onCollect={() => collect.start([data.id], [openKind])}
            fill
          />
        </TabPanel>
      )}

      {tab === 'notes' && (
        <TabPanel tabs="device" value="notes" className={styles.tabBody}>
          <Notes device={data} />
        </TabPanel>
      )}

      <DeviceDrawer
        open={editing}
        device={data}
        devices={inventory.data ?? []}
        onClose={() => setEditing(false)}
      />
    </Page>
  );
}

/** The jump host's name, so the page does not show a bare id. */
function JumpHost({ id }: { id: string }) {
  const device = useRpc<DeviceRow>('devices.get', { id });
  return <>{device.data?.name ?? id}</>;
}

interface MissingProps {
  kind: Kind;
  /** `page` centres it in a whole tab; `compact` fits inside a panel. */
  size?: 'page' | 'compact';
  /** The last attempt to read it, when that failed. */
  failure?: CollectFailure;
  /** That the device was asked for it and has none. */
  absence?: CollectAbsence;
  /** The device's type defines steps for this kind. */
  collectable: boolean;
  /** The device's type is known at all. */
  knownType: boolean;
  onCollect?: () => void;
}

/**
 * Why there is nothing here: never collected, a device that was asked and has
 * none, or a device type that has no way to read this at all. The three are
 * different and the user is told which.
 */
function NeverCollected({
  kind,
  failure,
  absence,
  collectable,
  knownType,
  onCollect,
  size = 'compact',
}: MissingProps) {
  if (knownType && !collectable) {
    return (
      <EmptyState
        size={size}
        icon={CircleAlert}
        title={`${KIND_LABEL[kind]} cannot be read from this device`}
        description={`Its device type has no command for ${KIND_LABEL[kind].toLowerCase()} that Nocturne could log in to run, and it is not read over SNMP. Settings → Device types says what each type can read.`}
      />
    );
  }
  if (failure) {
    return (
      <div className={styles.failed}>
        <ReadTrouble failure={failure} />
        {onCollect && (
          <Button size="sm" variant="primary" icon={RefreshCw} onClick={onCollect}>
            Try again
          </Button>
        )}
      </div>
    );
  }
  if (absence) {
    return (
      <EmptyState
        size={size}
        icon={Database}
        title={`The device has no ${KIND_LABEL[kind].toLowerCase()} to give`}
        description={<Absent absence={absence} />}
        action={
          onCollect && (
            <Button size="sm" icon={RefreshCw} onClick={onCollect}>
              Ask again
            </Button>
          )
        }
      />
    );
  }
  return (
    <EmptyState
      size={size}
      icon={Database}
      title={`${KIND_LABEL[kind]} ${KIND_PLURAL[kind] ? 'have' : 'has'} never been collected`}
      description={KIND_DESCRIPTION[kind]}
      action={
        onCollect && (
          <Button size="sm" variant="primary" icon={RefreshCw} onClick={onCollect}>
            Collect {KIND_LABEL[kind].toLowerCase()}
          </Button>
        )
      }
    />
  );
}

interface CollectedKindProps extends MissingProps {
  deviceId: string;
  fill?: boolean;
  onRowActivate?: (row: unknown) => void;
}

/** One kind as a table, with the state that says why it is not there. */
function CollectedKind({
  deviceId,
  kind,
  failure,
  absence,
  collectable,
  knownType,
  onCollect,
  fill,
  onRowActivate,
}: CollectedKindProps) {
  const stored = useRpc<Stored | null>(
    'collect.get',
    { id: deviceId, kind },
    { invalidateOn: ['collect.updated'] },
  );

  if (stored.isError) {
    return (
      <ErrorState
        size="compact"
        title={`${KIND_LABEL[kind]} could not be read from the database`}
        error={stored.error}
        onRetry={() => void stored.refetch()}
      />
    );
  }
  if (stored.isPending) return <Skeleton height={fill ? 260 : 140} shape="block" />;
  if (!stored.data) {
    return (
      <NeverCollected
        kind={kind}
        failure={failure}
        absence={absence}
        size={fill ? 'page' : 'compact'}
        collectable={collectable}
        knownType={knownType}
        onCollect={onCollect}
      />
    );
  }

  const rows = stored.data.rows;
  return (
    <>
      <div className={styles.freshness}>
        <span>
          Read <TimeAgo at={stored.data.collected_at} />
        </span>
        <span>over {SOURCE_LABEL[stored.data.source] ?? stored.data.source}</span>
        <span>
          {formatCount(rows.length)} row{rows.length === 1 ? '' : 's'}
        </span>
        <span className={styles.spacer} />
        {onCollect && (
          <Button size="sm" variant="ghost" icon={RefreshCw} onClick={onCollect}>
            Collect again
          </Button>
        )}
      </div>
      <ReadTrouble
        failure={failure}
        absence={absence}
        missing={stored.data.missing}
        kept={stored.data.kept}
      />
      <div className={fill ? styles.fill : undefined}>
        <KindTable
          kind={kind}
          rows={rows}
          id={`device-${kind}`}
          fill={fill}
          onRowActivate={onRowActivate}
          empty={
            <EmptyState
              size="compact"
              icon={Database}
              title={`The device reported no ${KIND_LABEL[kind].toLowerCase()}`}
              description="The read succeeded; the table itself is empty on the device."
            />
          }
        />
      </div>
    </>
  );
}

/** A card per kind on the Data tab: its age, its size, and what to do about it. */
function KindCard({
  kind,
  status,
  failure,
  absence,
  collectable,
  knownType,
  busy,
  onCollect,
  onOpen,
}: {
  kind: Kind;
  status: KindStatus | undefined;
  failure: CollectFailure | undefined;
  /** What the device said when it was asked and has no such thing. */
  absence: CollectAbsence | undefined;
  collectable: boolean;
  knownType: boolean;
  busy: boolean;
  onCollect: () => void;
  onOpen: () => void;
}) {
  const unsupported = knownType && !collectable;
  const state = status ? 'present' : unsupported ? 'unsupported' : 'missing';

  return (
    <div className={styles.kind} data-state={state}>
      <div className={styles.kindHead}>
        <h3 className={styles.kindName}>{KIND_LABEL[kind]}</h3>
        {status && (
          <span className={styles.kindCount}>
            {formatCount(status.rows)} row{status.rows === 1 ? '' : 's'}
          </span>
        )}
      </div>

      {status ? (
        <p className={styles.kindText}>
          Read <TimeAgo at={status.collected_at} /> over{' '}
          {SOURCE_LABEL[status.source] ?? status.source}.
        </p>
      ) : unsupported ? (
        <p className={styles.kindText}>It cannot be read from this device.</p>
      ) : absence && !failure ? (
        <Absent absence={absence} />
      ) : (
        <p className={styles.kindText}>
          {failure ? KIND_DESCRIPTION[kind] : `Never collected. ${KIND_DESCRIPTION[kind]}`}
        </p>
      )}
      <ReadTrouble
        failure={failure}
        absence={status && absence}
        missing={status?.missing}
      />

      <div className={styles.kindFoot}>
        {status && (
          <Button size="sm" onClick={onOpen}>
            Open
          </Button>
        )}
        {!unsupported && (
          <Button
            size="sm"
            variant={status ? 'ghost' : 'secondary'}
            icon={RefreshCw}
            loading={busy}
            onClick={onCollect}
          >
            {status ? 'Collect again' : 'Collect'}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Processor, memory and temperature, when the device was read for them. */
function HealthPanel({ deviceId }: { deviceId: string }) {
  const stored = useRpc<Stored | null>(
    'collect.get',
    { id: deviceId, kind: 'health' },
    { invalidateOn: ['collect.updated'] },
  );
  const health = stored.data?.rows[0] as Health | undefined;

  return (
    <Panel
      title="Health"
      actions={
        stored.data ? (
          <span className={styles.freshness}>
            read <TimeAgo at={stored.data.collected_at} />
          </span>
        ) : undefined
      }
    >
      {stored.isPending ? (
        <Skeleton height={72} shape="block" />
      ) : !health ? (
        <EmptyState
          size="compact"
          icon={Database}
          title="No health data"
          description="Processor, memory and temperature appear here once this device has been collected from."
        />
      ) : (
        <div className={styles.gauges}>
          <Gauge label="Processor" percent={health.cpu_pct} text={formatPercent(health.cpu_pct)} />
          <Gauge
            label="Memory"
            percent={
              health.memory_used != null && health.memory_total
                ? (health.memory_used / health.memory_total) * 100
                : null
            }
            text={
              health.memory_used == null
                ? EMPTY
                : health.memory_total == null
                  ? formatBytes(health.memory_used)
                  : `${formatBytes(health.memory_used)} of ${formatBytes(health.memory_total)}`
            }
          />
          <Gauge
            label="Temperature"
            percent={null}
            text={health.temperature_c == null ? EMPTY : `${health.temperature_c.toFixed(1)} °C`}
          />
        </div>
      )}
    </Panel>
  );
}

/** A level the device reported. A level it did not report shows no bar at all. */
function Gauge({
  label,
  percent,
  text,
}: {
  label: string;
  percent: number | null | undefined;
  text: string;
}) {
  const tone = percent == null ? 'idle' : percent >= 90 ? 'crit' : percent >= 75 ? 'warn' : 'ok';
  return (
    <div>
      <KeyValue layout="stacked" items={[{ label, value: text }]} />
      {percent != null && (
        <ProgressBar
          kind="meter"
          size="sm"
          tone={tone}
          value={percent}
          max={100}
          aria-label={label}
          valueText={formatPercent(percent)}
        />
      )}
    </div>
  );
}

/** What this device sees on its ports. */
function NeighboursPanel({
  deviceId,
  failure,
  absence,
  collectable,
  knownType,
  onCollect,
}: MissingProps & { deviceId: string }) {
  const stored = useRpc<Stored | null>(
    'collect.get',
    { id: deviceId, kind: 'neighbors' },
    { invalidateOn: ['collect.updated'] },
  );

  return (
    <Panel
      title="Neighbours"
      padding="none"
      actions={
        stored.data ? (
          <span className={styles.freshness}>
            read <TimeAgo at={stored.data.collected_at} />
          </span>
        ) : undefined
      }
    >
      {stored.isPending ? (
        <Skeleton height={120} shape="block" />
      ) : !stored.data ? (
        <div className={failure ? styles.inPanel : undefined}>
          <NeverCollected
            kind="neighbors"
            failure={failure}
            absence={absence}
            collectable={collectable}
            knownType={knownType}
            onCollect={onCollect}
          />
        </div>
      ) : (
        <>
          {(failure || absence || stored.data.missing) && (
            <div className={styles.inPanel}>
              <ReadTrouble
                failure={failure}
                absence={absence}
                missing={stored.data.missing}
              />
            </div>
          )}
          <KindTable
            kind="neighbors"
            rows={stored.data.rows}
            id="device-neighbors"
            maxHeight={280}
            empty={
              <EmptyState
                size="compact"
                icon={Network}
                title="No neighbours were reported"
                description="The device answered, but it sees nothing on its ports over CDP or LLDP."
              />
            }
          />
        </>
      )}
    </Panel>
  );
}

/** Free text about the device, saved to `devices.update`. */
function Notes({ device }: { device: DeviceRow }) {
  const [text, setText] = useState(device.notes);
  const [savedAt, setSavedAt] = useState<number | null>(null);
  useEffect(() => setText(device.notes), [device.id, device.notes]);

  const save = useRpcMutation<DeviceRow, DeviceUpdateParams>('devices.update', {
    invalidates: ['devices.'],
    errorToast: 'The note was not saved',
  });

  const dirty = text !== device.notes;

  return (
    <div className={styles.notes}>
      <Textarea
        rows={12}
        aria-label={`Notes about ${device.name}`}
        placeholder="Anything the next person on shift should know about this device."
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <div className={styles.notesFoot}>
        <Button
          variant="primary"
          loading={save.isPending}
          disabled={!dirty}
          onClick={() =>
            save.mutate(
              { id: device.id, notes: text },
              { onSuccess: () => setSavedAt(Date.now()) },
            )
          }
        >
          Save note
        </Button>
        {dirty ? (
          <span className={styles.saved}>Not saved yet.</span>
        ) : savedAt ? (
          <span className={styles.saved}>
            Saved <TimeAgo at={savedAt} />.
          </span>
        ) : null}
      </div>
    </div>
  );
}
