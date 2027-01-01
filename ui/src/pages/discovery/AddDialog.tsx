/**
 * Adding finds to the inventory: a preview first, then the add.
 *
 * `discovery.preview` and `discovery.add` take the same parameters, so the
 * table here is exactly what the add will do — the names it will give
 * (one that is taken, or that several rows would get, has the address
 * appended), the device type, the transport, how it will be monitored, and
 * every row it will skip with the engine's reason. The credential attached is
 * not tried: that would be a login, and the first login is the person's own
 * act.
 *
 * What is added is what the person ticked, or every new find when they asked
 * for that in so many words. The second is a preview of `all: true`, and then
 * an add of the addresses that preview listed: "every new find" at the moment
 * of the add could be more than what was on screen, because a scan that still
 * runs goes on finding.
 */

import { CirclePlus } from 'lucide-react';
import { useEffect, useId, useMemo, useState } from 'react';
import { Link } from 'react-router';
import type { AddParams, AddPreview, AddResult, PreviewRow, SuggestedTransport } from '@/api/types/discovery';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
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
import { usePlaceField } from '@/pages/places/at/usePlaceField';
import { wasRefused } from './requests';
import styles from './Dialogs.module.css';

/** Which finds: the ticked addresses, or every new find of the scan. */
export type AddWhat = readonly string[] | 'all';

export interface AddDialogProps {
  open: boolean;
  scanId: string;
  /** The ticked addresses (never empty while the dialog is open), or `all`. */
  what: AddWhat;
  /** The scan is still finding; what it finds after the preview is not in it. */
  running?: boolean;
  onClose: () => void;
  /** Called once the engine has answered the add, whatever it created. */
  onAdded?: (result: AddResult) => void;
}

export interface Defaults {
  site: string;
  role: string;
  tags: string[];
  credentialId: string;
  transport: '' | SuggestedTransport;
  monitor: boolean;
}

export const EMPTY_DEFAULTS: Defaults = {
  site: '',
  role: '',
  tags: [],
  credentialId: '',
  transport: '',
  monitor: true,
};

const TRANSPORTS: { value: Defaults['transport']; label: string }[] = [
  { value: '', label: 'As each find suggests' },
  { value: 'ssh', label: 'SSH' },
  { value: 'telnet', label: 'Telnet' },
  { value: 'none', label: 'None: monitor only' },
];

/** The params of the preview, from the form: only what the person set is sent. */
export function addParams(scanId: string, what: AddWhat, defaults: Defaults): AddParams {
  const set: NonNullable<AddParams['defaults']> = {};
  if (defaults.site.trim()) set.site = defaults.site.trim();
  if (defaults.role.trim()) set.role = defaults.role.trim().toLowerCase();
  if (defaults.tags.length > 0) set.tags = [...defaults.tags];
  if (defaults.credentialId) set.credential_id = defaults.credentialId;
  if (defaults.transport) set.transport = defaults.transport;
  if (!defaults.monitor) set.monitor = false;
  return what === 'all'
    ? { scan_id: scanId, all: true, defaults: set }
    : { scan_id: scanId, addresses: [...what], defaults: set };
}

/**
 * The params of the add, once the preview is on screen. Ticked finds are sent
 * as ticked, so that one the preview skips is reported with its reason; for
 * "every new find" the finds are the ones the preview listed, and no others.
 */
