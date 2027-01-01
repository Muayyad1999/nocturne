/** What is known of one camera, and whose word each thing is. */

import type { ReactNode } from 'react';
import type { CameraOne } from '@/api/types/cameras/one';
import type { CameraShows } from '@/api/types/cameras/list';
import { Badge } from '@/design/Badge';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Panel } from '@/design/Panel';
import { TimeAgo } from '@/design/TimeAgo';
import { inShell } from '@/lib/download';
import { Copy } from '../../frame/Copy';
import { KIND, LIST, STATE } from '../../words/list';
import { FACT, HOW, NEW_TAB, ONE, POWER, SHOWS, TOPIC } from '../../words/one';
import { READING } from '../../words/place';
import styles from '../One.module.css';

type Said = 'maker' | 'model' | 'serial' | 'mac';

export function About({ one }: { one: CameraOne }) {
  const { row, camera, device } = one;
  const quiet = (text: string) => <span className={styles.quiet}>{text}</span>;
  /** A value of the camera; one that only a list says is marked as that. */
  const said = (field: Said, label: string): ReactNode => {
    const value = row[field];
    if (!value) return quiet(ONE.notRead);
    return (
      <span>
        {field === 'serial' || field === 'mac' ? <Copy what={label} value={value} /> : value}
        {row.written?.includes(field) && (
          <span className={styles.written} title={LIST.onList}>
            {ONE.fromList}
            {camera.label ? ` ${HOW[camera.label.how]}` : ''}
          </span>
        )}
      </span>
    );
  };
  const mount = camera.mount;
  const mounted = [
    mount?.height_m !== undefined && FACT.height(mount.height_m),
    mount?.lens_mm !== undefined && FACT.lens(mount.lens_mm),
    mount?.note,
  ].filter(Boolean);

  const what: KeyValueItem[] = [
    { label: FACT.kind, value: KIND[row.kind] },
    { label: FACT.maker, value: said('maker', FACT.maker) },
    { label: FACT.model, value: said('model', FACT.model) },
    { label: FACT.serial, value: said('serial', FACT.serial) },
    { label: FACT.mac, value: said('mac', FACT.mac) },
    {
      label: FACT.address,
      value: row.address ? <Copy what={FACT.address} value={row.address} /> : quiet(LIST.noAddress),
    },
    ...(one.profile ? [{ label: FACT.type, value: one.profile.name }] : []),
    { label: ONE.watched, value: device.watched ? ONE.watchedYes : ONE.watchedNo },
    { label: FACT.since, value: <TimeAgo at={device.created_at} /> },
  ];

  const nothing = quiet(ONE.nowhere);
  const kept: KeyValueItem[] = [
    { label: FACT.number, value: camera.number ?? nothing },
    { label: FACT.state, value: STATE[camera.state] },
    { label: FACT.looksAt, value: camera.looks_at ?? nothing },
    ...(camera.also?.length ? [{ label: FACT.also, value: camera.also.join(', ') }] : []),
    { label: FACT.why, value: camera.why ?? nothing },
    {
      label: FACT.shows,
      value: camera.shows?.length
        ? camera.shows.map((one: CameraShows) => SHOWS[one]).join('; ')
        : nothing,
    },
    { label: FACT.keepDays, value: camera.keep_days ? FACT.days(camera.keep_days) : nothing },
    { label: FACT.mount, value: mounted.length > 0 ? mounted.join(', ') : nothing },
    ...(camera.powered_by ? [{ label: FACT.power, value: POWER[camera.powered_by] }] : []),
    ...(camera.hands_off ? [{ label: FACT.handsOff, value: camera.hands_off.why }] : []),
    {
      label: FACT.tags,
      value: row.tags.length > 0 ? row.tags.map((tag) => <Badge key={tag}>{tag}</Badge>) : nothing,
    },
  ];

  return (
    <div className={styles.about}>
      <Panel title={ONE.what}>
        <KeyValue items={what} />
      </Panel>
      <Panel title={ONE.kept}>
        <KeyValue items={kept} />
        {device.notes && (
          <>
            <h3>{ONE.notes}</h3>
            <p className={styles.note}>{device.notes}</p>
          </>
        )}
      </Panel>
      <Panel title={ONE.readings}>
        {one.readings.length === 0 ? (
          <p className={styles.quiet}>{ONE.readingsNone}</p>
        ) : (
          <ul className={`${styles.list} ${styles.readings}`}>
            {one.readings.map((reading) => (
              <li key={reading.topic}>
                <span>
                  {TOPIC[reading.topic] ?? reading.topic}
                  {reading.why && <span className={styles.quiet}> · {reading.why}</span>}
                </span>
                {/* A reading that never was says why, and that is enough. */}
                {(reading.at !== undefined || !reading.why) && (
                  <span className={styles.quiet}>
                    {reading.at === undefined ? READING.neverRead : <TimeAgo at={reading.at} />}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </Panel>
      {(one.names.device || one.names.port) && (
        <Panel title={ONE.otherNames}>
          <KeyValue
            items={[
              ...(one.names.device ? [{ label: ONE.nameDevice, value: one.names.device }] : []),
              ...(one.names.port ? [{ label: ONE.namePort, value: one.names.port }] : []),
            ]}
          />
        </Panel>
      )}
      {one.page && (
        <Panel title={ONE.web}>
          {inShell() ? (
            // A window of the desktop program is no browser: the address is
            // copied into one.
            <>
              <Copy what={ONE.web} value={one.page.url} />
              <p className={styles.quiet}>{ONE.webCopyHelp}</p>
            </>
          ) : (
            <>
              <a href={one.page.url} target="_blank" rel="noreferrer noopener">
                {ONE.webOpen} <span className="visually-hidden">({NEW_TAB})</span>
              </a>{' '}
              <span className="mono">{one.page.url}</span>
              <p className={styles.quiet}>{ONE.webHelp}</p>
            </>
          )}
        </Panel>
      )}
    </div>
  );
}
