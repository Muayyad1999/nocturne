/** One camera: where it is, in a sentence to copy, and what is known of it. */

import { Cctv, ChevronLeft, ChevronRight, MapPin, MessageSquareText, Pencil } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useNavigate, useParams, useSearchParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { CameraNeighbour } from '@/api/types/cameras/one';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { TabPanel, Tabs } from '@/design/Tabs';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { allowsGlobalShortcuts, isEditableTarget, matchesShortcut } from '@/lib/keyboard';
import { PlaceDialog } from '../add/PlaceDialog';
import { copyAndSay } from '../frame/Copy';
import { useCamera, useSaving } from '../frame/data';
import { ONE_TABS } from '../frame/parts';
import { BuildingText, OfferButtons, PlaceMark } from '../frame/Place';
import { present } from '../frame/registry';
import { StateText } from '../list/columns';
import { ReadingLine } from '../list/CountingLine';
import { COLUMN, KIND, LIST } from '../words/list';
import { ONE } from '../words/one';
import { PLACE } from '../words/place';
import { EditDrawer } from './EditDrawer';
import styles from './One.module.css';

export default function CameraPage() {
  const { id = '', tab: wanted } = useParams();
  const navigate = useNavigate();
  const [search, setSearch] = useSearchParams();
  const methods = useRpc<string[]>('app.methods');
  const camera = useCamera(id);
  const [placing, setPlacing] = useState(false);
  const { undo } = useSaving();
  const one = camera.data;
  const row = one?.row;
  const editing = search.has('edit');

  usePageHeader({
    title: row ? (row.number === undefined ? row.name : `${row.number} · ${row.name}`) : LIST.title,
    breadcrumbs: [{ label: LIST.title, to: '/cameras' }],
  });

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !allowsGlobalShortcuts(event.target) || isEditableTarget(event.target)) return;
      if (!matchesShortcut(event, 'mod+z') || document.querySelector('[aria-modal="true"]')) return;
      event.preventDefault();
      void undo();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  });

  if (camera.isError && !one) {
    if (camera.error.code === 'not_found') {
      return (
        <Page>
          <EmptyState
            icon={Cctv}
            title={ONE.gone}
            description={ONE.goneWhy}
            action={<Button onClick={() => void navigate('/cameras')}>{ONE.back}</Button>}
          />
        </Page>
      );
    }
    return (
      <Page>
        <ErrorState title={ONE.loadFailed} error={camera.error} onRetry={() => void camera.refetch()} />
      </Page>
    );
  }
  if (!one || !row) {
    return (
      <Page aria-busy="true">
        <Skeleton width={260} height={28} />
        <Skeleton shape="block" height={110} />
        <Skeleton shape="block" height={240} />
      </Page>
    );
  }

  const go = (to: CameraNeighbour) => navigate(`/cameras/c/${to.device_id}${wanted ? `/${wanted}` : ''}`);
  const step = (to: CameraNeighbour | undefined, label: string, icon: typeof ChevronLeft) => (
    <IconButton
      icon={icon}
      variant="secondary"
      className={styles.step}
      aria-label={to ? `${label}: ${ONE.neighbour(to.name, to.where)}` : label}
      disabled={!to}
      onClick={() => to && void go(to)}
    />
  );

  const tabs = present(ONE_TABS, methods.data);
  const tab = tabs.find((part) => part.id === wanted) ?? tabs[0];
  const { where } = one;
  const fact = (label: string, value: React.ReactNode) => (
    <div className={styles.fact}>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );

  return (
    <Page>
      <Toolbar>
        {step(one.before, ONE.before, ChevronLeft)}
        {step(one.after, ONE.after, ChevronRight)}
        <StateText row={row} />
        {row.kind !== 'camera' && <Badge variant="outline">{KIND[row.kind]}</Badge>}
        {one.device.lab && <Badge tone="info">{ONE.lab}</Badge>}
        <ToolbarSpacer />
        <Button onClick={() => void navigate(`/devices/${id}`)}>{ONE.device}</Button>
        <Button icon={MapPin} onClick={() => setPlacing(true)}>
          {ONE.place}
        </Button>
        <Button
          variant="primary"
          icon={Pencil}
          onClick={() => setSearch({ edit: '1' }, { replace: true })}
        >
          {ONE.edit}
        </Button>
      </Toolbar>

      <Panel title={PLACE.title}>
        <div className={styles.place}>
          <p className={styles.sentence}>{row.sentence}</p>
          <div>
            <Button
              size="sm"
              icon={MessageSquareText}
              aria-label={`${ONE.copy}: ${ONE.sentence}`}
              onClick={() => void copyAndSay(ONE.sentence, row.sentence)}
            >
              {ONE.copy}
            </Button>
          </div>
          <dl className={styles.facts}>
            {fact(COLUMN.building, <BuildingText where={where} />)}
            {fact(
              PLACE.hangsOn,
              <span className={styles.line}>
                <PlaceMark where={where} />
                {where.text}
              </span>,
            )}
          </dl>
          {where.how.length > 0 && (
            <details className={styles.how}>
              <summary>{PLACE.why}</summary>
              <ul>
                {where.how.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </details>
          )}
          {where.written && <p className={styles.quiet}>{PLACE.written(where.written)}</p>}
          <OfferButtons where={where} />
          <p className={styles.quiet}>
            <ReadingLine reading={one.reading} />
          </p>
        </div>
      </Panel>

      {tabs.length > 1 && tab && (
        <Tabs
          id="camera"
          aria-label={ONE.tabs}
          value={tab.id}
          onChange={(next) => void navigate(`/cameras/c/${id}/${next}`, { replace: true })}
          tabs={tabs.map((part) => ({ id: part.id, label: part.label }))}
        />
      )}
      {tab &&
        (tabs.length > 1 ? (
          <TabPanel tabs="camera" value={tab.id}>
            <tab.Body one={one} />
          </TabPanel>
        ) : (
          <tab.Body one={one} />
        ))}

      {editing && <EditDrawer key={id} one={one} onClose={() => setSearch({}, { replace: true })} />}
      {placing && <PlaceDialog rows={[row]} onClose={() => setPlacing(false)} />}
    </Page>
  );
}
