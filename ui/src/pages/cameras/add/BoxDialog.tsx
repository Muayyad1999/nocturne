/**
 * What an offer of the list leads to: naming the switch nobody can ask that is
 * behind a port, so that every camera on it has a building, or writing which
 * camera is on which port of a box somebody has open in front of them.
 */

import { useMemo, useState } from 'react';
import type { CameraRow } from '@/api/types/cameras/list';
import type { SwitchRow } from '@/api/types/cameras/place';
import { toRpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { useCameras, useSaving, useSwitches } from '../frame/data';
import { errorKey, Sheet } from '../sheet/Sheet';
import { cellOf, type SheetValues } from '../sheet/cells';
import { ADD, BOX, RESULT } from '../words/add';
import { LIST, portName } from '../words/list';
import { writeDownBox } from './list';
import styles from './Add.module.css';

export interface BoxDialogProps {
  /** A switch with `port`, or a box. */
  device: string;
  port?: string;
  onClose: () => void;
}

export function BoxDialog({ device, port, onClose }: BoxDialogProps) {
  const switches = useSwitches();
  const cameras = useCameras({ on: device });
  const carrier = switches.data?.find((row) => row.device_id === device);
  const ready = switches.data && cameras.data && !cameras.isPlaceholderData;
  if (ready && carrier) {
    return port ? (
      <NameBox
        carrier={carrier}
        port={port}
        rows={cameras.data.rows.filter(
          (row) => row.where.switch?.device_id === device && row.where.switch.port === port && !row.where.box,
        )}
        buildings={[...new Set(switches.data.map((row) => row.building))].filter(Boolean)}
        onClose={onClose}
      />
    ) : (
      <BoxPorts carrier={carrier} rows={cameras.data.rows} onClose={onClose} />
    );
  }
  const error = switches.error ?? cameras.error;
  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={BOX.portsTitle(carrier?.name ?? '…')}
      footer={<Button onClick={onClose}>{ADD.close}</Button>}
    >
      {error ? (
        <ErrorState size="compact" title={LIST.loadFailed} error={error} />
      ) : ready ? (
        <p>{BOX.gone}</p>
      ) : (
        <Skeleton height={120} shape="block" />
      )}
    </Dialog>
  );
}

interface NameBoxProps {
  carrier: SwitchRow;
  port: string;
  rows: readonly CameraRow[];
  buildings: readonly string[];
  onClose: () => void;
}

function NameBox({ carrier, port, rows, buildings, onClose }: NameBoxProps) {
  const at = portName(carrier.name, port);
  const [name, setName] = useState('');
  const [building, setBuilding] = useState(carrier.building);
  const [failed, setFailed] = useState<string>();
  const [running, setRunning] = useState(false);
  const { offerUndo } = useSaving();

  const run = async () => {
    if (!name.trim()) {
      setFailed(BOX.noName);
      return;
    }
    setRunning(true);
    try {
      const made = await writeDownBox({
        name: name.trim(),
        ...(building.trim() ? { building: building.trim() } : {}),
        hangs_on: carrier.name,
        port,
      });
      offerUndo(RESULT.boxes(1), made.step, BOX.named(name.trim(), at, rows.length));
      onClose();
    } catch (error) {
      setFailed(toRpcError(error).message);
    } finally {
      setRunning(false);
    }
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      dismissible={!running}
      title={BOX.nameTitle(at)}
      description={BOX.nameHelp(rows.length)}
      footer={
        <>
          <Button onClick={onClose} disabled={running}>
            {ADD.cancel}
          </Button>
          <Button variant="primary" loading={running} onClick={() => void run()}>
            {BOX.nameRun}
          </Button>
        </>
      }
    >
      <form
        className={styles.fields}
        onSubmit={(event) => {
          event.preventDefault();
          void run();
        }}
      >
        <Field label={BOX.name} hint={BOX.nameHint} error={failed}>
          <Input
            data-autofocus
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              setFailed(undefined);
            }}
          />
        </Field>
        <Field label={BOX.building} hint={BOX.buildingHint}>
          <Input
            value={building}
            list="camera-box-buildings"
            onChange={(event) => setBuilding(event.target.value)}
          />
        </Field>
        <datalist id="camera-box-buildings">
          {buildings.map((one) => (
            <option key={one} value={one} />
          ))}
        </datalist>
        {/* Two fields and no button in the form: this one lets Enter send it. */}
        <button type="submit" hidden />
        {rows.length > 0 && (
          <p className={styles.quiet}>{rows.map((row) => row.name).join(', ')}</p>
        )}
      </form>
    </Dialog>
  );
}

function BoxPorts({ carrier, rows, onClose }: Omit<NameBoxProps, 'port' | 'buildings'>) {
  const before = useMemo<SheetValues>(
    () =>
      Object.fromEntries(
        rows.map((row) => [
          row.device_id,
          { port: (row.where.box?.device_id === carrier.device_id ? row.where.box.port : undefined) ?? '' },
        ]),
      ),
    [rows, carrier.device_id],
  );
  // Held from the moment it was opened: a reading that comes in meanwhile must
  // not take away what somebody on a ladder has just typed.
  const [start] = useState(before);
  const [values, setValues] = useState<SheetValues>(before);
  const [errors, setErrors] = useState<ReadonlyMap<string, string>>(new Map());
  const [failed, setFailed] = useState<string>();
  const { save, saving } = useSaving();

  const run = async () => {
    setErrors(new Map());
    setFailed(undefined);
    const edits = rows.flatMap((row) => {
      const port = cellOf(values, row.device_id, 'port').trim();
      if (port === cellOf(start, row.device_id, 'port')) return [];
      return [
        {
          device_id: row.device_id,
          rev: row.rev,
          set: { on_box: { box: carrier.device_id, ...(port ? { port } : {}) } },
        },
      ];
    });
    const saved = await save(edits, {
      title: BOX.step(carrier.name),
      names: new Map(rows.map((row) => [row.device_id, row.name])),
      onRefused: (error) => {
        const { device_id } = (error.details ?? {}) as { device_id?: string };
        if (device_id) setErrors(new Map([[errorKey(device_id, 'port'), error.message]]));
        else setFailed(error.message);
      },
    });
    if (saved) onClose();
  };

  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!saving}
      title={BOX.portsTitle(carrier.name)}
      description={BOX.portsHelp}
      footer={
        <>
          <Button onClick={onClose}>{ADD.cancel}</Button>
          <Button variant="primary" loading={saving} disabled={rows.length === 0} onClick={() => void run()}>
            {BOX.portsRun}
          </Button>
        </>
      }
    >
      <div className={styles.fields}>
        {failed && (
          <p role="alert" className={styles.failed}>
            {failed}
          </p>
        )}
        {rows.length === 0 ? (
          <p className={styles.quiet}>{BOX.noCameras}</p>
        ) : (
          <Sheet
            aria-label={BOX.portsTitle(carrier.name)}
            lead={[{ header: BOX.camera }, { header: BOX.seen }]}
            columns={[{ id: 'port', header: BOX.port, width: 110, mono: true }]}
            rows={rows.map((row) => ({
              key: row.device_id,
              label: row.name,
              lead: [
                <span key="name" title={row.name}>
                  {row.number === undefined ? row.name : `${row.number} · ${row.name}`}
                </span>,
                <span key="seen" title={row.where.line} className={styles.quiet}>
                  {row.where.line}
                </span>,
              ],
            }))}
            values={values}
            onChange={setValues}
            errors={errors}
            disabled={saving}
          />
        )}
      </div>
    </Dialog>
  );
}