export function confirmedParams(params: AddParams, preview: AddPreview): AddParams {
  if (!params.all) return params;
  return {
    scan_id: params.scan_id,
    addresses: preview.rows.filter((row) => row.status === 'new').map((row) => row.address),
    ...(params.defaults ? { defaults: params.defaults } : {}),
  };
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

const TRANSPORT_LABEL: Record<string, string> = { ssh: 'SSH', telnet: 'Telnet', none: 'None' };

/** How an added device will be watched, and the sentence behind it. */
export function watchLabel(row: Pick<PreviewRow, 'monitor' | 'monitor_snmp' | 'snmp_port'>): {
  label: string;
  detail: string;
} {
  const snmp = row.snmp_port === null ? 'SNMP' : `SNMP :${row.snmp_port}`;
  const how = row.monitor_snmp ? `ping, ${snmp}` : 'ping';
  if (!row.monitor) {
    return {
      label: 'not monitored',
      detail: `Joins with monitoring off, set up for ${row.monitor_snmp ? 'ping and SNMP' : 'ping'} for whenever it is switched on`,
    };
  }
  return {
    label: how,
    detail: row.monitor_snmp
      ? `Monitored by ping, and over SNMP with the credential${row.snmp_port === null ? '' : ' and on the port'} that answered the scan`
      : 'Monitored by ping; no SNMP agent answered the scan',
  };
}

/**
 * The whole name, for a column that cuts a long one, and what it rests on:
 * what the device or the name server said, or why its address stands in it.
 */
function nameDetail(row: PreviewRow): string {
  const why = row.evidence.filter((entry) => entry.field === 'suggested.name').at(-1)?.detail;
  return why ? `${row.name}: ${why}` : row.name;
}

/**
 * The widths are what each column's content takes, and together the 720 px of
 * the dialog: an address is never cut off in what someone is about to create.
 */
const COLUMNS: TableColumn<PreviewRow>[] = [
  {
    id: 'address',
    header: 'Address',
    cell: (row) => <span title={row.address}>{row.address}</span>,
    compare: (a, b) => compareIp(a.address, b.address),
    mono: true,
    required: true,
    width: 134,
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
    width: 134,
  },
  {
    id: 'name',
    header: 'Name',
    cell: (row) => (row.status === 'new' ? <span title={nameDetail(row)}>{row.name}</span> : '—'),
  },
  {
    id: 'type',
    header: 'Device type',
    cell: (row) =>
      row.profile ? (
        <span title={row.profile}>{row.profile}</span>
      ) : (
        <span className={styles.quiet} title="No device type matched: it is detected on the first connection">
          detected later
        </span>
      ),
    width: 112,
  },
  {
    id: 'reach',
    header: 'Transport · watch',
    cell: (row) => {
      const watch = watchLabel(row);
      return (
        <span title={watch.detail}>
          {TRANSPORT_LABEL[row.transport] ?? row.transport} · {watch.label}
        </span>
      );
    },
    width: 174,
  },
];

export function AddDialog({ open, scanId, what, running = false, onClose, onAdded }: AddDialogProps) {
  const [defaults, setDefaults] = useState<Defaults>(EMPTY_DEFAULTS);
  const [result, setResult] = useState<AddResult | null>(null);
  const credentials = useCredentials();
  const facets = useFacets();
  const devices = useDevices();
  const add = useAdd();
  const listId = useId();

  // A new set of finds is a new question: what was typed for the last one
  // does not carry over, and neither does its answer.
  const key = `${scanId}|${what === 'all' ? 'all' : what.join(',')}`;
  useEffect(() => {
    setDefaults(EMPTY_DEFAULTS);
    setResult(null);
    place.reset();
    add.reset();
  }, [key]);

  // Only what is typed waits. The finds are asked about as they are chosen: the
  // ones before them, or none, would be previewed first, and none is refused.
  const settled = useSettled(defaults);
  const params = useMemo(() => addParams(scanId, what, settled), [scanId, what, settled]);
  const asking = open && (what === 'all' || what.length > 0) && result === null;
  const preview = usePreview(asking ? params : null);
  const stale = settled !== defaults;
  const names = (preview.data?.rows ?? []).flatMap((row) => (row.status === 'new' ? [row.name] : []));
  const place = usePlaceField({ names, hint: 'One for all of them. Empty: none.' });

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
    if (!preview.data || toAdd === 0) return;
    add.mutate(confirmedParams(params, preview.data), {
      onSuccess: (answer) => {
        setResult(answer);
        onAdded?.(answer);
        // The name is only said where it is one; then the preview knows it.
        const name = preview.data?.rows.find((row) => row.status === 'new')?.name ?? '';
        void place.put(answer.created.map((id) => ({ id, name })));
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
      title={what === 'all' ? 'Add every new find to the inventory' : `Add ${plural(what.length, 'find')} to the inventory`}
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
        {place.field}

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

        <div className={styles.choice}>
          <Checkbox
            checked={defaults.monitor}
            onChange={(event) => setDefaults({ ...defaults, monitor: event.target.checked })}
          >
            Monitor them
          </Checkbox>
          <p className={styles.quiet}>
            {defaults.monitor
              ? 'Reachability by ping, and over SNMP where an agent answered the scan, with the credential that answered.'
              : 'They join with monitoring switched off, set up so that it only has to be switched on.'}
          </p>
        </div>

        {preview.error && (
          <p className={styles.error} role="alert">
            The preview could not be made: {preview.error.message}
          </p>
        )}
        {add.error && (
          <p className={styles.error} role="alert">
            {wasRefused(add.error)
              ? `Nothing was added: ${add.error.message}`
              : `${add.error.message} No answer says whether they were added; some of them may be in the inventory. Adding again is safe: what is there by then is skipped.`}
          </p>
        )}

        <p className={styles.tableTitle}>
          {preview.data
            ? `${plural(preview.data.new, 'device')} will be added · ${formatCount(preview.data.skipped)} skipped`
            : 'Asking the engine what would be created…'}
        </p>
        {what === 'all' && running && (
          <p className={styles.quiet}>
            The scan is still running. What it finds from now on is not in this list, and is not added.
          </p>
        )}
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
