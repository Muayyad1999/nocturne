/**
 * Starting a scan: a sweep of addresses, or a crawl out from devices already
 * managed.
 *
 * Scanning sends packets to machines nobody asked Nocturne to talk to, so
 * the drawer is plain about what will be sent: the targets as typed, whether
 * echo requests go out, the exact ports, and the SNMP credentials that will
 * be offered — by name, in the order they are tried, to every address; a
 * community never appears anywhere on this screen. A crawl from a lab device
 * says that nothing leaves the simulation. The settings bound every number,
 * and the bound is printed beside the field. Everything the engine refuses (a
 * range too large, public space, a bad target) is refused before a packet
 * leaves, and its sentence is shown here.
 */

import { Radar, Waypoints } from 'lucide-react';
import { useEffect, useId, useMemo, useState, type ReactNode } from 'react';
import type { Credential, DeviceRow } from '@/api/types/core';
import type { DiscoverySettings, SuggestedNetwork, Suggestions } from '@/api/types/discovery';
import type { RpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Panel } from '@/design/Panel';
import { RadioGroup } from '@/design/RadioGroup';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { LabPill } from '@/design/StatusPill';
import { Switch } from '@/design/Switch';
import { Table, type TableColumn } from '@/design/Table';
import { Textarea } from '@/design/Textarea';
import { formatCount, plural } from '@/lib/format';
import { compareIp } from '@/lib/net';
import {
  useCredentials,
  useDevices,
  useDiscoverySettings,
  useStartCrawl,
  useStartScan,
  useSuggestions,
} from './data';
import { tickedWith } from './reading';
import {
  buildCrawl,
  buildScan,
  depthChoices,
  emptyCrawl,
  emptySweep,
  portsHint,
  shownPorts,
  wasRefused,
  withTarget,
  type CrawlForm,
  type FormErrors,
  type SweepForm,
} from './requests';
import styles from './ScanDrawer.module.css';

export type ScanKindChoice = 'sweep' | 'crawl';

export interface ScanDrawerProps {
  open: boolean;
  kind: ScanKindChoice;
  /** Pre-filled targets, from a suggestion picked on the empty screen. */
  targets: string;
  onClose: () => void;
  onStarted: (scanId: string) => void;
}

/** SNMP access in words, without anything secret: the version and nothing else. */
export function snmpLabel(credential: Credential): string {
  const version = credential.snmp.version;
  if (version === 'v3') return 'SNMPv3';
  if (version === 'v2c') return 'SNMPv2c';
  if (version === 'v1') return 'SNMPv1';
  return version ? `SNMP ${version}` : 'no SNMP';
}

/** Credentials that can be offered to an SNMP agent: a community or a v3 user. */
export function snmpCredentials(credentials: readonly Credential[]): Credential[] {
  return credentials.filter((credential) => credential.snmp.version !== '' && credential.snmp.version !== 'none');
}

/** Why a suggested network cannot be swept as it stands, or null when it can. */
export function suggestionProblem(
  network: SuggestedNetwork,
  settings: DiscoverySettings | undefined,
): string | null {
  if (network.too_large) {
    return `${plural(network.hosts, 'address', 'addresses')}: more than one scan may cover under the settings. Type a smaller block of it instead.`;
  }
  if (network.needs_allow_public && settings?.allow_public !== true) {
    return 'Outside private address space: sweeping it needs public scans allowed under Settings → Discovery.';
  }
  return null;
}

function CredentialChoices({
  credentials,
  error,
  chosen,
  onChange,
}: {
  credentials: Credential[] | undefined;
  error: RpcError | null;
  chosen: readonly string[];
  onChange: (ids: string[]) => void;
}) {
  if (error) {
    return <p className={styles.note}>The credentials could not be read ({error.message}), so none can be offered.</p>;
  }
  if (!credentials) return <p className={styles.note}>Reading the credentials…</p>;
  const usable = snmpCredentials(credentials);
  if (usable.length === 0) {
    return (
      <p className={styles.note}>
        No credential holds an SNMP community or v3 user, so no agent can be asked. Without one a
        scan says little about what answers; add one under Settings → Credentials.
      </p>
    );
  }
  return (
    <div className={styles.choices}>
      {usable.map((credential) => (
        <Checkbox
          key={credential.id}
          checked={chosen.includes(credential.id)}
          onChange={(event) => {
            const next = event.target.checked
              ? usable.filter((entry) => entry.id === credential.id || chosen.includes(entry.id)).map((entry) => entry.id)
              : chosen.filter((id) => id !== credential.id);
            onChange(next);
          }}
        >
          {credential.name}
          <span className={styles.quiet}> · {snmpLabel(credential)}</span>
        </Checkbox>
      ))}
    </div>
  );
}

