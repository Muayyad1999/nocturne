/**
 * Adding finds to the inventory: a preview first, then the add.
 *
 * `discovery.preview` and `discovery.add` take the same parameters, so the
 * table here is exactly what the add will do — the names it will give
 * (a clashing one gets the address appended), the device type, the
 * transport, whether SNMP monitoring will be on, and every row it will skip
 * with the engine's reason. Two things are said rather than offered:
 *
 * * every added device is monitored — by ping, and over SNMP where an agent
 *   answered — because that is what the engine does whatever it is asked
 *   (it accepts a `monitor` default and does not read it);
 * * the credential attached is not tried: that would be a login, and the
 *   first login is the person's own act.
 *
 * The addresses are always the ones the person ticked. An empty list means
 * "every new find" to the engine, so this dialog never sends one.
 */

import { CirclePlus } from 'lucide-react';
import { useEffect, useId, useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { AddParams, AddResult, PreviewRow, SuggestedTransport } from '@/api/types/discovery';
import { Button } from '@/design/Button';
import { Combobox, type ComboboxOption } from '@/design/Combobox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { StatusPill } from '@/design/StatusPill';
import { Table, type TableColumn } from '@/design/Table';
import { TagInput } from '@/design/TagInput';
import { formatCount, plural } from '@/lib/format';
import { compareIp } from '@/lib/net';
import { useAdd, useCredentials, useDevices, useFacets, usePreview } from './data';
import styles from './Dialogs.module.css';

export interface AddDialogProps {
  open: boolean;
  scanId: string;
  /** The ticked addresses. Never empty while the dialog is open. */
  addresses: readonly string[];
  onClose: () => void;
  /** Called once the engine has answered the add, whatever it created. */
  onAdded?: (result: AddResult) => void;
}

interface Defaults {
  site: string;
  role: string;
  tags: string[];
  credentialId: string;
  transport: '' | SuggestedTransport;
}

const EMPTY_DEFAULTS: Defaults = { site: '', role: '', tags: [], credentialId: '', transport: '' };

const TRANSPORTS: { value: Defaults['transport']; label: string }[] = [
  { value: '', label: 'As each find suggests' },
  { value: 'ssh', label: 'SSH' },
  { value: 'telnet', label: 'Telnet' },
  { value: 'none', label: 'None: monitor only' },
];

/** The params of both calls, from the form: only what the person set is sent. */
export function addParams(scanId: string, addresses: readonly string[], defaults: Defaults): AddParams {
  const set: NonNullable<AddParams['defaults']> = {};
  if (defaults.site.trim()) set.site = defaults.site.trim();
  if (defaults.role.trim()) set.role = defaults.role.trim().toLowerCase();
  if (defaults.tags.length > 0) set.tags = [...defaults.tags];
  if (defaults.credentialId) set.credential_id = defaults.credentialId;
  if (defaults.transport) set.transport = defaults.transport;
  return { scan_id: scanId, addresses: [...addresses], defaults: set };
}

/** Typing in the site field should not ask for a preview per keystroke. */
function useSettled<T>(value: T, delay = 300): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), delay);
    return () => clearTimeout(timer);
  }, [value, delay]);
  return settled;
}

const TRANSPORT_LABEL: Record<string, string> = { ssh: 'SSH', telnet: 'Telnet', none: 'None', serial: 'Serial' };

const COLUMNS: TableColumn<PreviewRow>[] = [
  {
    id: 'address',
    header: 'Address',
    cell: (row) => row.address,
    compare: (a, b) => compareIp(a.address, b.address),
    mono: true,
    required: true,
    width: 120,
  },
  {
    id: 'outcome',
    header: 'Outcome',
    cell: (row) =>
      row.status === 'new' ? (
        <StatusPill tone="info" icon={CirclePlus}>
          Will be added
        </StatusPill>
      ) : (
        <span title={row.reason ?? undefined}>Skipped: {row.reason ?? 'no reason given'}</span>
      ),
    width: 160,
  },
  {
    id: 'name',
    header: 'Name',
    cell: (row) => (row.status === 'new' ? row.name : '—'),
  },
  {
    id: 'type',
    header: 'Device type',
    cell: (row) =>
      row.profile ? (
        row.profile
      ) : (
        <span className={styles.quiet} title="No device type matched: it is detected on the first connection">
          detected later
        </span>
      ),
  },
  {
    id: 'reach',
    header: 'Transport · watch',
    cell: (row) => (
      <span
        title={
          row.monitor_snmp
            ? 'Monitored by ping, and over SNMP with the credential that answered the scan'
            : 'Monitored by ping; no SNMP agent answered the scan'
        }
      >
        {TRANSPORT_LABEL[row.transport] ?? row.transport} · {row.monitor_snmp ? 'ping, SNMP' : 'ping'}
      </span>
    ),
    width: 160,
  },
];

