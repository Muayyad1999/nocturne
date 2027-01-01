/**
 * IPAM — the plan, the network, and the difference between them.
 *
 * The whole screen is built on one distinction the backend's author made in
 * the data model and refuses to blur: a **record** is what a person wrote
 * down, an **observation** is what a device said, and nothing turns one into
 * the other by itself (`crates/nocturne-ipam/NOTES.md`,
 * `api/types/ipam.ts`). So:
 *
 * * a block with `source: "discovered"` is labelled as nobody's plan, and
 *   shows the interface it was inferred from rather than a bare badge;
 * * the address grid does not know "free" and "used": the empty state reads
 *   "no record, nothing seen", beside the engine's own note about what that
 *   does and does not mean, and beside what was actually collected;
 * * an address has holders, from when until when, and the drawer says who had
 *   it on a given afternoon, or that nobody was looking then;
 * * disagreements are shown as disagreements, with both sides and the
 *   evidence, and nothing offers to resolve one;
 * * reconciliation leads with coverage — "nobody looked" and "it is not there"
 *   are different sentences — and prints the engine's `refused` list, which is
 *   why there is no button on this screen that makes one of those decisions.
 *
 * The one write that turns evidence into records is `ipam.learn`, which
 * previews first; it is offered as an explicit act, in the reconciliation tab,
 * with the list of what it would create.
 *
 * IPAM is a feature crate, so this build may not have it: the screen asks
 * `app.methods` once and says so in a sentence rather than showing controls
 * that fail.
 */

import {
  FileUp,
  Layers,
  Network,
  Plus,
  RotateCw,
  ScanSearch,
  Search,
  ShieldAlert,
  Wand2,
} from 'lucide-react';
import { useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import { useSearchParams } from 'react-router';
import type {
  Address,
  Conflict,
  ImportResult,
  PrefixRow,
  SplitResult,
  VlanRow,
} from '@/api/types/ipam';
import { registerCommand } from '@/app/CommandPalette/commands';
import { destination } from '@/app/destinations';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { useStatusItem } from '@/app/StatusBar';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Splitter } from '@/design/Splitter';
import { TabPanel, Tabs, type TabItem } from '@/design/Tabs';
import { toast } from '@/design/Toast';
import { Toolbar } from '@/design/Toolbar';
import { Tooltip } from '@/design/Tooltip';
import { cx } from '@/lib/cx';
import { formatCount, plural } from '@/lib/format';
import { AddressDetail } from './AddressDetail';
import { AddressDialog, type AddressDialogMode } from './AddressDialog';
import { rangeText } from './addresses';
import { Conflicts, PutAsideList } from './Conflicts';
import {
  useAddress,
  useCanPing,
  useConflicts,
  useDeleteAddress,
  useConfirmClock,
  useDeletePrefix,
  useUndoClock,
  useDeleteVlan,
  useDevices,
  useDismissConflict,
  useExport,
  useHere,
  useImport,
  useIpamInstalled,
  useLabNames,
  useLearn,
  usePrefix,
  usePrefixes,
  useReconcile,
  useReopenConflict,
  useReread,
  useReserveAddress,
  useSaveAddress,
  useSavePrefix,
  useSaveVlan,
  useSearch,
  useSplitPrefix,
  useSummary,
  useSync,
  useVlans,
  type AddressKey,
} from './data';
import type { FactField } from './block-facts';
import { FreeSpaceDialog } from './FreeSpaceDialog';
import styles from './ipam.module.css';
import { LearnDialog } from './LearnDialog';
import { pingSources } from './ping';
import { PrefixDialog } from './PrefixDialog';
import { PrefixPanel } from './PrefixPanel';
import { PrefixTree, treeEmptyText } from './PrefixTree';
import { PutAsideDialog } from './PutAsideDialog';
import { asideText } from './put-aside';
import { Reconcile } from './Reconcile';
import { ClockStrip } from './ClockStrip';
import { RereadStrip } from './RereadStrip';
import { tablesText } from './reread';
import { SearchPanel } from './SearchPanel';
import { SplitDialog } from './SplitDialog';
import { TransferDialog, type TransferKind } from './TransferDialog';
import {
  ancestorsOf,
  groupPrefixes,
  labIdOf,
  siteLabel,
  sitesOf,
  visibleRows,
  type Group,
  type LabNames,
} from './tree';
import { useNowFor } from './useNowFor';
import { VlanDialog } from './VlanDialog';
import { Vlans } from './Vlans';

const { label: areaLabel, icon: areaIcon } = destination('ipam');

const TABS: readonly TabItem[] = [
  { id: 'prefixes', label: 'Blocks', icon: Network },
  { id: 'vlans', label: 'VLANs', icon: Layers },
  { id: 'conflicts', label: 'Conflicts', icon: ShieldAlert },
  { id: 'reconcile', label: 'Reconcile', icon: ScanSearch },
];

type Tab = 'prefixes' | 'vlans' | 'conflicts' | 'reconcile';

function isTab(value: string | null): value is Tab {
  return value === 'prefixes' || value === 'vlans' || value === 'conflicts' || value === 'reconcile';
}