/**
 * A labelled group of controls (checkboxes, a table): a Field labels one
 * control, and a group of them is named by its heading instead.
 */
function Group({
  label,
  hint,
  error,
  children,
}: {
  label: string;
  hint?: string;
  error?: string;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div
      className={styles.group}
      role="group"
      aria-labelledby={`${id}-label`}
      aria-describedby={`${id}-hint`}
    >
      <p id={`${id}-label`} className={styles.groupLabel}>
        {label}
      </p>
      {children}
      <p id={`${id}-hint`} className={styles.groupHint} data-invalid={error ? true : undefined}>
        {error ?? hint}
      </p>
    </div>
  );
}

/**
 * Addresses outside private space: a choice when the settings allow them at
 * all, else the sentence that says so. While the settings are on their way
 * there is neither, because nobody has said which it is.
 */
function PublicSpace({
  settings,
  choice,
  refused,
  checked,
  onChange,
}: {
  settings: { data?: DiscoverySettings; error: RpcError | null };
  choice: string;
  refused: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  if (settings.data?.allow_public) {
    return (
      <Checkbox checked={checked} onChange={(event) => onChange(event.target.checked)}>
        {choice}
      </Checkbox>
    );
  }
  if (settings.data) return <p className={styles.note}>{refused}</p>;
  if (!settings.error) return null;
  return (
    <p className={styles.note}>
      The settings could not be read ({settings.error.message}), so addresses outside private space
      cannot be asked for.
    </p>
  );
}

function Suggested({
  suggestions,
  settings,
  onPick,
}: {
  suggestions: { data?: Suggestions; error: RpcError | null; isPending: boolean };
  settings: DiscoverySettings | undefined;
  onPick: (cidr: string) => void;
}) {
  if (suggestions.error) {
    return <p className={styles.note}>This machine's networks could not be read: {suggestions.error.message}</p>;
  }
  if (!suggestions.data) return <p className={styles.note}>Reading this machine's networks…</p>;
  const { networks, local } = suggestions.data;
  const heading = local ? "This machine's networks" : "The server's networks";
  if (networks.length === 0) {
    return (
      <p className={styles.note}>
        {local ? 'This machine' : 'The server'} is on no network that could be offered as a place to start.
      </p>
    );
  }
  return (
    <div className={styles.suggestions}>
      <p className={styles.suggestionsTitle}>
        {heading}
        {!local && (
          <span className={styles.quiet}> — where Nocturne runs, which may not be where you are</span>
        )}
      </p>
      <ul className={styles.suggestionList}>
        {networks.map((network) => {
          const problem = suggestionProblem(network, settings);
          return (
            <li key={network.cidr}>
              <Button
                size="sm"
                variant="secondary"
                disabled={problem !== null}
                title={problem ?? `Sweep ${network.cidr}`}
                onClick={() => onPick(network.cidr)}
              >
                <span className={styles.mono}>{network.cidr}</span>
              </Button>
              <span className={styles.quiet}>
                {' '}
                {network.interface} · {plural(network.hosts, 'address', 'addresses')}
              </span>
              {problem && <span className={styles.problem}>{problem}</span>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

const SEED_COLUMNS: TableColumn<DeviceRow>[] = [
  {
    id: 'name',
    header: 'Device',
    cell: (row) => (
      <span className={styles.seedName}>
        <span className={styles.truncate} title={row.name}>
          {row.name}
        </span>
        {row.lab && <LabPill />}
      </span>
    ),
    sortValue: (row) => row.name,
    required: true,
  },
  {
    id: 'address',
    header: 'Address',
    cell: (row) => (row.address ? <span title={row.address}>{row.address}</span> : '—'),
    compare: (a, b) => compareIp(a.address, b.address),
    mono: true,
    width: 134,
  },
  { id: 'site', header: 'Site', cell: (row) => row.site || '—', sortValue: (row) => row.site, width: 140 },
];

export function ScanDrawer({ open, kind: initialKind, targets, onClose, onStarted }: ScanDrawerProps) {
  const [kind, setKind] = useState<ScanKindChoice>(initialKind);
  const [sweep, setSweep] = useState<SweepForm>(() => ({ ...emptySweep(), targets }));
  const [crawl, setCrawl] = useState<CrawlForm>(emptyCrawl);
  const [errors, setErrors] = useState<FormErrors>({});
  const [seedQuery, setSeedQuery] = useState('');

  const settings = useDiscoverySettings();
  const credentials = useCredentials();
  const devices = useDevices();
  const suggestions = useSuggestions(open && kind === 'sweep');
  const startScan = useStartScan();
  const startCrawl = useStartCrawl();

  // Each opening is a fresh form, with what the opener asked for.
  useEffect(() => {
    if (!open) return;
    setKind(initialKind);
    setSweep({ ...emptySweep(), targets });
    setCrawl(emptyCrawl());
    setErrors({});
    setSeedQuery('');
    startScan.reset();
    startCrawl.reset();
  }, [open, initialKind, targets]);

  const limits = settings.data;
  // A crawl's default depth is the engine's (2), unless the settings allow less.
  const depth = Math.min(crawl.depth, limits?.max_crawl_depth ?? crawl.depth);

  const seeds = useMemo(() => {
    const all = devices.data ?? [];
    const needle = seedQuery.trim().toLowerCase();
    if (!needle) return all;
    return all.filter((device) =>
      [device.name, device.address, device.site, device.role].some((value) => value.toLowerCase().includes(needle)),
    );
  }, [devices.data, seedQuery]);
  const labSeeds = (devices.data ?? []).filter((device) => device.lab && crawl.seedIds.includes(device.id));
  const chooseSeeds = (ticked: ReadonlySet<string>) =>
    setCrawl({ ...crawl, seedIds: [...tickedWith(crawl.seedIds, seeds.map((device) => device.id), ticked)] });

  const failure = kind === 'sweep' ? startScan.error : startCrawl.error;
  const pending = startScan.isPending || startCrawl.isPending;

  const submit = () => {
    // A refusal belongs to the attempt that earned it, not to the next one.
    startScan.reset();
    startCrawl.reset();
    if (kind === 'sweep') {
      const built = buildScan(sweep, limits);
      if (!built.ok) {
        setErrors(built.errors);
        return;
      }
      setErrors({});
      startScan.mutate(built.request, { onSuccess: (started) => onStarted(started.scan_id) });
      return;
    }
    const built = buildCrawl({ ...crawl, depth }, limits);
    if (!built.ok) {
      setErrors(built.errors);
      return;
    }
    setErrors({});
    startCrawl.mutate(built.request, { onSuccess: (started) => onStarted(started.scan_id) });
  };

  return (
    <Drawer
      open={open}
      onClose={onClose}
      size="lg"
      title="New scan"
      description={
        kind === 'crawl' && crawl.add
          ? 'Nothing is scanned until you start it. What this crawl identifies joins the inventory as it goes.'
          : 'Nothing is scanned until you start it, and nothing it finds joins the inventory until you add it.'
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" icon={kind === 'sweep' ? Radar : Waypoints} loading={pending} onClick={submit}>
            {kind === 'sweep' ? 'Start the sweep' : 'Start the crawl'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Field label="Kind of scan">
          <RadioGroup
            orientation="horizontal"
            value={kind}
            onChange={(value) => {
              setKind(value as ScanKindChoice);
              setErrors({});
            }}
            options={[
              {
                value: 'sweep',
                label: 'Sweep addresses',
                description: 'Probe a range and identify what answers.',
              },
              {
                value: 'crawl',
                label: 'Crawl from devices',
                description: 'Ask managed devices who their neighbours are.',
              },
            ]}
          />
        </Field>

        {kind === 'sweep' ? (
          <>
            <Suggested
              suggestions={suggestions}
              settings={limits}
              onPick={(cidr) => setSweep((form) => ({ ...form, targets: withTarget(form.targets, cidr) }))}
            />

            <Field
              label="Targets"
              required
              hint={
                limits
                  ? `Blocks, ranges, addresses or host names, separated by commas or lines. At most ${formatCount(limits.max_hosts)} addresses per scan under the settings.`
                  : 'Blocks, ranges, addresses or host names, separated by commas or lines.'
              }
              error={errors.targets}
            >
              <Textarea
                mono
                rows={3}
                value={sweep.targets}
                placeholder={'10.0.0.0/24\n10.0.1.5-10.0.1.40'}
                onChange={(event) => setSweep({ ...sweep, targets: event.target.value })}
              />
            </Field>

            <div className={styles.checks}>
              <Checkbox checked={sweep.icmp} onChange={(event) => setSweep({ ...sweep, icmp: event.target.checked })}>
                Send echo requests (ping)
              </Checkbox>
              <Checkbox
                checked={sweep.identifySsh}
                onChange={(event) => setSweep({ ...sweep, identifySsh: event.target.checked })}
              >
                Read what open ports say first (no login)
              </Checkbox>
              <Checkbox
                checked={sweep.resolveNames}
                onChange={(event) => setSweep({ ...sweep, resolveNames: event.target.checked })}
              >
                Look up reverse-DNS names
              </Checkbox>
            </div>

            <Field
              label="TCP ports"
              hint={portsHint(sweep, limits)}
              error={errors.ports}
            >
              <Input
                mono
                value={shownPorts(sweep, limits)}
                placeholder={sweep.ports !== null || limits ? 'none' : ''}
                onChange={(event) => setSweep({ ...sweep, ports: event.target.value })}
              />
            </Field>

            <Group
              label="SNMP credentials to try"
              hint="Tried on every address, in this order, until one answers: a host that ignores pings and refuses connections is still found if it answers SNMP. Communities are never shown."
            >
              <CredentialChoices
                credentials={credentials.data}
                error={credentials.error}
                chosen={sweep.snmpCredentialIds}
                onChange={(ids) => setSweep({ ...sweep, snmpCredentialIds: ids })}
              />
            </Group>

            <Panel title="More" collapsible defaultCollapsed padding="md">
              <div className={styles.more}>
                <Field
                  label="Probes per second"
                  hint={limits ? `At most ${formatCount(limits.rate)} under the settings.` : undefined}
                  error={errors.rate}
                >
                  <Input
                    inputMode="numeric"
                    value={sweep.rate}
                    placeholder={limits ? String(limits.rate) : ''}
                    onChange={(event) => setSweep({ ...sweep, rate: event.target.value })}
                  />
                </Field>
                <Field
                  label="Timeout per probe (ms)"
                  hint={limits ? `The settings use ${formatCount(limits.timeout_ms)}.` : '50 to 30 000.'}
                  error={errors.timeoutMs}
                >
                  <Input
                    inputMode="numeric"
                    value={sweep.timeoutMs}
                    placeholder={limits ? String(limits.timeout_ms) : ''}
                    onChange={(event) => setSweep({ ...sweep, timeoutMs: event.target.value })}
                  />
                </Field>
                <Field
                  label="Most addresses"
                  hint={limits ? `At most ${formatCount(limits.max_hosts)} under the settings.` : undefined}
                  error={errors.maxHosts}
                >
                  <Input
                    inputMode="numeric"
                    value={sweep.maxHosts}
                    placeholder={limits ? String(limits.max_hosts) : ''}
                    onChange={(event) => setSweep({ ...sweep, maxHosts: event.target.value })}
                  />
                </Field>
                <Field label="SNMP port" hint="161 unless the agents listen elsewhere." error={errors.snmpPort}>
                  <Input
                    inputMode="numeric"
                    value={sweep.snmpPort}
                    placeholder="161"
                    onChange={(event) => setSweep({ ...sweep, snmpPort: event.target.value })}
                  />
                </Field>
              </div>
              <PublicSpace
                settings={settings}
                choice="Include addresses outside private space (the job log says so)"
                refused="Addresses outside private space are refused: public scans are off under Settings → Discovery."
                checked={sweep.allowPublic}
                onChange={(allowPublic) => setSweep({ ...sweep, allowPublic })}
              />
            </Panel>

            <Field label="Note" hint="A label for whoever reads the list of scans later.">
              <Input
                value={sweep.note}
                maxLength={500}
                placeholder="Second floor, after the move"
                onChange={(event) => setSweep({ ...sweep, note: event.target.value })}
              />
            </Field>
          </>
        ) : (
          <>
            <Group
              label="Start from"
              hint="Their neighbour tables (CDP, LLDP), the tables ticked below, and their own addresses where those are not known yet are read through the read-only command gate with each device's own credential."
              error={errors.seeds}
            >
              <div className={styles.seeds}>
                <SearchInput
                  size="sm"
                  aria-label="Find devices to start from"
                  placeholder="Name, address, site…"
                  value={seedQuery}
                  onChange={setSeedQuery}
                />
                <Table
                  aria-label="Devices to start from"
                  columns={SEED_COLUMNS}
                  rows={seeds}
                  rowKey={(row) => row.id}
                  loading={devices.isPending}
                  selection={{
                    selected: new Set(crawl.seedIds),
                    onChange: chooseSeeds,
                  }}
                  maxHeight={220}
                  defaultSort={{ columnId: 'name', direction: 'asc' }}
                  empty={
                    <p className={styles.note}>
                      {devices.error
                        ? `The inventory could not be read: ${devices.error.message}`
                        : seedQuery
                          ? 'No device matches.'
                          : 'The inventory is empty: a crawl starts from devices Nocturne already manages.'}
                    </p>
                  }
                />
                <p className={styles.quiet}>{plural(crawl.seedIds.length, 'device')} chosen</p>
              </div>
            </Group>

            {labSeeds.length > 0 && (
              <p className={styles.lab} role="note">
                <LabPill />{' '}
                {plural(labSeeds.length, 'lab device')} chosen. The addresses {labSeeds.length === 1 ? 'it knows' : 'they know'}{' '}
                exist only inside the lab, so nothing is sent to them on the real network. Each is
                matched to the lab’s own devices; one that none of them holds is listed as only in
                a lab, and cannot be added.
              </p>
            )}

            <div className={styles.pair}>
              <Field label="Depth" hint="Levels out from the devices chosen." error={errors.depth}>
                <Select
                  value={String(depth)}
                  options={depthChoices(limits).map((levels) => ({
                    value: String(levels),
                    label: levels === 1 ? '1 level: their neighbours' : `${levels} levels`,
                  }))}
                  onChange={(event) => setCrawl({ ...crawl, depth: Number(event.target.value) })}
                />
              </Field>
              <Field label="TCP ports for candidates" hint="Empty: the settings’ ports." error={errors.ports}>
                <Input
                  mono
                  value={crawl.ports}
                  placeholder={limits ? limits.ports.trim() || 'none' : ''}
                  onChange={(event) => setCrawl({ ...crawl, ports: event.target.value })}
                />
              </Field>
            </div>

            <div className={styles.checks}>
              <Checkbox checked={crawl.useArp} onChange={(event) => setCrawl({ ...crawl, useArp: event.target.checked })}>
                Also read ARP tables (hosts the devices have spoken to)
              </Checkbox>
              <Checkbox
                checked={crawl.useRoutes}
                onChange={(event) => setCrawl({ ...crawl, useRoutes: event.target.checked })}
              >
                Also read routing tables (next hops)
              </Checkbox>
              <PublicSpace
                settings={settings}
                choice="Also probe addresses outside private space (the job log says so)"
                refused="An address outside private space is listed but not probed: public scans are off under Settings → Discovery."
                checked={crawl.allowPublic}
                onChange={(allowPublic) => setCrawl({ ...crawl, allowPublic })}
              />
            </div>

            <Group
              label="SNMP credentials to try on candidates"
              hint="Chosen by name; nothing else is offered to anything the crawl finds."
            >
              <CredentialChoices
                credentials={credentials.data}
                error={credentials.error}
                chosen={crawl.credentialIds}
                onChange={(ids) => setCrawl({ ...crawl, credentialIds: ids })}
              />
            </Group>

            <div className={styles.switchRow}>
              <Switch checked={crawl.add} onChange={(event) => setCrawl({ ...crawl, add: event.target.checked })}>
                Add what is identified, and crawl through it
              </Switch>
              <p className={styles.note}>
                {crawl.add
                  ? 'A candidate whose device type is positively identified is added to the inventory with the credential and site of the device that reported it, and read in turn. Nothing unidentified is added or read.'
                  : 'Off: the crawl only proposes. It reads only devices already in the inventory, and you choose what to add afterwards.'}
              </p>
            </div>

            <Field label="Note" hint="A label for whoever reads the list of scans later.">
              <Input
                value={crawl.note}
                maxLength={500}
                placeholder="From the core, after the new wing"
                onChange={(event) => setCrawl({ ...crawl, note: event.target.value })}
              />
            </Field>
          </>
        )}

        {failure && (
          <p className={styles.error} role="alert">
            {wasRefused(failure)
              ? `Nothing was sent. ${failure.message}`
              : `${failure.message} No answer says whether the scan started; it may have started all the same, and is then in the list of scans.`}
          </p>
        )}
      </div>
    </Drawer>
  );
}
