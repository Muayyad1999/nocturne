/**
 * What the new-scan drawer sends, built from what the person typed.
 *
 * Two rules decide the shape of everything here:
 *
 * * **What is on screen is what is sent.** The ports field starts with the
 *   settings' list so the person sees what will be tried; left untouched, the
 *   request leaves `ports` out and the engine uses that same list. Typed in,
 *   it is sent as typed — and an emptied field is sent as `""`, which the
 *   engine reads as "no port probing", not as "the usual ports". The two are
 *   different requests and the field says which one this is.
 * * **A bound is said before it bites.** The engine silently narrows a rate,
 *   a timeout or an address cap to what the settings allow. Asking for more
 *   than that here is refused at the field, with the bound, so nobody starts
 *   a scan believing it will go faster than it can.
 */

import type { RpcError } from '@/api/errors';
import type { CrawlRequest, DiscoverySettings, ScanRequest } from '@/api/types/discovery';
import { formatCount } from '@/lib/format';

/** The codes of a plain no: the engine read the request and did none of it. */
const REFUSALS: ReadonlySet<string> = new Set([
  'invalid',
  'forbidden',
  'not_found',
  'conflict',
  'unauthorized',
  'unknown_method',
]);

/**
 * Whether a request that failed was refused, so that nothing of it was done.
 * Any other failure (the connection broke, no answer came in time) leaves it
 * open whether the request arrived, and the screen must not say it did not.
 */
export function wasRefused(error: RpcError): boolean {
  return REFUSALS.has(error.code);
}

// ------------------------------------------------------------------ sweep

export interface SweepForm {
  targets: string;
  icmp: boolean;
  /** `null` until the person edits the field: the settings' ports are then used. */
  ports: string | null;
  /** In the order they will be tried. */
  snmpCredentialIds: string[];
  identifySsh: boolean;
  resolveNames: boolean;
  /** The four numbers under *More*: empty means "the settings' value". */
  rate: string;
  timeoutMs: string;
  maxHosts: string;
  snmpPort: string;
  allowPublic: boolean;
  note: string;
}

export function emptySweep(): SweepForm {
  return {
    targets: '',
    icmp: true,
    ports: null,
    snmpCredentialIds: [],
    identifySsh: true,
    resolveNames: true,
    rate: '',
    timeoutMs: '',
    maxHosts: '',
    snmpPort: '',
    allowPublic: false,
    note: '',
  };
}

/** What the ports field shows: what the person typed, else the settings' list. */
export function shownPorts(form: Pick<SweepForm, 'ports'>, settings: DiscoverySettings | undefined): string {
  return form.ports ?? settings?.ports ?? '';
}

/** Field name → the sentence to show under it. */
export type FormErrors = Partial<Record<'targets' | 'ports' | 'rate' | 'timeoutMs' | 'maxHosts' | 'snmpPort' | 'seeds' | 'depth', string>>;

export type Built<T> = { ok: true; request: T } | { ok: false; errors: FormErrors };

/**
 * A whole number in `[min, max]`, or the sentence that says why not. Empty is
 * `undefined`: the settings decide.
 */
export function parseBounded(
  text: string,
  { min, max, unit, bound }: { min: number; max: number; unit: string; bound?: string },
): { value: number | undefined } | { error: string } {
  const trimmed = text.trim();
  if (trimmed === '') return { value: undefined };
  if (!/^\d+$/.test(trimmed)) return { error: `A whole number of ${unit}.` };
  const value = Number(trimmed);
  if (value < min) return { error: `At least ${formatCount(min)} ${unit}.` };
  if (value > max) {
    const most = formatCount(max);
    return { error: bound ? `${bound} allow at most ${most} ${unit}.` : `At most ${most} ${unit}.` };
  }
  return { value };
}

const PORT_LIST = /^[\w\s,;*-]+$/;

/**
 * Only what no port list can hold is refused here (`22/tcp`, `10.0.0.1:22`).
 * The engine owns what one may name: numbers and ranges, but services
 * (`ssh`) and its own short lists (`common`, `top100`) too. It says so when it
 * does not know one.
 */
export function portsProblem(ports: string): string | null {
  return ports === '' || PORT_LIST.test(ports)
    ? null
    : 'Ports, ranges or service names, separated by commas: 22,ssh,8000-8010.';
}

