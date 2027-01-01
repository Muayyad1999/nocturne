/**
 * Discovery — "what is on my network?", and the one way besides typing that
 * devices join the inventory.
 *
 * The engine (`nocturne-discovery`, `api/types/discovery.ts`) sweeps address
 * ranges and crawls out from managed devices through their neighbour tables,
 * and keeps the last scans with every find and the evidence for every field
 * of it. This screen starts scans, watches them, and turns finds into
 * inventory devices — but only the ones a person ticks, through a preview
 * that shows exactly what will be created. Three rules run through it:
 *
 * 1. **A find is what answered, not what is there.** Nothing answering is
 *    said as that, never as "nothing there"; a device type nobody matched is
 *    *Unknown device*, never a guess from ports or a vendor.
 * 2. **Counts say when they were counted.** A scan's record is what it saw
 *    when it ran; where each find stands now (new, in the inventory, only
 *    in a lab, ignored) is re-read on every read, and the screen keeps the
 *    two apart.
 * 3. **Nothing is sent or added without a person asking.** Scans start from
 *    the drawer, adds go through the preview (but for a crawl that was asked
 *    to add what it identifies), and the SNMP credentials a scan offers are
 *    chosen by name — no secret is ever on this screen.
 *
 * Discovery is a feature crate, so a build may not have it; the screen then
 * says so in a sentence, and the Devices toolbar and the first-run Overview
 * leave out their doors to it.
 */

import { Ban, Radar, Search, Waypoints } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useNavigate, useParams, useSearchParams } from 'react-router';
import type { Scan } from '@/api/types/discovery';
import { registerCommand } from '@/app/CommandPalette/commands';
import { destination } from '@/app/destinations';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { TabPanel, Tabs, type TabItem } from '@/design/Tabs';
import { formatCount, plural } from '@/lib/format';
import {
  useDeleteScans,
  useDevices,
  useDiscoveryInstalled,
  useDiscoverySettings,
  useIgnored,
  useScans,
  useSuggestions,
} from './data';
import { kindLabel } from './live';
import { IgnoreList } from './IgnoreList';
import { ScanDrawer, suggestionProblem, type ScanKindChoice } from './ScanDrawer';
import { ScanList, ScanListSkeleton } from './ScanList';
import { ScanView } from './ScanView';
import styles from './Discovery.module.css';

const { label: AREA, icon: AREA_ICON } = destination('discovery');

type Tab = 'scans' | 'ignored';

export default function DiscoveryPage() {
  const installed = useDiscoveryInstalled();
  if (installed === undefined) return <Loading />;
  if (!installed) return <NotInstalled />;
  return <Discovery />;
}

function Loading() {
  usePageHeader({ title: AREA });
  return (
    <Page>
      <Skeleton width={320} />
      <Skeleton shape="block" height={32} />
      <Skeleton shape="block" height={360} />
    </Page>
  );
}

function NotInstalled() {
  usePageHeader({ title: AREA });
  return (
    <Page>
      <EmptyState
        icon={AREA_ICON}
        title="Discovery is not in this build"
        description="This copy of Nocturne was assembled without the discovery feature, so it cannot sweep ranges or crawl neighbour tables. Devices can still be added by hand or imported on the Devices screen."
      />
    </Page>
  );
}

interface DrawerState {
  open: boolean;
  kind: ScanKindChoice;
  targets: string;
}

