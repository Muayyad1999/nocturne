/** One survey, channel by channel: what was heard, and where nothing was. */

import { useMemo } from 'react';
import { Link } from 'react-router';
import type { Survey, SurveyNetwork, SurveyRow } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { Drawer } from '@/design/Drawer';
import { ErrorState } from '@/design/ErrorState';
import { KeyValue } from '@/design/KeyValue';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableColumn } from '@/design/Table';
import { EMPTY, formatPercent } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import shared from '../Monitoring.module.css';
import type { Names } from './can';
import { useSurvey } from './data';
import { Unverified } from './parts';
import styles from './Radio.module.css';
import { airText, channelText, coverageText, dbm, MEASURES, megahertz, outageText, sentence } from './words';

const NETWORKS: readonly TableColumn<SurveyNetwork>[] = [
  {
    id: 'frequency',
    header: 'Channel',
    width: 100,
    sortValue: (row) => row.control_mhz,
    cell: (row) =>
      row.width_mhz != null && row.offset_mhz != null
        ? channelText({ control_mhz: row.control_mhz, width_mhz: row.width_mhz, offset_mhz: row.offset_mhz })
        : megahertz(row.control_mhz),
  },
  {
    id: 'signal',
    header: 'Signal',
    width: 90,
    align: 'right',
    sortValue: (row) => row.signal_dbm ?? null,
    cell: (row) => dbm(row.signal_dbm),
  },
  {
    id: 'name',
    header: 'Network',
    sortValue: (row) => row.ssid ?? row.name ?? null,
    cell: (row) => {
      const text = [row.ssid, row.name].filter(Boolean).map((entry) => airText(entry ?? '')).join(' · ') || 'No name given';
      return (
        <span className={shared.cell}>
          <span className={shared.cellText} title={text}>
            {text}
          </span>
          {row.own && <Badge variant="outline">yours</Badge>}
        </span>
      );
    },
  },
  { id: 'address', header: 'Address', width: 150, mono: true, cell: (row) => airText(row.address) },
];

const ROWS: readonly TableColumn<SurveyRow>[] = [
  {
    id: 'frequency',
    header: 'Channel',
    width: 110,
    sortValue: (row) => row.control_mhz,
    cell: (row) => (row.width_mhz != null ? `${row.control_mhz}, ${row.width_mhz} wide` : megahertz(row.control_mhz)),
  },
  { id: 'busy', header: 'Busy', align: 'right', sortValue: (row) => row.busy_pct ?? null, cell: (row) => formatPercent(row.busy_pct) },
  {
    id: 'noise',
    header: 'Noise floor',
    align: 'right',
    sortValue: (row) => row.noise_floor_dbm ?? null,
    cell: (row) => dbm(row.noise_floor_dbm),
  },
  {
    id: 'strongest',
    header: 'Strongest',
    align: 'right',
    sortValue: (row) => row.max_signal_dbm ?? row.peak_dbm ?? null,
    cell: (row) => dbm(row.max_signal_dbm ?? row.peak_dbm),
  },
  {
    id: 'networks',
    header: 'Networks',
    align: 'right',
    sortValue: (row) => row.networks ?? null,
    cell: (row) => (row.networks == null ? EMPTY : row.networks),
  },
];

export function SurveyDrawer({ survey, names, onClose }: { survey: Survey; names: Names; onClose: () => void }) {
  const query = useSurvey(survey.id);
  // The list leaves the rows out; everything else is the same document.
  const whole = query.data?.rows.find((row) => row.id === survey.id);
  const networks = useMemo(() => whole?.networks ?? [], [whole]);
  const rows = whole?.rows ?? [];

  const quiet = useMemo(() => {
    const heard = new Set(networks.map((network) => network.control_mhz));
    return survey.covered.control_mhz.filter((frequency) => !heard.has(frequency));
  }, [networks, survey]);

  return (
    <Drawer
      open
      size="lg"
      onClose={onClose}
      title={`Survey at ${names[survey.end === 'master' ? 0 : 1]}`}
      description={formatDateTime(survey.started_at)}
    >
      <div className={styles.stackWide}>
        {survey.unverified && <Unverified />}
        {!survey.ok && (
          <p className={shared.error} role="status">
            This survey failed: {survey.error ? sentence(airText(survey.error)) : 'no reason was given.'}
          </p>
        )}
        <KeyValue
          items={[
            { label: 'Measured', value: `${MEASURES[survey.measures].label}. ${MEASURES[survey.measures].detail}` },
            {
              label: 'Coverage',
              value: survey.covered.known
                ? `${coverageText(survey)}${survey.covered.control_mhz.length > 0 ? `: ${survey.covered.control_mhz.join(', ')} MHz` : ''}`
                : 'Not known: what it walked cannot be shown, so it rules no channel in.',
            },
            { label: 'Outage', value: outageText(survey) },
            {
              label: 'On its own channel',
              value: `${survey.working ? channelText(survey.working) : 'Channel not read'}, ${
                survey.noise_floor_dbm == null ? 'noise floor not reported' : `noise floor ${dbm(survey.noise_floor_dbm)}`
              }`,
            },
            ...(survey.removed.length > 0
              ? [{ label: 'Left out', value: `${survey.removed.join(', ')}: this link’s own other end`, mono: true }]
              : []),
            {
              label: 'Made by',
              value: (
                <Link className={shared.deviceLink} to={`/changes/${encodeURIComponent(survey.change_id)}`}>
                  the change that ran it
                </Link>
              ),
            },
          ]}
        />

        {query.isError ? (
          <ErrorState
            size="compact"
            title="What was heard could not be read"
            error={query.error}
            onRetry={() => void query.refetch()}
          />
        ) : query.isPending ? (
          <Skeleton shape="block" height={160} />
        ) : (
          survey.ok && (
            <>
              {survey.measures === 'networks' ? (
                <>
                  {networks.length > 0 && (
                    <Table
                      aria-label="Networks this survey decoded"
                      columns={NETWORKS}
                      rows={networks}
                      rowKey={(row) => `${row.address}:${row.control_mhz}`}
                      defaultSort={{ columnId: 'signal', direction: 'desc' }}
                      maxHeight={420}
                      empty={null}
                    />
                  )}
                  <p className={styles.text}>
                    {networks.length === 0 && 'No network was decoded. '}
                    {quiet.length > 0
                      ? `Nothing was decoded on ${quiet.join(', ')} MHz. That is not the same as quiet: radar and anything that is not a network of this kind may still be there.`
                      : survey.covered.known && networks.length > 0
                        ? 'A network was heard on every channel it covered.'
                        : ''}
                  </p>
                </>
              ) : (
                <Table
                  aria-label="Channels this survey measured"
                  columns={ROWS}
                  rows={rows}
                  rowKey={(row) => String(row.control_mhz)}
                  defaultSort={{ columnId: 'frequency', direction: 'asc' }}
                  maxHeight={480}
                  empty={<p className={styles.quiet}>It gave no row.</p>}
                />
              )}
            </>
          )
        )}
      </div>
    </Drawer>
  );
}
