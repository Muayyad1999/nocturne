/**
 * What a survey heard, and no more than it can claim.
 *
 * Its rows were decoded from the air, or typed by strangers into their own
 * radios: they are shown as text that cannot disturb the line around it.
 */

import { useMemo } from 'react';
import type { Survey, SurveyNetwork, SurveyRow } from '@/api/types/changes';
import { Badge } from '@/design/Badge';
import { Table, type TableColumn } from '@/design/Table';
import { EMPTY, formatCount, formatNumber, formatPercent, plural } from '@/lib/format';
import { Notice } from './Notice';
import { coverageText, surveyFinding } from './survey';
import { airText, channelText, inSeconds } from './words';
import styles from './radio.module.css';

const dbm = (value: number | undefined | null) =>
  value == null ? EMPTY : `${formatNumber(value)}\u00a0dBm`;
const mhz = (value: number | undefined | null) => (value == null ? EMPTY : `${value}\u00a0MHz`);

type KeyedNetwork = SurveyNetwork & { key: string };

const NETWORK_COLUMNS: TableColumn<KeyedNetwork>[] = [
  {
    id: 'frequency',
    header: 'Frequency',
    width: 110,
    align: 'right',
    sortValue: (row) => row.control_mhz,
    cell: (row) => mhz(row.control_mhz),
  },
  {
    id: 'width',
    header: 'Width',
    width: 90,
    align: 'right',
    sortValue: (row) => row.width_mhz,
    cell: (row) => mhz(row.width_mhz),
  },
  {
    id: 'signal',
    header: 'Signal',
    width: 100,
    align: 'right',
    sortValue: (row) => row.signal_dbm,
    cell: (row) => dbm(row.signal_dbm),
  },
  {
    id: 'name',
    header: 'Network',
    required: true,
    sortValue: (row) => row.ssid,
    cell: (row) => (
      <>
        {row.ssid ? airText(row.ssid) : <span className={styles.was}>hidden</span>}
        {row.name ? ` · ${airText(row.name)}` : ''}{' '}
        {row.own && <Badge tone="info">your own</Badge>}
      </>
    ),
  },
  { id: 'address', header: 'Address', width: 160, mono: true, cell: (row) => airText(row.address) },
];

/** A column for every figure at least one row has: a radio passes on what its stack knows. */
function rowColumns(rows: readonly SurveyRow[]): TableColumn<SurveyRow>[] {
  const optional: (TableColumn<SurveyRow> & { has: keyof SurveyRow })[] = [
    { has: 'width_mhz', id: 'width', header: 'Width', cell: (row) => mhz(row.width_mhz) },
    { has: 'busy_pct', id: 'busy', header: 'Busy', cell: (row) => (row.busy_pct == null ? EMPTY : formatPercent(row.busy_pct)) },
    { has: 'networks', id: 'networks', header: 'Networks', cell: (row) => (row.networks == null ? EMPTY : formatCount(row.networks)) },
    { has: 'max_signal_dbm', id: 'strongest', header: 'Strongest', cell: (row) => dbm(row.max_signal_dbm) },
    { has: 'noise_floor_dbm', id: 'floor', header: 'Noise floor', cell: (row) => dbm(row.noise_floor_dbm) },
    { has: 'avg_dbm', id: 'average', header: 'Average', cell: (row) => dbm(row.avg_dbm) },
    { has: 'peak_dbm', id: 'peak', header: 'Peak', cell: (row) => dbm(row.peak_dbm) },
  ];
  return [
    {
      id: 'frequency',
      header: 'Frequency',
      required: true,
      align: 'right',
      sortValue: (row) => row.control_mhz,
      cell: (row) => mhz(row.control_mhz),
    },
    ...optional
      .filter(({ has }) => rows.some((row) => row[has] != null))
      .map(({ has, ...column }): TableColumn<SurveyRow> => ({
        ...column,
        align: 'right',
        sortValue: (row) => row[has],
      })),
  ];
}

/** `realDevice`: what its reader has not met yet, `a real RouterOS device`. */
export function SurveyResult({ survey, realDevice }: { survey: Survey; realDevice: string }) {
  const { rows } = survey;
  // Keyed by its place: one transmitter can be heard twice, and nothing in a
  // row is certain to tell it from the next.
  const networks = useMemo(
    () => survey.networks.map((network, index): KeyedNetwork => ({ ...network, key: String(index) })),
    [survey.networks],
  );
  const heard = survey.measures === 'networks';
  const label = heard ? 'Networks this survey decoded' : 'What this survey measured, by frequency';
  return (
    <div className={styles.entries} data-testid="survey-result">
      <p className={styles.lead}>{surveyFinding(survey)}</p>
      <p className={styles.text}>
        {coverageText(survey.covered, 'after')}{' '}
        {survey.outage_s == null
          ? 'How long the link was down could not be measured.'
          : `The link was down for ${inSeconds(survey.outage_s)}.`}
        {survey.working && ` The link was on ${channelText(survey.working)}.`}
        {survey.noise_floor_dbm != null && ` The noise floor was ${dbm(survey.noise_floor_dbm)}.`}
      </p>
      {survey.removed.length > 0 && (
        <p className={styles.text}>
          Left out: {survey.removed.map(airText).join(', ')}, {survey.removed.length === 1 ? 'the' : 'the addresses of the'}{' '}
          other end of this link itself.
        </p>
      )}
      {survey.unverified && (
        <Notice tone="warn" testId="survey-unverified">
          <span>This read has not been checked against {realDevice}: its figures may be read wrongly.</span>
        </Notice>
      )}
      {heard && networks.length > 0 && (
        <Table
          aria-label={label}
          columns={NETWORK_COLUMNS}
          rows={networks}
          rowKey={(row) => row.key}
          defaultSort={{ columnId: 'signal', direction: 'desc' }}
          maxHeight={360}
          empty={null}
        />
      )}
      {!heard && rows.length > 0 && (
        <Table
          aria-label={label}
          columns={rowColumns(rows)}
          rows={rows}
          rowKey={(row) => `${row.control_mhz}/${row.width_mhz ?? ''}`}
          defaultSort={{ columnId: 'frequency', direction: 'asc' }}
          maxHeight={360}
          empty={null}
        />
      )}
      {heard && networks.length > 200 && (
        <p className={styles.text}>{plural(networks.length, 'network')} in all.</p>
      )}
    </div>
  );
}