function Discovery() {
  const { id } = useParams<{ id?: string }>();
  const [params, setParams] = useSearchParams();
  const tab: Tab = params.get('tab') === 'ignored' ? 'ignored' : 'scans';
  const navigate = useNavigate();
  const scans = useScans();
  const ignored = useIgnored();
  const remove = useDeleteScans();
  const searchRef = useRef<HTMLInputElement>(null);
  const [drawer, setDrawer] = useState<DrawerState>({ open: false, kind: 'sweep', targets: '' });

  const setTab = (next: Tab) => {
    const copy = new URLSearchParams(params);
    if (next === 'scans') copy.delete('tab');
    else copy.set('tab', next);
    setParams(copy, { replace: true });
  };

  const openNew = (kind: ScanKindChoice = 'sweep', targets = '') => setDrawer({ open: true, kind, targets });
  // The newest scan is open unless the address names another, and the page
  // stays with it: one that somebody else starts meanwhile joins the list, and
  // does not take the place of what is being read and ticked.
  const [stayed, setStayed] = useState<string | null>(null);
  const kept = scans.data?.find((scan) => scan.id === stayed)?.id;
  const selectedId = id ?? kept ?? scans.data?.[0]?.id ?? null;
  useEffect(() => setStayed(id === undefined ? selectedId : null), [id, selectedId]);

  usePageHeader({
    title: AREA,
    actions: (
      <Button variant="primary" icon={Radar} onClick={() => openNew()}>
        New scan
      </Button>
    ),
  });

  useEffect(
    () =>
      registerCommand({
        id: 'discovery.new',
        title: 'Start a discovery scan',
        group: 'Discovery',
        keywords: ['sweep', 'scan', 'find devices', 'ping sweep', 'network'],
        icon: Radar,
        run: () => openNew('sweep'),
      }),
    [],
  );
  useEffect(
    () =>
      registerCommand({
        id: 'discovery.crawl',
        title: 'Crawl from managed devices',
        group: 'Discovery',
        keywords: ['neighbours', 'neighbors', 'cdp', 'lldp', 'crawl'],
        icon: Waypoints,
        run: () => openNew('crawl'),
      }),
    [],
  );
  useEffect(
    () =>
      registerCommand({
        id: 'discovery.ignored',
        title: 'Show the discovery ignore list',
        group: 'Discovery',
        keywords: ['ignored', 'black list', 'exclude'],
        icon: Ban,
        run: () => setTab('ignored'),
      }),
    [params],
  );
  useEffect(
    () =>
      registerCommand({
        id: 'discovery.search',
        title: 'Search the finds',
        group: 'Discovery',
        keywords: ['filter', 'address', 'banner'],
        shortcut: '/',
        icon: Search,
        run: () => searchRef.current?.focus(),
      }),
    [],
  );

  const deleteScan = async (scan: Scan) => {
    const what = `${kindLabel(scan.kind).toLowerCase()} of ${scan.targets || 'nothing named'}`;
    const sure = await confirm({
      title: `Delete the ${what}?`,
      description: `${scan.state === 'running' ? 'It is stopped first. ' : ''}Its record and its ${plural(
        scan.found,
        'find',
      )} are forgotten. Devices added from it stay in the inventory, the ignore list is not changed, and nothing is sent anywhere.`,
      confirmLabel: 'Delete the scan',
      tone: 'danger',
    });
    if (!sure) return;
    remove.mutate(
      { scan_ids: [scan.id] },
      {
        onSuccess: () => {
          if (scan.id === id) void navigate('/discovery', { replace: true });
        },
      },
    );
  };

  const tabs: TabItem[] = [
    { id: 'scans', label: 'Scans', icon: Radar },
    {
      id: 'ignored',
      label: 'Ignore list',
      icon: Ban,
      badge:
        ignored.data && ignored.data.length > 0 ? (
          <Badge variant="soft">{formatCount(ignored.data.length)}</Badge>
        ) : undefined,
    },
  ];

  return (
    <Page>
      <div className={styles.screen}>
        <Tabs id="discovery" tabs={tabs} value={tab} onChange={(next) => setTab(next as Tab)} aria-label="Discovery views" />
        <TabPanel tabs="discovery" value={tab} className={styles.body}>
          {tab === 'ignored' ? (
            <IgnoreList />
          ) : scans.error ? (
            <ErrorState title="The scans could not be read" error={scans.error} onRetry={() => void scans.refetch()} />
          ) : scans.isPending ? (
            <div className={styles.columns}>
              <div className={styles.aside}>
                <ScanListSkeleton />
              </div>
              <div className={styles.view}>
                <Skeleton width={320} />
                <Skeleton shape="block" height={280} />
              </div>
            </div>
          ) : scans.data.length === 0 && id === undefined ? (
            <Welcome onSweep={(targets) => openNew('sweep', targets)} onCrawl={() => openNew('crawl')} />
          ) : (
            <div className={styles.columns}>
              <nav className={styles.aside} aria-label="Scans">
                <h2 className={styles.asideTitle}>
                  {plural(scans.data.length, 'scan')} kept
                </h2>
                <ScanList scans={scans.data} selectedId={selectedId} onDelete={(scan) => void deleteScan(scan)} />
              </nav>
              {selectedId ? (
                <ScanView key={selectedId} scanId={selectedId} searchRef={searchRef} onNewScan={() => openNew()} />
              ) : null}
            </div>
          )}
        </TabPanel>
      </div>

      <ScanDrawer
        open={drawer.open}
        kind={drawer.kind}
        targets={drawer.targets}
        onClose={() => setDrawer((state) => ({ ...state, open: false }))}
        onStarted={(scanId) => {
          setDrawer((state) => ({ ...state, open: false }));
          void navigate(`/discovery/${scanId}`);
        }}
      />
    </Page>
  );
}