export default function IpamPage() {
  const installed = useIpamInstalled();
  if (installed === undefined) return <Loading />;
  if (!installed) return <NotInstalled />;
  return <Ipam />;
}

function Loading() {
  usePageHeader({ title: areaLabel });
  return (
    <Page>
      <Skeleton width={320} />
      <Skeleton shape="block" height={32} />
      <Skeleton shape="block" height={360} />
    </Page>
  );
}

function NotInstalled() {
  usePageHeader({ title: areaLabel });
  return (
    <Page>
      <EmptyState
        icon={areaIcon}
        title="IPAM is not in this build"
        description="This copy of Nocturne was assembled without the address-management feature, so there are no blocks, addresses or VLANs to keep. Nothing else is affected."
      />
    </Page>
  );
}

/** What the form of an address was opened for. */
interface AddressForm {
  mode: AddressDialogMode;
  ip: string;
  count: number;
  address: Address | null;
  prefixId: string | null;
  cidr: string | null;
  scope: string;
}

/** How old what this screen shows is. By itself, because its clock ticks every second at first. */
function TablesRead({ oldest, newest }: { oldest: number | null; newest: number | null }) {
  const now = useNowFor(newest);
  return tablesText(oldest, newest, now);
}

const NO_ROWS: readonly PrefixRow[] = [];

function keyOf(address: AddressKey | null): string | null {
  return address === null ? null : `${address.scope} ${address.ip}`;
}