export function buildScan(form: SweepForm, settings: DiscoverySettings | undefined): Built<ScanRequest> {
  const errors: FormErrors = {};
  const targets = form.targets.trim();
  if (targets === '') {
    errors.targets = 'Name what to sweep: a block (10.0.0.0/24), a range (10.0.1.5-10.0.1.40), an address or a host name.';
  }

  const ports = form.ports;
  if (ports !== null) {
    const problem = portsProblem(ports);
    if (problem) errors.ports = problem;
    else if (ports.trim() === '' && !form.icmp && form.snmpCredentialIds.length === 0) {
      errors.ports = 'With no ports, no echo requests and no SNMP credential, nothing could answer.';
    }
  }

  const fromSettings = 'The settings';
  const rate = parseBounded(form.rate, {
    min: 1,
    max: settings?.rate ?? 20_000,
    unit: 'probes per second',
    bound: settings ? fromSettings : undefined,
  });
  const timeout = parseBounded(form.timeoutMs, { min: 50, max: 30_000, unit: 'milliseconds' });
  const maxHosts = parseBounded(form.maxHosts, {
    min: 1,
    max: settings?.max_hosts ?? 65_536,
    unit: 'addresses',
    bound: settings ? fromSettings : undefined,
  });
  const snmpPort = parseBounded(form.snmpPort, { min: 1, max: 65_535, unit: 'ports' });
  if ('error' in rate) errors.rate = rate.error;
  if ('error' in timeout) errors.timeoutMs = timeout.error;
  if ('error' in maxHosts) errors.maxHosts = maxHosts.error;
  // A port is a name that happens to be a number, not an amount of anything.
  if ('error' in snmpPort) errors.snmpPort = 'A port number, from 1 to 65535.';

  if (Object.keys(errors).length > 0) return { ok: false, errors };

  const request: ScanRequest = {
    targets,
    icmp: form.icmp,
    snmp_credential_ids: [...form.snmpCredentialIds],
    identify_ssh: form.identifySsh,
    resolve_names: form.resolveNames,
  };
  if (ports !== null) request.ports = ports.trim();
  if ('value' in rate && rate.value !== undefined) request.rate = rate.value;
  if ('value' in timeout && timeout.value !== undefined) request.timeout_ms = timeout.value;
  if ('value' in maxHosts && maxHosts.value !== undefined) request.max_hosts = maxHosts.value;
  if ('value' in snmpPort && snmpPort.value !== undefined) request.snmp_port = snmpPort.value;
  if (form.allowPublic) request.allow_public = true;
  const note = form.note.trim();
  if (note) request.note = note;
  return { ok: true, request };
}

/**
 * What the ports field says under it: which ports will be tried and, when none
 * will, what is left that could find anything. SNMP is asked of every address
 * whatever its ports do, so with a credential chosen a sweep needs no ports.
 */
export function portsHint(
  form: Pick<SweepForm, 'ports' | 'icmp' | 'snmpCredentialIds'>,
  settings: DiscoverySettings | undefined,
): string {
  if (form.ports === null && !settings) {
    return 'The settings’ ports, which have not been read yet. Type a list to choose others.';
  }
  if (shownPorts(form, settings).trim() !== '') {
    return form.ports === null ? 'The settings’ ports. Empty the field to try none.' : 'Tried on every address. Empty: none.';
  }
  const left = [form.icmp ? 'echo requests' : null, form.snmpCredentialIds.length > 0 ? 'SNMP' : null].filter(Boolean);
  return left.length > 0
    ? `Empty: no port is tried, so only ${left.join(' and ')} can find anything.`
    : 'Empty: no port is tried, and nothing else is sent either.';
}

/**
 * Adds a suggested network to what is already typed, once. A person who picks
 * two of this machine's networks means both.
 */
export function withTarget(targets: string, cidr: string): string {
  const tokens = targets
    .split(/[\s,;]+/)
    .map((token) => token.trim())
    .filter(Boolean);
  if (tokens.includes(cidr)) return targets;
  return tokens.length === 0 ? cidr : `${targets.trimEnd()}\n${cidr}`;
}

// ------------------------------------------------------------------ crawl

export interface CrawlForm {
  seedIds: string[];
  depth: number;
  credentialIds: string[];
  add: boolean;
  useArp: boolean;
  useRoutes: boolean;
  /** Empty means the settings' ports: for a crawl that is what the engine reads. */
  ports: string;
  allowPublic: boolean;
  note: string;
}

/** The engine's own defaults (`CrawlRequest::default`), so the form proposes nothing it would not. */
export function emptyCrawl(): CrawlForm {
  return {
    seedIds: [],
    depth: 2,
    credentialIds: [],
    add: false,
    useArp: true,
    useRoutes: false,
    ports: '',
    allowPublic: false,
    note: '',
  };
}

/**
 * The seeds are always named. The engine refuses an empty list, and reads a
 * request that names none at all as "every device in the inventory"; a crawl
 * of everything is a choice to make on purpose, by ticking everything, not one
 * to fall into by ticking nothing.
 */
export function buildCrawl(form: CrawlForm, settings: DiscoverySettings | undefined): Built<CrawlRequest> {
  const errors: FormErrors = {};
  if (form.seedIds.length === 0) errors.seeds = 'Choose the devices to start from.';
  const deepest = settings?.max_crawl_depth ?? 8;
  if (!Number.isInteger(form.depth) || form.depth < 1 || form.depth > deepest) {
    errors.depth = `Between 1 and ${formatCount(deepest)} levels.`;
  }
  const problem = portsProblem(form.ports);
  if (problem) errors.ports = problem;
  if (Object.keys(errors).length > 0) return { ok: false, errors };

  const request: CrawlRequest = {
    seed_device_ids: [...form.seedIds],
    depth: form.depth,
    credential_ids: [...form.credentialIds],
    add: form.add,
    use_arp: form.useArp,
    use_routes: form.useRoutes,
  };
  const ports = form.ports.trim();
  if (ports) request.ports = ports;
  if (form.allowPublic) request.allow_public = true;
  const note = form.note.trim();
  if (note) request.note = note;
  return { ok: true, request };
}

/** The depths a crawl may ask for under the settings. */
export function depthChoices(settings: DiscoverySettings | undefined): number[] {
  const deepest = Math.max(1, settings?.max_crawl_depth ?? 3);
  return Array.from({ length: deepest }, (_unused, index) => index + 1);
}
