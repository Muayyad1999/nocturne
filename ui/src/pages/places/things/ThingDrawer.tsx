/** One thing: how it is, where it is, what was written of it. */

import { Hand, MapPin, PencilLine, Server } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { Gear, Ref } from '@/api/types/places/door';
import type { HistoryPage } from '@/api/types/places/history';
import type { PlacePage } from '@/api/types/places/tree';
import { Button, IconButton } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { NOWHERE_WORDS } from '../pick/choice';
import { askPlace } from '../place/usePlaceActions';
import { SecretsCard } from '../secrets/SecretsCard';
import { placePath } from '../shared/doors';
import { GEAR_LABELS } from '../shared/kinds';
import { Known } from '../shared/Known';
import { ownShown } from '../shared/OwnFields';
import { GAP, type Places } from '../shared/places';
import { StateText } from '../shared/state';
import { useNarrow } from '../shared/useNarrow';
import { HEALTH_MS } from '../shared/usePlaces';
import { useName, useSettings } from '../shared/useSettings';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import styles from './ThingDrawer.module.css';
import { ThingForm } from './ThingForm';

const BELONGS = { us: 'us', provider: 'the provider', building: 'the building', customer: 'a customer' } as const;

export interface ThingDrawerProps {
  of: Ref;
  places: Places;
  onClose: () => void;
  onPut: (thing: { ref: Ref; name: string }) => void;
}

export function ThingDrawer({ of, places, onClose, onPut }: ThingDrawerProps) {
  const page = useRpc<PlacePage>('places.get', { ref: of }, { invalidateOn: ['places.changed', 'devices.changed'], refetchInterval: HEALTH_MS });
  const history = useRpc<HistoryPage>('places.history', { ref: of, limit: 8 }, { invalidateOn: ['places.changed'] });
  const settings = useSettings();
  const isNarrow = useNarrow(480);
  const own = settings?.fields ?? [];
  const [isEditing, setEditing] = useState(false);
  const data = page.data;
  const record = data?.record as Gear | undefined;
  const deviceId = record?.device_id ?? /^gear:dev:([^#]+)/.exec(of)?.[1];

  if (data && isEditing) {
    return <ThingForm places={places} thing={{ ref: of, name: data.name, record }} onClose={() => setEditing(false)} />;
  }

  const place = data?.path.at(-1);
  const isAway = record?.state === 'retired';
  const facts: KeyValueItem[] = data
    ? [
        {
          label: 'Place',
          value: place ? (
            <span className={styles.place}>
              {data.basis && <Known basis={data.basis} />}
              <Link to={placePath(place.id)}>
                <bdi>{data.path.map((part) => part.name).join(GAP)}</bdi>
              </Link>
            </span>
          ) : record?.nowhere ? (
            `none needed: ${NOWHERE_WORDS[record.nowhere]}`
          ) : (
            'not known'
          ),
        },
        ...(record?.at && 'spot' in record.at ? [{ label: 'Where exactly', value: <Name>{record.at.spot}</Name> }] : []),
        ...(record && record.kind !== 'unknown' ? [{ label: 'Kind', value: GEAR_LABELS[record.kind] }] : []),
        ...(record?.model ? [{ label: 'Model', value: record.model, mono: true }] : []),
        ...(record?.ports ? [{ label: 'Ports', value: record.ports, mono: true }] : []),
        ...(record?.asset ? [{ label: 'Asset number', value: record.asset, mono: true }] : []),
        ...(record?.serial ? [{ label: 'Serial number', value: record.serial, mono: true }] : []),
        ...(record?.macs?.length ? [{ label: 'MAC addresses', value: record.macs.join(', '), mono: true }] : []),
        ...(record?.belongs && record.belongs !== 'us' ? [{ label: 'Belongs to', value: BELONGS[record.belongs] }] : []),
        ...(record?.use ? [{ label: 'What it is for', value: <Name>{useName(record.use, settings?.uses ?? [])}</Name> }] : []),
        ...own.flatMap((field) => {
          const shown = ownShown(field, record?.fields?.[field.key]);
          return shown ? [{ label: field.name, value: <Name>{shown}</Name> }] : [];
        }),
        ...(record?.notes ? [{ label: 'Notes', value: <span className={styles.notes} dir="auto">{record.notes}</span> }] : []),
      ]
    : [];

  // Three buttons with words are wider than a telephone.
  const keepOff = () => data && askPlace({ ask: 'keep_off', ref: of, name: data.name });
  return (
    <Drawer
      open
      onClose={onClose}
      title={data?.name ?? 'A thing'}
      {...(data?.state ? { description: <StateText state={data.state} /> } : {})}
      footer={
        data && (
          <>
            {isNarrow ? (
              <IconButton icon={Hand} aria-label="Do not touch…" onClick={keepOff} />
            ) : (
              <Button icon={Hand} onClick={keepOff}>
                Do not touch…
              </Button>
            )}
            <Button icon={PencilLine} onClick={() => setEditing(true)}>
              Edit
            </Button>
            <Button
              variant="primary"
              icon={MapPin}
              onClick={() => onPut({ ref: of, name: data.name })}
            >
              Place…
            </Button>
          </>
        )
      }
    >
      {page.isError && !data ? (
        <ErrorState title="It could not be read" error={page.error} onRetry={() => void page.refetch()} />
      ) : !data ? (
        <Skeleton height={200} />
      ) : (
        <div className={styles.thing}>
          {record?.keep_off && (
            <p className={styles.off}>
              <Icon icon={Hand} size={14} />
              <span>
                <strong>Do not touch:</strong> <bdi>{record.keep_off.why}</bdi>.
                {record.keep_off.whose && <> Ask <Name>{record.keep_off.whose}</Name>.</>}
              </span>
            </p>
          )}
          {isAway && <p className={styles.quiet}>It was put aside. Placing it brings it back.</p>}
          {data.state?.why && <p className={styles.why}>{data.state.why}</p>}
          <KeyValue items={facts} />
          {deviceId && (
            <Link to={`/devices/${deviceId}`} className={styles.device}>
              <Icon icon={Server} size={14} /> Open the device
            </Link>
          )}
          <SecretsCard of={of} name={data.name} locked={isAway} />
          <Panel title="Done with it last">
            {history.isError && !history.data ? (
              <p role="alert">The history could not be read: {history.error.message}</p>
            ) : !history.data ? (
              <Skeleton height={40} />
            ) : history.data.rows.length === 0 ? (
              <p className={styles.quiet}>Nobody wrote anything about it yet.</p>
            ) : (
              <ul className={styles.steps}>
                {history.data.rows.map((step) => (
                  <li key={step.step}>
                    <span className={styles.quiet}>
                      <When at={step.at} how="lately" />, <Name>{step.by.name}</Name>
                    </span>
                    <span>{step.title}</span>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      )}
    </Drawer>
  );
}