function Ipam() {
  const [params, setParams] = useSearchParams();
  const tab: Tab = isTab(params.get('tab')) ? (params.get('tab') as Tab) : 'prefixes';
  const ip = params.get('address');
  const ipScope = params.get('scope') ?? '';
  /** The address whose drawer is open. In the link, so that others can lead here. */
  const opened = useMemo<AddressKey | null>(
    () => (ip === null || ip === '' ? null : { ip, scope: ipScope }),
    [ip, ipScope],
  );

  const [site, setSite] = useState('');
  const [query, setQuery] = useState('');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  /** Which of the two panes is on screen where there is room for one. */
  const [narrow, setNarrow] = useState<'list' | 'block'>('list');
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  /** A block that was opened from elsewhere and has to be seen in the list. */
  const [reveal, setReveal] = useState<string | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const openedHere = useRef<string | null>(null);

  /**
   * Everything the link of this screen holds, changed at once: of two changes
   * in one press the second would put back what the first has taken out.
   */
  const go = (next: { tab?: Tab; address?: AddressKey | null }) => {
    const copy = new URLSearchParams(params);
    if (next.tab !== undefined) {
      if (next.tab === 'prefixes') copy.delete('tab');
      else copy.set('tab', next.tab);
    }
    if (next.address !== undefined) {
      openedHere.current = keyOf(next.address);
      copy.delete('address');
      copy.delete('scope');
      if (next.address !== null) {
        copy.set('address', next.address.ip);
        if (next.address.scope !== '') copy.set('scope', next.address.scope);
      }
    }
    setParams(copy, { replace: true });
  };

  // --------------------------------------------------------------- the reads

  const summary = useSummary();
  const prefixes = usePrefixes(useMemo(() => ({ ...(site ? { site } : {}) }), [site]));
  const rows = prefixes.data ?? NO_ROWS;
  const labNames = useLabNames(rows);
  const devices = useDevices();
  const detail = usePrefix(selectedId);
  const search = useSearch(query);
  const openedDetail = useAddress(opened);
  const reread = useReread();
  const here = useHere();
  const can = useCanPing();

  // -------------------------------------------------------------- the writes

  const savePrefix = useSavePrefix();
  const deletePrefix = useDeletePrefix();
  const confirmClock = useConfirmClock();
  const undoClock = useUndoClock();
  const splitPrefix = useSplitPrefix();
  const saveAddress = useSaveAddress();
  const reserveAddress = useReserveAddress();
  const deleteAddress = useDeleteAddress();
  const saveVlan = useSaveVlan();
  const deleteVlan = useDeleteVlan();
  const sync = useSync();
  const learn = useLearn();
  const importCsv = useImport();
  const dismiss = useDismissConflict();
  const reopen = useReopenConflict();

  // ---------------------------------------------------------- dialog state

  const [prefixDialog, setPrefixDialog] = useState<{
    open: boolean;
    prefix: PrefixRow | null;
    cidr: string;
    site: string;
    /** The field the form opens at, when it was opened to answer one question. */
    field?: FactField;
  }>({ open: false, prefix: null, cidr: '', site: '' });
  const [addressForm, setAddressForm] = useState<AddressForm | null>(null);
  const [splitting, setSplitting] = useState(false);
  const [freeSpace, setFreeSpace] = useState(false);
  const [aside, setAside] = useState<Conflict | null>(null);
  const [transfer, setTransfer] = useState<{
    open: boolean;
    tab: 'import' | 'export';
    kind: TransferKind;
    text: string;
    includeObserved: boolean;
  }>({ open: false, tab: 'import', kind: 'prefixes', text: '', includeObserved: false });
  const [learning, setLearning] = useState<{ open: boolean; includeArp: boolean }>({
    open: false,
    includeArp: false,
  });
  const [vlanDialog, setVlanDialog] = useState<{ open: boolean; row: VlanRow | null }>({
    open: false,
    row: null,
  });

  const exported = useExport(
    transfer.open && transfer.tab === 'export'
      ? { kind: transfer.kind, include_observed: transfer.includeObserved }
      : null,
  );

  // ------------------------------------------------------------ derived data

  const selectedPrefix = detail.data?.prefix ?? null;
  const groups = useMemo(() => groupPrefixes(rows, labNames), [rows, labNames]);
  const sites = useMemo(() => sitesOf(rows, labNames), [rows, labNames]);
  const rowsOf = (group: Group) => visibleRows(group, collapsed);

  // The first block in address order, so the panel is never empty for no
  // reason; a selection the user made always wins. While the list is being
  // read there is no first one, and a selection is not thrown away for that.
  const listed = prefixes.data !== undefined;
  useEffect(() => {
    if (!listed) return;
    if (selectedId !== null && rows.some((row) => row.id === selectedId)) return;
    setSelectedId(groups[0]?.roots[0]?.row.id ?? null);
  }, [listed, groups, rows, selectedId]);

  /** The row the drawer was opened from, shown until the whole answer is here. */
  const openedRow =
    opened !== null && opened.scope === (labIdOf(selectedPrefix?.site) === null ? '' : selectedPrefix?.site)
      ? (detail.data?.addresses.find((address) => address.ip === opened.ip) ?? null)
      : null;

  const pingFrom = useMemo(
    () =>
      pingSources({
        here,
        can,
        lab: labIdOf(selectedPrefix?.site),
        block: selectedPrefix?.devices ?? [],
        devices,
        own: [],
      }),
    [here, can.here, can.devices, selectedPrefix, devices],
  );

  // -------------------------------------------------------------- navigation

  /** Chooses a block, wherever in the list it is. */
  const showPrefix = (id: string) => {
    setSelectedId(id);
    setReveal(id);
    setNarrow('block');
    setQuery('');
    if (!rows.some((row) => row.id === id)) setSite('');
  };

  const openPrefix = (id: string) => {
    showPrefix(id);
    go({ tab: 'prefixes', address: null });
  };

  /**
   * An address with its block behind it. One that is in no block has nothing
   * behind it, so whatever is on screen stays there.
   */
  const openAddress = (address: AddressKey, prefixId: string | null) => {
    if (prefixId === null) {
      go({ address });
      return;
    }
    showPrefix(prefixId);
    go({ tab: 'prefixes', address });
  };

  const openConflict = (conflict: Conflict) => {
    const isAddress = conflict.kind === 'duplicate_ip' || conflict.kind === 'outside_any_prefix';
    if (isAddress) {
      openAddress({ ip: conflict.subject, scope: conflict.scope }, conflict.prefix_id);
      return;
    }
    const prefixId =
      conflict.prefix_id ?? conflict.involved.find((side) => side.prefix_id)?.prefix_id;
    if (prefixId) openPrefix(prefixId);
  };

  const findMac = (mac: string) => {
    setQuery(mac);
    go({ tab: 'prefixes', address: null });
  };

  // A block that was opened from elsewhere is shown in the list as well, with
  // every branch around it open.
  useEffect(() => {
    if (reveal === null || !rows.some((row) => row.id === reveal)) return;
    const above = new Set(ancestorsOf(rows, reveal));
    setCollapsed((current) =>
      [...current].some((id) => above.has(id))
        ? new Set([...current].filter((id) => !above.has(id)))
        : current,
    );
    setReveal(null);
  }, [reveal, rows]);

  // A link led here from another screen: its block is chosen when the answer
  // says which one it is.
  const openedKey = keyOf(opened);
  const openedPrefix = openedDetail.data ? (openedDetail.data.prefix?.id ?? '') : null;
  const follow = useEffectEvent((prefixId: string) => showPrefix(prefixId));
  useEffect(() => {
    if (openedKey === null || openedKey === openedHere.current || openedPrefix === null) return;
    openedHere.current = openedKey;
    if (openedPrefix !== '') follow(openedPrefix);
  }, [openedKey, openedPrefix]);

  // ---------------------------------------------------------------- actions

  const addBlock = (cidr = '', into = site) =>
    setPrefixDialog({ open: true, prefix: null, cidr, site: into });

  const runSync = () => {
    sync.mutate(
      {},
      {
        onSuccess: (result) => {
          toast.success('The stored tables were worked through again', {
            description: `No device was asked. ${tablesText(result.oldest_table, result.newest_table)}. ${plural(
              result.addresses_updated,
              'sighting',
            )} · ${plural(result.prefixes_added, 'block')} discovered · ${plural(
              result.addresses_aged_out,
              'old sighting',
            )} forgotten.`,
          });
        },
      },
    );
  };

  const toggle = (id: string, open: boolean) => {
    setCollapsed((current) => {
      const next = new Set(current);
      if (open) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const removePrefix = async (row: PrefixRow) => {
    const sure = await confirm({
      title: `Delete the record for ${row.cidr}?`,
      description:
        `Only the record goes. Child blocks are kept and hang off its parent, address records inside it point at the parent instead, and every sighting stays exactly as it was — no device is touched.` +
        (row.source === 'discovered'
          ? ' This block was discovered from a sighting, so it will be found again.'
          : ''),
      confirmLabel: 'Delete the record',
      tone: 'danger',
    });
    if (!sure) return;
    deletePrefix.mutate(
      { id: row.id },
      {
        onSuccess: (result) => {
          setSelectedId(null);
          setNarrow('list');
          toast.success(`Deleted the record for ${result.cidr}`, {
            description: `${plural(result.children_reparented, 'child block')} reparented · ${plural(
              result.addresses_repointed,
              'address record',
            )} repointed`,
          });
        },
      },
    );
  };

  const removeAddress = async (address: Address) => {
    const sure = await confirm({
      title: `Delete the record for ${address.ip}?`,
      description:
        'The record goes; every sighting of this address stays, so it may still be listed as seen on the network.',
      confirmLabel: 'Delete the record',
      tone: 'danger',
    });
    if (!sure) return;
    deleteAddress.mutate(
      { ip: address.ip, scope: address.scope },
      {
        onSuccess: (result) => {
          go({ address: null });
          toast.success(`Deleted the record for ${result.ip}`, {
            description:
              result.observations_left > 0
                ? `${plural(result.observations_left, 'sighting')} of it remain.`
                : 'Nothing has ever reported this address.',
          });
        },
      },
    );
  };

  const removeVlan = async (row: VlanRow) => {
    const sure = await confirm({
      title: `Delete the record for VLAN ${row.vid}?`,
      description:
        'Only the record goes. Devices that report this VLAN still report it, and it keeps its row here as a VLAN nobody has documented.',
      confirmLabel: 'Delete the record',
      tone: 'danger',
    });
    if (!sure) return;
    deleteVlan.mutate({ id: row.id });
  };

  const [splitResult, setSplitResult] = useState<SplitResult | null>(null);
  const [importResult, setImportResult] = useState<ImportResult | null>(null);

  const runSplit = (request: Parameters<typeof splitPrefix.mutate>[0]) => {
    splitPrefix.mutate(request, {
      onSuccess: (result) => {
        setSplitResult(result);
        if (!result.dry_run) {
          toast.success(`Created ${plural(result.created, 'block')} inside ${result.parent}`);
        }
      },
    });
  };

  const runImport = (commit: boolean) => {
    importCsv.mutate(
      { kind: transfer.kind, text: transfer.text, dry_run: !commit },
      {
        onSuccess: (result) => {
          setImportResult(result);
          if (!result.dry_run) {
            toast.success(
              `Imported ${formatCount(result.created)} new and ${formatCount(result.updated)} updated ${result.kind}`,
            );
          }
        },
      },
    );
  };

  const runLearn = (commit: boolean) => {
    learn.mutate(
      { dry_run: !commit, include_arp: learning.includeArp },
      {
        onSuccess: (plan) => {
          if (!plan.dry_run) {
            toast.success('The records were written', {
              description: `${plural(plan.created_prefixes, 'block')} · ${plural(
                plan.created_addresses,
                'address',
                'addresses',
              )} · ${plural(plan.created_vlans, 'VLAN')}`,
            });
          }
        },
      },
    );
  };

  const takeUp = (conflict: Conflict) =>
    reopen.mutate(
      { id: conflict.id },
      { onSuccess: () => toast.success(`${conflict.subject} counts again`) },
    );

  /** What was written, and what the engine had to say about it. */
  const written = (title: string, warnings: readonly string[]) => {
    if (warnings.length === 0) toast.success(title);
    else toast.warning(title, { description: `${warnings.join('. ')}.` });
  };

  const openForm = (form: Partial<AddressForm> & Pick<AddressForm, 'mode' | 'scope'>) =>
    setAddressForm({ ip: '', count: 1, address: null, prefixId: null, cidr: null, ...form });

  /** The form for the block on screen. */
  const formInBlock = (mode: AddressDialogMode, prefix: PrefixRow, at = '', count = 1) =>
    openForm({
      mode,
      ip: at,
      count,
      prefixId: prefix.id,
      cidr: prefix.cidr,
      scope: labIdOf(prefix.site) === null ? '' : (prefix.site ?? ''),
    });

  // ------------------------------------------------------------- the shell

  usePageHeader({
    title: areaLabel,
    actions: (
      <Button icon={Plus} variant="primary" onClick={() => addBlock()}>
        Add a block
      </Button>
    ),
  });

  // The one honest summary of this screen's own completeness.
  const tables = summary.data && (
    <TablesRead oldest={summary.data.oldest_table} newest={summary.data.newest_table} />
  );
  useStatusItem(
    summary.data
      ? {
          id: 'ipam.summary',
          order: 40,
          label: `${formatCount(summary.data.prefixes)} blocks · ${formatCount(
            summary.data.addresses,
          )} records · ${formatCount(summary.data.observations)} sightings`,
          tone:
            summary.data.conflicts > 0
              ? 'crit'
              : summary.data.devices_never_collected > 0
                ? 'warn'
                : 'ok',
          detail:
            summary.data.devices_never_collected > 0
              ? `${plural(summary.data.devices_never_collected, 'device')} of ${formatCount(
                  summary.data.devices_total,
                )} have never been collected from, so everything here is only that complete.`
              : 'Records are what people wrote down; sightings are what devices reported. They are counted separately.',
          onSelect: () => go({ tab: 'reconcile' }),
        }
      : null,
  );

  const runCommand = useEffectEvent(
    (id: 'search' | 'add' | 'reread' | 'sync' | 'reconcile'): void => {
      if (id === 'search') searchRef.current?.focus();
      else if (id === 'add') addBlock();
      else if (id === 'reread') reread.start();
      else if (id === 'sync') runSync();
      else go({ tab: 'reconcile' });
    },
  );
  useEffect(() => {
    const removers = [
      registerCommand({
        id: 'ipam.search',
        title: 'Search blocks, addresses and VLANs',
        group: 'IPAM',
        keywords: ['ip', 'subnet', 'prefix', 'mac', 'host'],
        shortcut: '/',
        icon: Search,
        run: () => runCommand('search'),
      }),
      registerCommand({
        id: 'ipam.add',
        title: 'Add an address block',
        group: 'IPAM',
        keywords: ['prefix', 'subnet', 'document'],
        icon: Plus,
        run: () => runCommand('add'),
      }),
      registerCommand({
        id: 'ipam.reread',
        title: 'Read the addresses from the devices again',
        group: 'IPAM',
        keywords: ['arp', 'interfaces', 'refresh', 'collect'],
        icon: RotateCw,
        run: () => runCommand('reread'),
      }),
      registerCommand({
        id: 'ipam.sync',
        title: 'Work through the stored address tables, without asking a device',
        group: 'IPAM',
        keywords: ['sync'],
        icon: RotateCw,
        run: () => runCommand('sync'),
      }),
      registerCommand({
        id: 'ipam.reconcile',
        title: 'Compare the plan with the network',
        group: 'IPAM',
        keywords: ['reconcile', 'coverage', 'drift'],
        icon: ScanSearch,
        run: () => runCommand('reconcile'),
      }),
    ];
    return () => {
      for (const remove of removers) remove();
    };
  }, []);

  // ----------------------------------------------------------------- render

  const toolbar = (
    <Toolbar className={styles.toolbar}>
      {(sites.length > 1 || site !== '') && (
        <Select
          size="sm"
          className={styles.filter}
          aria-label="Site"
          value={site}
          options={[{ value: '', label: 'Every site' }, ...sites]}
          onChange={(event) => setSite(event.target.value)}
        />
      )}
      <SearchInput
        ref={searchRef}
        size="sm"
        className={styles.search}
        aria-label="Search blocks, addresses and VLANs"
        placeholder="Address, MAC, host, tag…"
        value={query}
        onChange={(next) => {
          setQuery(next);
          // What it finds is shown where the blocks are.
          if (next.trim() !== '' && tab !== 'prefixes') go({ tab: 'prefixes' });
        }}
      />
      <span className={styles.tables}>{tables}</span>
      <Button
        size="sm"
        variant="ghost"
        icon={Wand2}
        disabled={selectedPrefix === null}
        onClick={() => setFreeSpace(true)}
      >
        Free space
      </Button>
      <Button
        size="sm"
        variant="ghost"
        icon={FileUp}
        onClick={() => setTransfer({ ...transfer, open: true })}
      >
        Import / export
      </Button>
      <Tooltip content={<>Asks every device that can answer for its addresses. {tables}</>}>
        <Button
          size="sm"
          variant="secondary"
          icon={RotateCw}
          loading={reread.running}
          onClick={() => reread.start()}
        >
          Re-read the devices
        </Button>
      </Tooltip>
    </Toolbar>
  );

  const tabs = (
    <Tabs
      id="ipam"
      className={styles.tabs}
      tabs={TABS.map((entry) =>
        entry.id === 'conflicts' && summary.data && summary.data.conflicts > 0
          ? {
              ...entry,
              badge: (
                <Badge tone="crit" variant="soft">
                  {formatCount(summary.data.conflicts)}
                </Badge>
              ),
            }
          : entry,
      )}
      value={tab}
      onChange={(next) => go({ tab: next as Tab })}
      aria-label="IPAM views"
    />
  );

  return (
    <Page flush>
      {toolbar}
      <ClockStrip
        doubt={summary.data?.clock}
        moved={summary.data?.clock_moved}
        busy={confirmClock.isPending || undoClock.isPending}
        onConfirm={() => confirmClock.mutate()}
        onUndo={() => undoClock.mutate()}
      />
      <RereadStrip reading={reread} />
      {tabs}

      <TabPanel tabs="ipam" value={tab} className={styles.body}>
        {tab === 'prefixes' && (
          <Splitter
            sized="first"
            defaultSize={600}
            minSize={360}
            maxSize={900}
            storageId="ipam.tree"
            handleLabel="Resize the block list"
            className={cx(styles.split, narrow === 'list' && query.trim() === '' && styles.atList)}
          >
            <div className={styles.treePane}>
              {prefixes.isError ? (
                <ErrorState
                  title="The blocks could not be read"
                  error={prefixes.error}
                  onRetry={() => void prefixes.refetch()}
                  size="compact"
                />
              ) : prefixes.isPending ? (
                <div className={styles.loading} aria-busy="true">
                  <Skeleton shape="block" height={28} />
                  <Skeleton shape="block" height={28} />
                  <Skeleton shape="block" height={28} />
                </div>
              ) : rows.length === 0 ? (
                <EmptyState
                  icon={Network}
                  size="compact"
                  title={site === '' ? 'No block yet' : 'No block in this site'}
                  description={treeEmptyText(rows, site !== '')}
                  action={
                    <Button variant="primary" icon={Plus} onClick={() => addBlock()}>
                      Add a block
                    </Button>
                  }
                />
              ) : (
                <PrefixTree
                  groups={groups}
                  collapsed={collapsed}
                  onToggle={toggle}
                  selected={selectedId}
                  onSelect={(id) => {
                    setSelectedId(id);
                    setReveal(null);
                    setNarrow('block');
                  }}
                  rowsOf={rowsOf}
                />
              )}
            </div>

            <div className={styles.detailPane}>
              {query.trim() !== '' ? (
                search.isPending ? (
                  <div className={styles.loading} aria-busy="true">
                    <Skeleton shape="block" height={64} />
                  </div>
                ) : search.isError ? (
                  <ErrorState
                    title="That search could not be run"
                    error={search.error}
                    onRetry={() => void search.refetch()}
                    size="compact"
                  />
                ) : search.data ? (
                  <SearchPanel
                    query={query}
                    result={search.data}
                    labNames={labNames}
                    cidrOf={(id) =>
                      (rows.find((row) => row.id === id) ??
                        search.data.prefixes.find((row) => row.id === id))?.cidr
                    }
                    onOpenPrefix={openPrefix}
                    onOpenAddress={(address) => openAddress(address, address.prefix_id)}
                    onFindMac={findMac}
                    onClear={() => setQuery('')}
                  />
                ) : null
              ) : detail.isError ? (
                <ErrorState
                  title="That block could not be read"
                  error={detail.error}
                  onRetry={() => void detail.refetch()}
                  size="compact"
                />
              ) : detail.isPending || !detail.data ? (
                selectedId === null ? (
                  <EmptyState
                    icon={Network}
                    size="compact"
                    title="Pick a block"
                    description="Its addresses, its free runs, the interfaces configured in it and what was collected about it appear here."
                  />
                ) : (
                  <div className={styles.loading} aria-busy="true">
                    <Skeleton shape="block" height={48} />
                    <Skeleton shape="block" height={160} />
                  </div>
                )
              ) : (
                <PrefixPanel
                  detail={detail.data}
                  labNames={labNames}
                  selectedAddress={openedRow?.ip ?? null}
                  onSelectAddress={(address) =>
                    go({
                      address: {
                        ip: address,
                        scope:
                          labIdOf(detail.data.prefix.site) === null
                            ? ''
                            : (detail.data.prefix.site ?? ''),
                      },
                    })
                  }
                  rereading={reread.running}
                  onReread={reread.start}
                  onBack={() => setNarrow('list')}
                  onEdit={(field) =>
                    setPrefixDialog({
                      open: true,
                      prefix: detail.data.prefix,
                      cidr: '',
                      site: '',
                      ...(field === undefined ? {} : { field }),
                    })
                  }
                  onMakeBlock={(cidr) => addBlock(cidr, detail.data.prefix.site ?? '')}
                  onSplit={() => {
                    setSplitResult(null);
                    setSplitting(true);
                  }}
                  onFreeSpace={() => setFreeSpace(true)}
                  onReserve={() => formInBlock('reserve', detail.data.prefix)}
                  onAddRecord={() => formInBlock('record', detail.data.prefix)}
                  onDelete={() => void removePrefix(detail.data.prefix)}
                />
              )}
            </div>
          </Splitter>
        )}

        {tab === 'vlans' && (
          <VlansTab
            site={site}
            labNames={labNames}
            onEdit={(row) => setVlanDialog({ open: true, row })}
            onDelete={(row) => void removeVlan(row)}
          />
        )}

        {tab === 'conflicts' && (
          <ConflictsTab
            aside={summary.data?.conflicts_dismissed ?? 0}
            onOpen={openConflict}
            onFindMac={findMac}
            onPutAside={setAside}
            onTakeUp={takeUp}
          />
        )}

        {tab === 'reconcile' && (
          <ReconcileTab
            site={site}
            labNames={labNames}
            learning={learn.isPending}
            onLearn={() => {
              setLearning({ ...learning, open: true });
              runLearn(false);
            }}
            onOpenPrefix={openPrefix}
            onOpenAddress={(address) => go({ address })}
            onWriteRecord={(address, prefixId) =>
              openForm({
                mode: 'record',
                ip: address.ip,
                scope: address.scope,
                prefixId,
                cidr: rows.find((row) => row.id === prefixId)?.cidr ?? null,
              })
            }
            onOpenConflict={openConflict}
            onFindMac={findMac}
            onPutAside={setAside}
          />
        )}
      </TabPanel>

      <AddressDetail
        target={opened}
        row={openedRow}
        labNames={labNames}
        devices={devices}
        deleting={deleteAddress.isPending}
        onClose={() => go({ address: null })}
        onEdit={({ address, prefix }) =>
          openForm({
            mode: 'record',
            ip: address.ip,
            address,
            scope: address.scope,
            prefixId: prefix?.id ?? null,
            cidr: prefix?.cidr ?? null,
          })
        }
        onDelete={(address) => void removeAddress(address)}
        onOpenPrefix={openPrefix}
        onFindMac={findMac}
        onPutAside={setAside}
        onTakeUp={takeUp}
      />

      <PutAsideDialog
        conflict={aside}
        saving={dismiss.isPending}
        error={dismiss.error}
        onClose={() => {
          setAside(null);
          dismiss.reset();
        }}
        onPutAside={(request) =>
          dismiss.mutate(request, {
            onSuccess: (conflict) => {
              setAside(null);
              dismiss.reset();
              toast.success(
                conflict.dismissed
                  ? `${conflict.subject}: ${asideText(conflict.dismissed).toLowerCase()}`
                  : `${conflict.subject} is put aside`,
                {
                  action: {
                    label: 'Undo',
                    onSelect: () => takeUp(conflict),
                  },
                },
              );
            },
          })
        }
      />

      <PrefixDialog
        open={prefixDialog.open}
        prefix={prefixDialog.prefix}
        suggestedCidr={prefixDialog.cidr}
        defaultSite={prefixDialog.site}
        startAt={prefixDialog.field}
        labNames={labNames}
        saving={savePrefix.isPending}
        error={savePrefix.error}
        saved={savePrefix.data ?? null}
        onClose={() => {
          setPrefixDialog({ open: false, prefix: null, cidr: '', site: '' });
          savePrefix.reset();
        }}
        onSave={(input) =>
          savePrefix.mutate(input, {
            onSuccess: (saved) => {
              showPrefix(saved.prefix.id);
              if (saved.warnings.length === 0) {
                setPrefixDialog({ open: false, prefix: null, cidr: '', site: '' });
                savePrefix.reset();
              }
              toast.success(
                saved.adopted
                  ? `${saved.prefix.cidr} is documented — the discovered block was adopted`
                  : saved.created
                    ? `${saved.prefix.cidr} is in the plan`
                    : `${saved.prefix.cidr} was updated`,
              );
            },
          })
        }
      />

      <AddressDialog
        open={addressForm !== null}
        mode={addressForm?.mode ?? 'record'}
        prefixId={addressForm?.prefixId ?? null}
        prefixCidr={addressForm?.cidr ?? null}
        address={addressForm?.address ?? null}
        suggestedIp={addressForm?.ip ?? ''}
        suggestedCount={addressForm?.count ?? 1}
        scope={addressForm?.scope ?? ''}
        devices={devices}
        saving={saveAddress.isPending || reserveAddress.isPending}
        error={saveAddress.error ?? reserveAddress.error}
        onClose={() => {
          setAddressForm(null);
          saveAddress.reset();
          reserveAddress.reset();
        }}
        onSave={(input) =>
          saveAddress.mutate(input, {
            onSuccess: (saved) => {
              setAddressForm(null);
              saveAddress.reset();
              written(
                saved.created
                  ? `${saved.address.ip} is documented`
                  : `The record for ${saved.address.ip} was updated`,
                saved.warnings,
              );
            },
          })
        }
        onReserve={(request) =>
          reserveAddress.mutate(request, {
            onSuccess: (saved) => {
              setAddressForm(null);
              reserveAddress.reset();
              const last = saved.addresses.at(-1) ?? saved.address;
              written(
                `${rangeText(saved.address.ip, last.ip)} ${
                  saved.addresses.length > 1 ? 'are' : 'is'
                } reserved`,
                saved.warnings,
              );
            },
          })
        }
      />

      <SplitDialog
        open={splitting}
        prefix={selectedPrefix}
        result={splitResult}
        pending={splitPrefix.isPending}
        error={splitPrefix.error}
        onClose={() => {
          setSplitting(false);
          setSplitResult(null);
          splitPrefix.reset();
        }}
        onRun={runSplit}
      />

      <FreeSpaceDialog
        prefix={freeSpace ? selectedPrefix : null}
        pingFrom={pingFrom}
        onClose={() => setFreeSpace(false)}
        onUsePrefix={(cidr) => {
          setFreeSpace(false);
          // Free space of a lab's block belongs to that lab.
          addBlock(cidr, selectedPrefix?.site ?? '');
        }}
        onReserve={(first, count) => {
          setFreeSpace(false);
          if (selectedPrefix) formInBlock('reserve', selectedPrefix, first, count);
        }}
      />

      <TransferDialog
        open={transfer.open}
        tab={transfer.tab}
        onTab={(next) => setTransfer({ ...transfer, tab: next })}
        kind={transfer.kind}
        onKind={(kind) => {
          setTransfer({ ...transfer, kind });
          setImportResult(null);
          importCsv.reset();
        }}
        text={transfer.text}
        onText={(text) => setTransfer({ ...transfer, text })}
        includeObserved={transfer.includeObserved}
        onIncludeObserved={(includeObserved) => setTransfer({ ...transfer, includeObserved })}
        preview={importResult}
        importing={importCsv.isPending}
        importError={importCsv.error}
        exported={exported.data}
        exportError={exported.error}
        onClose={() => {
          setTransfer({ ...transfer, open: false });
          setImportResult(null);
          importCsv.reset();
        }}
        onImport={runImport}
      />

      <LearnDialog
        open={learning.open}
        plan={learn.data ?? null}
        siteLabel={(site) => siteLabel(site, labNames) ?? 'no site'}
        includeArp={learning.includeArp}
        onIncludeArp={(includeArp) => {
          setLearning({ ...learning, includeArp });
          learn.mutate({ dry_run: true, include_arp: includeArp });
        }}
        pending={learn.isPending}
        error={learn.error}
        onClose={() => {
          setLearning({ ...learning, open: false });
          learn.reset();
        }}
        onRun={runLearn}
      />

      <VlanDialog
        open={vlanDialog.open}
        row={vlanDialog.row}
        defaultSite={site}
        labNames={labNames}
        prefixes={rows}
        saving={saveVlan.isPending}
        error={saveVlan.error}
        onClose={() => {
          setVlanDialog({ open: false, row: null });
          saveVlan.reset();
        }}
        onSave={(input) =>
          saveVlan.mutate(input, {
            onSuccess: (row) => {
              setVlanDialog({ open: false, row: null });
              saveVlan.reset();
              toast.success(`VLAN ${row.vid} is documented`);
            },
          })
        }
      />
    </Page>
  );
}

// ---------------------------------------------------------------------- tabs

// Each tab is its own component, so that its read starts when it is opened.

function VlansTab({
  site,
  labNames,
  onEdit,
  onDelete,
}: {
  site: string;
  labNames: LabNames;
  onEdit: (row: VlanRow | null) => void;
  onDelete: (row: VlanRow) => void;
}) {
  const vlans = useVlans(site);
  if (vlans.isError) {
    return (
      <div className={styles.pane}>
        <ErrorState
          title="The VLANs could not be read"
          error={vlans.error}
          onRetry={() => void vlans.refetch()}
          size="compact"
        />
      </div>
    );
  }
  return (
    <div className={styles.pane}>
      <Vlans
        rows={vlans.data ?? []}
        labNames={labNames}
        loading={vlans.isPending}
        onEdit={onEdit}
        onDelete={onDelete}
      />
    </div>
  );
}

function ConflictsTab({
  aside,
  onOpen,
  onFindMac,
  onPutAside,
  onTakeUp,
}: {
  /** How many are put aside. */
  aside: number;
  onOpen: (conflict: Conflict) => void;
  onFindMac: (mac: string) => void;
  onPutAside: (conflict: Conflict) => void;
  onTakeUp: (conflict: Conflict) => void;
}) {
  const conflicts = useConflicts();
  return (
    <div className={styles.scroll}>
      {conflicts.isError ? (
        <ErrorState
          title="The conflicts could not be read"
          error={conflicts.error}
          onRetry={() => void conflicts.refetch()}
          size="compact"
        />
      ) : conflicts.isPending ? (
        <div className={styles.loading} aria-busy="true">
          <Skeleton shape="block" height={96} />
          <Skeleton shape="block" height={96} />
        </div>
      ) : (
        <>
          <Conflicts
            conflicts={conflicts.data}
            onOpenSubject={onOpen}
            onFindMac={onFindMac}
            onPutAside={onPutAside}
          />
          <PutAsideList count={aside} onOpenSubject={onOpen} onTakeUp={onTakeUp} />
        </>
      )}
    </div>
  );
}

function ReconcileTab({
  site,
  labNames,
  ...rest
}: {
  site: string;
  labNames: LabNames;
  learning: boolean;
  onLearn: () => void;
  onOpenPrefix: (id: string) => void;
  onOpenAddress: (address: AddressKey) => void;
  onWriteRecord: (address: AddressKey, prefixId: string | null) => void;
  onOpenConflict: (conflict: Conflict) => void;
  onFindMac: (mac: string) => void;
  onPutAside: (conflict: Conflict) => void;
}) {
  const reconcile = useReconcile(site);
  return (
    <div className={styles.pane}>
      {reconcile.isError ? (
        <ErrorState
          title="The plan and the network could not be compared"
          error={reconcile.error}
          onRetry={() => void reconcile.refetch()}
          size="compact"
        />
      ) : reconcile.isPending ? (
        <div className={styles.loading} aria-busy="true">
          <Skeleton shape="block" height={120} />
          <Skeleton shape="block" height={200} />
        </div>
      ) : (
        <Reconcile
          report={reconcile.data}
          labNames={labNames}
          refreshing={reconcile.isFetching}
          onRefresh={() => void reconcile.refetch()}
          {...rest}
        />
      )}
    </div>
  );
}
