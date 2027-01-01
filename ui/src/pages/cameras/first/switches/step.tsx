import { KeyRound, Plus, Radar, RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { useNavigate } from 'react-router';
import { useQueryClient } from '@tanstack/react-query';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { invalidateMethods, useRpc } from '@/api/hooks';
import type { Credential } from '@/api/types/core';
import { DESTINATIONS } from '@/app/destinations';
import { Button } from '@/design/Button';
import { ErrorState } from '@/design/ErrorState';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { useSwitches } from '../../frame/data';
import type { FirstStep } from '../../frame/registry';
import { useNarrow } from '../../frame/useNarrow';
import { useOffers } from '../../offers';
import { errorKey, Sheet } from '../../sheet/Sheet';
import { cellOf, type SheetValues } from '../../sheet/sheet';
import { SWITCHES } from '../../words/first';
import { SAVED } from '../../words/list';
import styles from '../First.module.css';
import { giveLogin } from './login';

/** The screen that looks for devices, in a build that has one. */
const FIND = DESTINATIONS.find((one) => one.id === 'discovery');

function Switches() {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const switches = useSwitches();
  const credentials = useRpc<Credential[]>('credentials.list', undefined, {
    invalidateOn: ['credentials.changed'],
  });
  const offers = useOffers();
  const narrow = useNarrow();
  // Only what was typed here: what somebody else writes shows through.
  const [typed, setTyped] = useState<SheetValues>({});
  const [errors, setErrors] = useState<ReadonlyMap<string, string>>(new Map());
  const [saving, setSaving] = useState(false);
  const [login, setLogin] = useState('');
  const [trying, setTrying] = useState<string>();
  const [stopped, setStopped] = useState<string>();

  if (switches.isError) {
    return (
      <ErrorState
        size="compact"
        title={SWITCHES.loadFailed}
        error={switches.error}
        onRetry={() => void switches.refetch()}
      />
    );
  }
  if (!switches.data) return <Skeleton height={120} shape="block" />;
  const rows = switches.data;
  const readable = rows.filter((row) => row.what === 'switch');
  if (rows.length === 0) {
    return (
      <>
        <p className={styles.lead}>
          {SWITCHES.none} {SWITCHES.noneWhy}
        </p>
        <div className={styles.actions}>
          {FIND && (
            <Button icon={Radar} onClick={() => void navigate(FIND.path)}>
              {SWITCHES.find}
            </Button>
          )}
          <Button variant="primary" icon={Plus} onClick={() => void navigate('/devices')}>
            {SWITCHES.addDevice}
          </Button>
        </div>
      </>
    );
  }

  const buildings = [...new Set(rows.map((row) => row.building))].filter(Boolean);
  const values: SheetValues = Object.fromEntries(
    rows.map((row) => [
      row.device_id,
      { building: typed[row.device_id]?.building ?? row.building },
    ]),
  );
  const changed = rows.filter((row) => cellOf(values, row.device_id, 'building').trim() !== row.building);
  const without = readable.filter((row) => !row.login);
  const unread = readable.filter((row) => row.login && row.read_at === undefined);

  const write = async (wanted: { id: string; building: string }[]): Promise<Map<string, string>> => {
    const failed = new Map<string, string>();
    for (const one of wanted) {
      try {
        await rpc('devices.update', { id: one.id, site: one.building });
      } catch (error) {
        failed.set(errorKey(one.id, 'building'), toRpcError(error).message);
      }
    }
    await invalidateMethods(queryClient, ['cameras.', 'devices.']);
    return failed;
  };

  const save = async () => {
    setSaving(true);
    const before = changed.map((row) => ({ id: row.device_id, building: row.building }));
    const wanted = changed.map((row) => ({
      id: row.device_id,
      building: cellOf(values, row.device_id, 'building').trim(),
    }));
    const failed = await write(wanted);
    setErrors(failed);
    // What was written is read again; what was refused stays to be corrected.
    setTyped(
      Object.fromEntries(
        wanted
          .filter((one) => failed.has(errorKey(one.id, 'building')))
          .map((one) => [one.id, { building: one.building }]),
      ),
    );
    setSaving(false);
    const written = before.filter((one) => !failed.has(errorKey(one.id, 'building')));
    if (failed.size > 0) toast.error(SWITCHES.notSaved(failed.size), { description: [...failed.values()][0] });
    if (written.length === 0) return;
    toast.success(SWITCHES.saved(written.length), {
      description: SWITCHES.savedWhy,
      action: {
        label: SAVED.undo,
        onSelect: () =>
          void write(written).then((left) =>
            left.size > 0
              ? toast.error(SWITCHES.notSaved(left.size), { description: [...left.values()][0] })
              : toast.success(SWITCHES.takenBack),
          ),
      },
    });
  };

  const tryLogin = async () => {
    setStopped(undefined);
    setTrying('');
    try {
      const tried = await giveLogin(without, login, setTrying);
      if ('stopped' in tried) setStopped(SWITCHES.loginStopped(tried.stopped.name, tried.stopped.why));
      else toast.success(SWITCHES.loginTook(tried.took.length, without.length));
      if (tried.took.length > 0) void offers.readSwitches(tried.took, SWITCHES.readOnes(tried.took.length));
    } catch (error) {
      setStopped(`${SWITCHES.loginFailed}: ${toRpcError(error).message}`);
    } finally {
      setTrying(undefined);
      await invalidateMethods(queryClient, ['cameras.', 'devices.']);
    }
  };

  const stateOf = (row: (typeof rows)[number]) => {
    if (row.what === 'box') return SWITCHES.box;
    if (row.why) return row.why;
    if (row.read_at !== undefined) return <TimeAgo at={row.read_at} />;
    return row.login ? SWITCHES.readNever : SWITCHES.noLogin;
  };

  return (
    <>
      <p className={styles.lead}>
        {SWITCHES.lead}{' '}
        {SWITCHES.said(
          rows.length,
          readable.filter((row) => row.read_at !== undefined).length,
          rows.filter((row) => row.building).length,
        )}
      </p>

      {without.length > 0 && (
        <div className={styles.login}>
          <p>{SWITCHES.loginHelp(without.length)}</p>
          {credentials.data?.length === 0 ? (
            <div className={styles.actions}>
              <span className={styles.quiet}>{SWITCHES.loginNone}</span>
              <Button size="sm" icon={KeyRound} onClick={() => void navigate('/settings/credentials')}>
                {SWITCHES.loginMake}
              </Button>
            </div>
          ) : (
            <div className={styles.actions}>
              <Select
                size="sm"
                aria-label={SWITCHES.login}
                value={login}
                onChange={(event) => setLogin(event.target.value)}
              >
                <option value="">{SWITCHES.loginChoose}</option>
                {credentials.data?.map((one) => (
                  <option key={one.id} value={one.id}>
                    {one.name}
                  </option>
                ))}
              </Select>
              <Button
                size="sm"
                disabled={login === ''}
                loading={trying !== undefined}
                onClick={() => void tryLogin()}
              >
                {SWITCHES.loginTry(without.length)}
              </Button>
              {trying && (
                <span role="status" className={styles.quiet}>
                  {SWITCHES.loginTrying(trying)}
                </span>
              )}
            </div>
          )}
          {stopped && (
            <p role="alert" className={styles.warn}>
              {stopped}
            </p>
          )}
        </div>
      )}

      {unread.length > 0 && (
        <div className={styles.actions}>
          <span>{SWITCHES.unread(unread.length)}</span>
          <Button
            size="sm"
            icon={RefreshCw}
            loading={offers.busy}
            onClick={() =>
              void offers.readSwitches(
                unread.map((row) => row.device_id),
                SWITCHES.readOnes(unread.length),
              )
            }
          >
            {SWITCHES.read}
          </Button>
        </div>
      )}

      <Sheet
        aria-label={SWITCHES.table}
        lead={[
          { header: SWITCHES.name },
          // On a phone the one thing to fill in must be in sight.
          ...(narrow ? [] : [{ header: SWITCHES.state }, { header: SWITCHES.cameras, width: 86 }]),
        ]}
        columns={[
          {
            id: 'building',
            header: SWITCHES.building,
            suggest: buildings,
            placeholder: SWITCHES.buildingHint,
          },
        ]}
        rows={rows.map((row) => ({
          key: row.device_id,
          label: row.name,
          lead: narrow ? [row.name] : [row.name, stateOf(row), row.cameras],
        }))}
        values={values}
        onChange={setTyped}
        errors={errors}
        disabled={saving}
      />
      <div className={styles.actions}>
        <Button
          variant={changed.length > 0 ? 'primary' : 'secondary'}
          disabled={changed.length === 0}
          loading={saving}
          onClick={() => void save()}
        >
          {SWITCHES.save(changed.length)}
        </Button>
      </div>
    </>
  );
}

export const step: FirstStep = {
  id: 'switches',
  order: 10,
  title: SWITCHES.title,
  requires: 'cameras.switches',
  Body: Switches,
};