/**
 * The screen before the first scan: what discovery does, and the places this
 * machine can already see, one click from a sweep.
 */
function Welcome({ onSweep, onCrawl }: { onSweep: (targets: string) => void; onCrawl: () => void }) {
  const suggestions = useSuggestions(true);
  const settings = useDiscoverySettings();
  const devices = useDevices();
  const managed = devices.data?.length ?? 0;
  const local = suggestions.data?.local ?? true;

  return (
    <section className={styles.welcome} aria-labelledby="discovery-welcome">
      <h2 id="discovery-welcome" className={styles.welcomeTitle}>
        Find what is on your network
      </h2>
      <p className={styles.lead}>
        A sweep probes a range of addresses and identifies what answers — by SNMP, with the
        credentials you choose, and by what its ports say before any login. A crawl asks devices
        you already manage who their neighbours are, and can go on through what it identifies.
        Unless you ask it to do that, nothing joins the inventory until you choose it, and nothing
        that is found is logged into.
      </p>

      {suggestions.error ? (
        <p className={styles.quiet}>This machine's networks could not be read: {suggestions.error.message}</p>
      ) : suggestions.data && suggestions.data.networks.length > 0 ? (
        <>
          <p className={styles.quiet}>
            {local
              ? 'This machine is attached to these networks:'
              : 'The server Nocturne runs on is attached to these networks; they may not be the ones around you:'}
          </p>
          <ul className={styles.starts} aria-label="Networks to start from">
            {suggestions.data.networks.map((network) => {
              const problem = suggestionProblem(network, settings.data);
              return (
                <li key={network.cidr} className={styles.start}>
                  <span className={styles.startText}>
                    <span className={styles.cidr}>{network.cidr}</span>
                    <span className={styles.quiet}>
                      {network.interface} · {plural(network.hosts, 'address', 'addresses')} · this
                      machine is {network.address}
                    </span>
                    {problem && <span className={styles.quiet}>{problem}</span>}
                  </span>
                  <Button icon={Radar} disabled={problem !== null} onClick={() => onSweep(network.cidr)}>
                    Sweep {network.cidr}
                  </Button>
                </li>
              );
            })}
          </ul>
        </>
      ) : suggestions.data ? (
        <p className={styles.quiet}>
          {local ? 'This machine' : 'The server'} is attached to no network that can be offered as a
          place to start; type the ranges to sweep instead.
        </p>
      ) : (
        <Skeleton width={360} />
      )}

      <div className={styles.welcomeActions}>
        <Button variant="primary" icon={Radar} onClick={() => onSweep('')}>
          Sweep a range
        </Button>
        {managed > 0 && (
          <Button icon={Waypoints} onClick={onCrawl}>
            Crawl from managed devices
          </Button>
        )}
      </div>
    </section>
  );
}