export function AddDialog({ open, scanId, addresses, onClose, onAdded }: AddDialogProps) {
  const [defaults, setDefaults] = useState<Defaults>(EMPTY_DEFAULTS);
  const [result, setResult] = useState<AddResult | null>(null);
  const credentials = useCredentials();
  const facets = useFacets();
  const devices = useDevices();
  const add = useAdd();
  const listId = useId();

  // A new set of addresses is a new question: what was typed for the last
  // one does not carry over, and neither does its answer.
  const key = `${scanId}|${addresses.join(',')}`;
  useEffect(() => {
    setDefaults(EMPTY_DEFAULTS);
    setResult(null);
    add.reset();
  }, [key]);

  const params = useMemo(() => addParams(scanId, addresses, defaults), [scanId, addresses, defaults]);
  const settled = useSettled(params);
  const asking = open && addresses.length > 0 && result === null;
  const preview = usePreview(asking ? settled : null);
  const stale = settled !== params;

  const credentialOptions: ComboboxOption[] = (credentials.data ?? []).map((credential) => ({
    value: credential.id,
    label: credential.name,
    description: credential.username || 'no user name',
  }));
  const sites = facets.data?.sites.map(([site]) => site).filter(Boolean) ?? [];
  const roles = facets.data?.roles.map(([role]) => role).filter(Boolean) ?? [];
  const toAdd = preview.data?.new ?? 0;

  const created = useMemo(() => {
    if (!result) return [];
    const byId = new Map((devices.data ?? []).map((device) => [device.id, device]));
    return result.created.map((id) => ({ id, device: byId.get(id) }));
  }, [result, devices.data]);

  const run = () => {
    if (addresses.length === 0) return;
    add.mutate(params, {
      onSuccess: (answer) => {
        setResult(answer);
        onAdded?.(answer);
      },
    });
  };

  if (result) {
    return (
      <Dialog
        open={open}
        onClose={onClose}
        size="md"
        title={
          result.created.length > 0
            ? `Added ${plural(result.created.length, 'device')}`
            : 'Nothing was added'
        }
        description="Nothing was logged into. The first connection to each is yours to make."
        footer={
          <Button variant="primary" onClick={onClose}>
            Close
          </Button>
        }
      >
        <div className={styles.form}>
          {created.length > 0 && (
            <ul className={styles.outcomes} aria-label="Added">
              {created.map(({ id, device }) => (
                <li key={id}>
                  <Link className={styles.link} to={`/devices/${id}`}>
                    {device ? device.name : id}
                  </Link>
                  {device && <span className={styles.mono}> {device.address}</span>}
                </li>
              ))}
            </ul>
          )}
          {result.skipped.length > 0 && (
            <>
              <p className={styles.tableTitle}>Skipped</p>
              <ul className={styles.outcomes} aria-label="Skipped">
                {result.skipped.map((row) => (
                  <li key={row.address}>
                    <span className={styles.mono}>{row.address}</span>: {row.reason}
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="lg"
      title={`Add ${plural(addresses.length, 'find')} to the inventory`}
      description="A preview first: this is exactly what will be created. Nothing is logged into, now or when you add them."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={CirclePlus}
            loading={add.isPending}
            disabled={toAdd === 0 || preview.isPending || stale || preview.error !== null}
            onClick={run}
          >
            {toAdd === 0 ? 'Nothing to add' : `Add ${plural(toAdd, 'device')}`}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <div className={styles.pair}>
          <Field label="Site" hint="For every device added. Empty: none.">
            <Input
              value={defaults.site}
              list={`${listId}-sites`}
              placeholder={sites[0] ?? 'HQ'}
              onChange={(event) => setDefaults({ ...defaults, site: event.target.value })}
            />
          </Field>
          <Field label="Role" hint="core, distribution, access, edge… Empty: what a neighbour reported, if anything.">
            <Input
              value={defaults.role}
              list={`${listId}-roles`}
              placeholder={roles[0] ?? 'access'}
              onChange={(event) => setDefaults({ ...defaults, role: event.target.value })}
            />
          </Field>
        </div>
        <datalist id={`${listId}-sites`}>
          {sites.map((site) => (
            <option key={site} value={site} />
          ))}
        </datalist>
        <datalist id={`${listId}-roles`}>
          {roles.map((role) => (
            <option key={role} value={role} />
          ))}
        </datalist>

        <div className={styles.pair}>
          <Field
            label="Credential to attach"
            hint={
              credentials.error
                ? 'The credentials could not be read; the devices are added without one.'
                : 'Chosen by name. It is not tried now: that would be a login.'
            }
          >
            <Combobox
              clearable
              options={credentialOptions}
              value={defaults.credentialId || null}
              onChange={(value) => setDefaults({ ...defaults, credentialId: value ?? '' })}
              placeholder="No credential"
              emptyText="No credential of that name"
              disabled={credentials.error !== null}
            />
          </Field>
          <Field label="Transport" hint="How the terminal and the collectors will reach them.">
            <Select
              value={defaults.transport}
              options={TRANSPORTS}
              onChange={(event) =>
                setDefaults({ ...defaults, transport: event.target.value as Defaults['transport'] })
              }
            />
          </Field>
        </div>

        <Field label="Tags" hint="Enter or a comma ends a tag.">
          <TagInput
            value={defaults.tags}
            onChange={(tags) => setDefaults({ ...defaults, tags })}
            placeholder="discovered"
          />
        </Field>

        <p className={styles.quiet}>
          Every device added is monitored: reachability by ping, and over SNMP where an agent
          answered the scan, with the credential that answered.
        </p>

        {preview.error && (
          <p className={styles.error} role="alert">
            The preview could not be made: {preview.error.message}
          </p>
        )}
        {add.error && (
          <p className={styles.error} role="alert">
            Nothing was added: {add.error.message}
          </p>
        )}

        <p className={styles.tableTitle}>
          {preview.data
            ? `${plural(preview.data.new, 'device')} will be added · ${formatCount(preview.data.skipped)} skipped`
            : 'Asking the engine what would be created…'}
        </p>
        <Table
          aria-label="What would be created"
          columns={COLUMNS}
          rows={preview.data?.rows ?? []}
          rowKey={(row) => row.address}
          loading={preview.isPending}
          density="compact"
          maxHeight={240}
          empty={<p className={styles.quiet}>No find is chosen.</p>}
        />
      </div>
    </Dialog>
  );
}
