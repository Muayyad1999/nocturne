/** Writing where cameras hang, for what the network cannot say itself. */

import { useState } from 'react';
import type { CameraRow } from '@/api/types/cameras/list';
import { toRpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { useSaving, useSwitches } from '../frame/data';
import type { BarDialogProps } from '../frame/registry';
import { errorKey, Sheet } from '../sheet/Sheet';
import { cellOf, type SheetValues } from '../sheet/cells';
import { ADD, BOX, BOXES, PLACE_DIALOG } from '../words/add';
import { LIST, SELECTION } from '../words/list';
import { writeDownBox } from './list';
import styles from './Add.module.css';

const OTHER = 'other';

/** What all of them have in common, so that the field starts with it. */
function common(rows: readonly CameraRow[]): string {
  const carriers = new Set(rows.map((row) => (row.where.box ?? row.where.switch)?.device_id ?? ''));
  return carriers.size === 1 ? ([...carriers][0] ?? '') : '';
}

export function PlaceDialog({ rows, onClose }: BarDialogProps) {
  const switches = useSwitches();
  const [on, setOn] = useState(() => common(rows));
  const [name, setName] = useState('');
  const [building, setBuilding] = useState('');
  const [hangsOn, setHangsOn] = useState('');
  const [ports, setPorts] = useState<SheetValues>(() =>
    Object.fromEntries(rows.map((row) => [row.device_id, { port: row.where.box?.port ?? '' }])),
  );
  const [errors, setErrors] = useState<ReadonlyMap<string, string>>(new Map());
  const [failed, setFailed] = useState<string>();
  const [making, setMaking] = useState(false);
  const { save, saving, offerUndo } = useSaving();
  const busy = making || saving;
  const one = rows.length === 1 ? rows[0] : undefined;
  const buildings = [...new Set((switches.data ?? []).map((row) => row.building))].filter(Boolean);
  const groups = (['switch', 'box'] as const)
    .map((what) => ({ what, rows: (switches.data ?? []).filter((row) => row.what === what) }))
    .filter((group) => group.rows.length > 0);

  const write = (box: string | null, portOf: (id: string) => string) =>
    save(
      rows.map((row) => ({
        device_id: row.device_id,
        rev: row.rev,
        set: {
          on_box:
            box === null
              ? null
              : { box, ...(portOf(row.device_id) ? { port: portOf(row.device_id) } : {}) },
        },
      })),
      {
        title: PLACE_DIALOG.step(rows.length),
        names: new Map(rows.map((row) => [row.device_id, row.name])),
        onRefused: (error) => {
          const { device_id } = (error.details ?? {}) as { device_id?: string };
          if (device_id && !one) setErrors(new Map([[errorKey(device_id, 'port'), error.message]]));
          else setFailed(error.message);
        },
      },
    );

  const run = async () => {
    setFailed(undefined);
    setErrors(new Map());
    let box = on;
    if (on === OTHER) {
      if (!name.trim()) {
        setFailed(BOX.noName);
        return;
      }
      setMaking(true);
      try {
        const made = await writeDownBox({
          name: name.trim(),
          ...(building.trim() ? { building: building.trim() } : {}),
          ...(hangsOn.trim() ? { hangs_on: hangsOn.trim() } : {}),
        });
        box = made.id;
        // It is there now, whatever becomes of the rest: a second try uses it.
        setOn(made.id);
        offerUndo(PLACE_DIALOG.boxMade(name.trim()), made.step);
      } catch (error) {
        setFailed(toRpcError(error).message);
        return;
      } finally {
        setMaking(false);
      }
    }
    if (!box) {
      setFailed(PLACE_DIALOG.choose);
      return;
    }
    if (await write(box, (id) => cellOf(ports, id, 'port').trim())) onClose();
  };

  const written = rows.some((row) => row.where.box && row.where.word !== 'behind');
  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!busy}
      title={one ? PLACE_DIALOG.titleOne(one.name) : PLACE_DIALOG.title}
      description={PLACE_DIALOG.help}
      footer={
        <>
          {written && (
            <Button
              variant="ghost"
              disabled={busy}
              onClick={() => void write(null, () => '').then((saved) => saved && onClose())}
            >
              {PLACE_DIALOG.clear}
            </Button>
          )}
          <Button onClick={onClose} disabled={busy}>
            {ADD.cancel}
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void run()}>
            {PLACE_DIALOG.run}
          </Button>
        </>
      }
    >
      <div className={styles.fields}>
        {one && <p className={styles.quiet}>{one.where.line}</p>}
        {switches.isError && <ErrorState size="compact" title={LIST.loadFailed} error={switches.error} />}
        <Field label={PLACE_DIALOG.on} hint={PLACE_DIALOG.onHint} error={failed}>
          <Select
            data-autofocus
            value={on}
            onChange={(event) => {
              setOn(event.target.value);
              setFailed(undefined);
            }}
          >
            <option value="" disabled>
              {PLACE_DIALOG.choose}
            </option>
            {groups.map((group) => (
              <optgroup key={group.what} label={PLACE_DIALOG.groups[group.what]}>
                {group.rows.map((row) => (
                  <option key={row.device_id} value={row.device_id}>
                    {row.building ? `${row.name} · ${row.building}` : row.name}
                  </option>
                ))}
              </optgroup>
            ))}
            <option value={OTHER}>{PLACE_DIALOG.other}</option>
          </Select>
        </Field>
        {on === OTHER && (
          <>
            <Field label={BOX.name} hint={BOX.nameHint} required>
              <Input value={name} onChange={(event) => setName(event.target.value)} />
            </Field>
            <Field label={BOX.building}>
              <Input
                value={building}
                list="camera-place-buildings"
                onChange={(event) => setBuilding(event.target.value)}
              />
            </Field>
            <Field label={BOXES.hangsOn} hint={PLACE_DIALOG.hangsOnHint}>
              <Input
                mono
                value={hangsOn}
                placeholder={BOXES.hangsOnHint}
                onChange={(event) => setHangsOn(event.target.value)}
              />
            </Field>
            <datalist id="camera-place-buildings">
              {buildings.map((building) => (
                <option key={building} value={building} />
              ))}
            </datalist>
          </>
        )}
        {one ? (
          <Field label={PLACE_DIALOG.port} hint={PLACE_DIALOG.portHint}>
            <Input
              mono
              value={cellOf(ports, one.device_id, 'port')}
              onChange={(event) => setPorts({ [one.device_id]: { port: event.target.value } })}
            />
          </Field>
        ) : (
          <Sheet
            aria-label={SELECTION.place}
            lead={[{ header: BOX.camera }]}
            columns={[{ id: 'port', header: PLACE_DIALOG.port, width: 120, mono: true }]}
            rows={rows.map((row) => ({ key: row.device_id, label: row.name, lead: [nameOf(row)] }))}
            values={ports}
            onChange={setPorts}
            errors={errors}
            disabled={busy}
          />
        )}
      </div>
    </Dialog>
  );
}

function nameOf(row: CameraRow): string {
  return row.number === undefined ? row.name : `${row.number} · ${row.name}`;
}
