/**
 * Configuration — what every device actually says, what changed, whether it
 * is still what we meant, and who else has a given line.
 *
 * The route is `config/:tab?`; everything that makes a view worth sharing is
 * in the query string (`?device=`, `?kind=`, `?q=`, `?regex=1`, and for a
 * history the version, the comparison and the line: `place.ts`), so a
 * search result or one device's change can be pasted into a ticket. A device
 * without a tab (`/config?device=…`) is its history. The backend contract is
 * `docs/dev/features/config.md` and `src/api/types/config.ts`.
 *
 * Two rules from CLAUDE.md shape this screen more than anything in the spec:
 *
 * - A configuration is redacted before a human sees it, by default. The
 *   backend does that; this screen never undoes it, says where a secret was
 *   taken out, and asks once per session before showing one — which the
 *   backend records in the audit trail.
 * - A configuration that was never captured is not an empty configuration.
 *   "Never captured", "captured and empty", "captured and deleted since",
 *   "could not be read" and "not backed up on purpose" are five states with
 *   five different screens.
 */

import { Camera, FileClock, HardDriveDownload, Search, ShieldCheck, Target } from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useParams, useSearchParams } from 'react-router';
import type { ConfigKind } from '@/api/types/config';
import { registerCommand } from '@/app/CommandPalette/commands';
import { destination } from '@/app/destinations';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { Skeleton } from '@/design/Skeleton';
import { TabPanel, Tabs, type TabItem } from '@/design/Tabs';
import { Toolbar } from '@/design/Toolbar';
import { plural } from '@/lib/format';
import { BackupsTab } from './Backups';
import { ComplianceTab } from './Compliance';
import styles from './Config.module.css';
import { useBackup, useCoverage, useRefreshAfterBackups, useUnsaved } from './data';
import { HistoryTab } from './History';
import { HISTORY_ONLY, placeQuery, readPlace, type HistoryPlace } from './place';
import { IntendedTab } from './Intended';
import { useMethods } from './methods';
import { NetworkSearchTab } from './NetworkSearch';
import type { Go } from './VersionPane';

const { label: areaLabel, path: areaPath, icon: areaIcon } = destination('config');

const TABS: readonly TabItem[] = [
  { id: 'backups', label: 'Backups', icon: HardDriveDownload },
  { id: 'history', label: 'History', icon: FileClock },
  { id: 'search', label: 'Search', icon: Search },
  { id: 'compliance', label: 'Compliance', icon: ShieldCheck },
  { id: 'intended', label: 'Intended', icon: Target },
];

const DEFAULT_TAB = 'backups';

export default function ConfigPage() {
  const methods = useMethods();
  if (methods === undefined) return <Loading />;
  if (!methods.includes('config.devices')) return <NotInstalled />;
  return <Config canHandOver={methods.includes('changes.create')} />;
}

function Loading() {
  usePageHeader({ title: areaLabel });
  return (
    <Page>
      <Skeleton shape="block" height={32} width={420} />
      <Skeleton shape="block" height={320} />
    </Page>
  );
}

function NotInstalled() {
  usePageHeader({ title: areaLabel });
  return (
    <Page>
      <EmptyState
        icon={areaIcon}
        title="Configuration management is not in this build"
        description="This copy of Nocturne was assembled without the configuration feature, so nothing is backed up and no compliance rules are checked. The rest of the application is unaffected."
      />
    </Page>
  );
}

function Config({ canHandOver }: { canHandOver: boolean }) {
  const { tab } = useParams();
  const [search] = useSearchParams();
  const navigate = useNavigate();
  const place = useMemo(() => readPlace(search), [search]);
  const current = TABS.some((entry) => entry.id === tab)
    ? (tab as string)
    : place.device
      ? 'history'
      : DEFAULT_TAB;

  useRefreshAfterBackups();
  const coverage = useCoverage();
  const unsaved = useUnsaved();
  const backup = useBackup();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const searchFieldRef = useRef<HTMLInputElement>(null);

  const { device: deviceId, kind, find: query, regex, matchCase } = place;

  // The router renders an address in a transition, so for a moment what is on screen is a
  // step behind what was asked for. What asks next builds on that and not on what it still
  // sees: two buttons pressed one after the other both count.
  const asked = useRef(search);
  useLayoutEffect(() => {
    asked.current = search;
  }, [search]);

  /**
   * Opening something is a step that Back undoes. Typing, sorting and hiding
   * only refine what is on screen, and would fill the way back with it.
   */
  const visit = useCallback(
    (next: string, params: URLSearchParams, how: 'step' | 'refine') => {
      asked.current = params;
      void navigate(
        { pathname: `${areaPath}/${next}`, search: params.toString() },
        { replace: how === 'refine' },
      );
    },
    [navigate],
  );

  /** Changes parts of the query string of this tab, and never drops the rest. */
  const put = useCallback(
    (changes: Record<string, string | null>) => {
      const next = new URLSearchParams(asked.current);
      for (const [key, value] of Object.entries(changes)) {
        if (value === null || value === '') next.delete(key);
        else next.set(key, value);
      }
      visit(current, next, 'refine');
    },
    [visit, current],
  );

  const goTab = (next: string) => {
    // The device and the search come along; which version was open does not.
    const rest = new URLSearchParams(asked.current);
    if (next !== 'history') for (const key of HISTORY_ONLY) rest.delete(key);
    visit(next, rest, 'step');
  };

  const go: Go = useCallback(
    (changes, how = 'step') =>
      visit('history', new URLSearchParams(placeQuery({ ...readPlace(asked.current), ...changes })), how),
    [visit],
  );

  /** From the other tabs into a history, with nothing left of what was open there before. */
  const open = useCallback(
    (at: Partial<HistoryPlace> & { device: string }) =>
      visit('history', new URLSearchParams(placeQuery(at)), 'step'),
    [visit],
  );
  const openDevice = useCallback((id: string) => open({ device: id, kind }), [open, kind]);
  const openUnsaved = (id: string) => open({ device: id, view: 'unsaved' });
  const openComparison = (id: string, other?: string) =>
    open({ device: id, view: 'device', other: other ?? null });

  const rows = coverage.data ?? [];
  const backable = useMemo(() => rows.filter((row) => !row.skipped), [rows]);

  /** Backs up a set of devices, saying first exactly which. */
  const backUp = useCallback(
    async (ids: readonly string[], kinds?: readonly ConfigKind[]) => {
      if (ids.length === 0) return;
      const names = ids
        .map((id) => rows.find((row) => row.device_id === id)?.name ?? id)
        .slice(0, 5);
      const ok = await confirm({
        title: ids.length === 1 ? `Back up ${names[0]}?` : `Back up ${plural(ids.length, 'device')}?`,
        description: `Nocturne opens a read-only session to ${
          ids.length === 1 ? names[0] : `${plural(ids.length, 'device')} (${names.join(', ')}${ids.length > names.length ? ', …' : ''})`
        } and reads ${
          kinds?.length === 1 ? `the ${kinds[0]} configuration` : 'its configuration'
        }. Nothing is changed on any device. A capture identical to the last one is not stored twice.`,
        confirmLabel: ids.length === 1 ? 'Back it up' : `Back up ${ids.length}`,
      });
      if (ok) backup.start(ids, kinds);
    },
    [rows, backup],
  );

  usePageHeader({ title: areaLabel });

  // The palette reaches the three things people come here to do.
  useEffect(() => {
    const registered = [
      registerCommand({
        id: 'config.search',
        title: 'Search every configuration',
        group: 'Configuration',
        keywords: ['grep', 'find', 'line', 'who has'],
        icon: Search,
        run: () => navigate(`${areaPath}/search`),
      }),
      registerCommand({
        id: 'config.backup.all',
        title: 'Back up every device',
        group: 'Configuration',
        keywords: ['capture', 'snapshot'],
        icon: Camera,
        run: () => void backUp(backable.map((row) => row.device_id)),
      }),
      registerCommand({
        id: 'config.compliance',
        title: 'Check the configurations against the policies',
        group: 'Configuration',
        keywords: ['compliance', 'hardening', 'audit'],
        icon: ShieldCheck,
        run: () => navigate(`${areaPath}/compliance`),
      }),
    ];
    return () => {
      for (const remove of registered) remove();
    };
  }, [navigate, backUp, backable]);

  // `/` focuses the screen's search, wherever the screen has one.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== '/' || event.defaultPrevented) return;
      const target = event.target as HTMLElement | null;
      if (target && /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName)) return;
      if (target?.isContentEditable) return;
      if (current !== 'search') {
        navigate(`${areaPath}/search`);
        event.preventDefault();
        return;
      }
      searchFieldRef.current?.focus();
      event.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [current, navigate]);

  const chosen = [...selected].filter((id) => rows.some((row) => row.device_id === id));

  return (
    <Page className={styles.page}>
      <Toolbar>
        <Tabs
          id="config"
          aria-label="Configuration"
          tabs={TABS}
          value={current}
          onChange={goTab}
        />
        <Button
          className={styles.primary}
          variant="primary"
          icon={Camera}
          loading={backup.starting || backup.running}
          disabled={backable.length === 0}
          onClick={() =>
            void backUp(chosen.length > 0 ? chosen : backable.map((row) => row.device_id))
          }
        >
          {chosen.length > 0
            ? `Back up ${plural(chosen.length, 'device')}…`
            : backable.length === 0
              ? 'Back up every device…'
              : `Back up all ${plural(backable.length, 'device')}…`}
        </Button>
      </Toolbar>

      <TabPanel tabs="config" value={current} className={styles.panel}>
        {current === 'backups' && (
          <BackupsTab
            coverage={coverage.data}
            loading={coverage.isPending}
            error={coverage.isError ? coverage.error : null}
            onRetry={() => void coverage.refetch()}
            unsaved={unsaved.data}
            selected={selected}
            onSelected={setSelected}
            onOpen={openDevice}
            onUnsaved={openUnsaved}
            onCompare={openComparison}
            onBackUp={(ids, kinds) => void backUp(ids, kinds)}
            job={backup.job}
            running={backup.running}
            onCancel={backup.cancel}
            onDismiss={backup.dismiss}
          />
        )}
        {current === 'history' && (
          <HistoryTab
            coverage={coverage.data}
            loading={coverage.isPending}
            place={place}
            go={go}
            unsaved={unsaved.data}
            canRestore={canHandOver}
            onBackUp={(id) => void backUp([id])}
            backingUp={backup.starting || backup.running}
          />
        )}
        {current === 'search' && (
          <NetworkSearchTab
            query={query}
            onQuery={(next) => put({ q: next })}
            regex={regex}
            onRegex={(next) => put({ regex: next ? '1' : null })}
            caseSensitive={matchCase}
            onCaseSensitive={(next) => put({ case: next ? '1' : null })}
            kind={kind}
            onKind={(next) => put({ kind: next })}
            onOpen={openDevice}
            focusRef={searchFieldRef}
          />
        )}
        {current === 'compliance' && (
          <ComplianceTab onOpenDevice={openDevice} canRemediate={canHandOver} />
        )}
        {current === 'intended' && (
          <IntendedTab
            coverage={coverage.data}
            deviceId={deviceId}
            onDevice={(id) => put({ device: id })}
            canFix={canHandOver}
          />
        )}
      </TabPanel>
    </Page>
  );
}
