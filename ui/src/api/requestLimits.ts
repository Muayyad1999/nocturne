/**
 * How long a call over HTTP may wait for its answer. `fetch` has no limit, and
 * a connection that died without a word leaves a button turning for minutes
 * and holds one of the six connections a browser has for the server.
 *
 * What a page may do about that depends on the call:
 *
 * - **A read** can be given up and made again, and is given up as soon as the
 *   connection is known to be dead (`streamWatch.ts`). One that only reads what
 *   the engine has stored also has a time limit of its own.
 * - **Anything else may change something, and some of it takes minutes.** As
 *   long as the connection stands it is waited for. Once it was lost, the
 *   answer may still come when the network is back; if it does not, the person
 *   is told that nobody knows whether it was done. It is never sent again.
 *
 * Giving up ends the waiting, not the work: a call that has reached the server
 * runs to its end there.
 */

import { RpcError, unreachableError } from './errors';

/** For a read of what the engine has stored, until its answer begins. */
export const READ_MS = 60_000;
/** For a read asked while the connection is known to be dead. */
export const READ_WHILE_LOST_MS = 15_000;
/**
 * For a change whose connection was lost, from the loss and again from the
 * return: a network stack that tried in vain waits up to about this long
 * before it tries again, and then the answer arrives after all.
 */
export const CHANGE_AFTER_LOSS_MS = 120_000;
/**
 * For keys typed into a terminal, after the return, on top of the time the
 * connection was gone: a network stack doubles its pauses, so what it still
 * holds goes out within about as long again. Nothing typed afterwards is sent
 * before that, lest the old keys arrive behind the new; but a terminal that
 * takes no keys for two minutes after a break of twenty seconds is no help.
 */
export const KEYS_AFTER_RETURN_MS = 10_000;
/** For a change asked while the connection is known to be dead. */
export const CHANGE_WHILE_LOST_MS = 30_000;

/**
 * The methods that only read, each by its full name. Everything else is
 * treated as a change, so a method nobody thought of is waited for, sent with
 * a name of its own, and never called unfinished when it was done. A rule
 * ("whatever ends in `list`") would one day be wrong about a method written
 * long after it. The server's tests check that each of these exists and leaves
 * no trace (`what_the_page_takes_for_a_read_exists_and_leaves_no_trace`).
 */
const READS = new Set(
  `
  // The reads begin here.
  ai.chats.get
  ai.chats.list
  ai.presets
  ai.providers.list
  ai.providers.presets
  ai.status
  ai.tools
  ai.usage
  alerts.get
  alerts.list
  alerts.rules.list
  alerts.summary
  ansible.status
  app.info
  app.methods
  audit.actions
  audit.list
  audit.search
  changes.get
  changes.list
  changes.preview
  checks.get
  checks.history
  checks.kinds
  checks.list
  collect.get
  collect.status
  compliance.policies.get
  compliance.policies.list
  compliance.policies.validate
  compliance.results
  compliance.runs
  config.compare
  config.devices
  config.diff
  config.drift
  config.get
  config.intended.get
  config.latest
  config.missing
  config.search
  config.unsaved
  config.versions
  credentials.list
  design.examples
  design.validate
  detections.list
  detections.recent
  devices.facets
  devices.get
  devices.list
  discovery.ignored
  discovery.preview
  discovery.scan_get
  discovery.scans
  evidence.get
  evidence.list
  flows.exporters
  flows.top
  handover.get
  handover.list
  hostkeys.list
  hostkeys.refused
  incidents.get
  incidents.list
  incidents.suggest_links
  insights.checks
  insights.coverage
  insights.get
  insights.list
  ipam.address.get
  ipam.conflicts
  ipam.next_address
  ipam.next_prefix
  ipam.prefix.get
  ipam.prefixes
  ipam.reconcile
  ipam.search
  ipam.summary
  ipam.vlans
  isp.arrears
  isp.capacity
  isp.credits
  isp.currencies
  isp.customer.get
  isp.customers
  isp.invoice.get
  isp.invoices
  isp.links
  isp.margin
  isp.payments
  isp.revenue
  isp.subscriptions
  isp.summary
  isp.tariffs
  isp.usage
  jobs.get
  jobs.list
  labs.catalog
  labs.examples
  labs.fault.list
  labs.flow.list
  labs.get
  labs.links
  labs.list
  labs.node.metrics
  labs.node.tables
  labs.packets
  logs.around
  logs.bursts
  logs.forward.list
  logs.histogram
  logs.query
  logs.rules.list
  logs.sources
  logs.status
  logs.top
  maintenance.list
  metrics.query
  metrics.query_many
  metrics.series
  metrics.top
  monitor.interfaces
  monitor.qos
  monitor.status
  notes.get
  notes.list
  notify.channels.list
  overview.get
  playbooks.get
  playbooks.list
  playbooks.run_get
  playbooks.runs
  playbooks.validate
  probe.history
  probe.history.get
  probe.syslog.messages
  probe.syslog.status
  profiles.get
  profiles.list
  profiles.validate
  reports.get
  reports.kinds
  reports.list
  runner.compare
  runner.get
  runner.runs
  runner.search
  schedules.list
  schedules.preview
  search.query
  settings.all
  settings.get
  sftp.list
  sftp.stat
  tasks.get
  tasks.list
  templates.get
  templates.list
  templates.validate
  terminal.attach
  terminal.classify
  terminal.list
  terminal.logs.list
  terminal.logs.read
  terminal.serial_ports
  terminal.snippets.list
  tftp.status
  tools.diff
  tools.list
  tools.reference
  tools.reference.tables
  topology.changes
  topology.get
  topology.manual.list
  topology.neighbors
  topology.path
  topology.rates
  topology.views
  triggers.get
  triggers.list
  vault.state
  // The reads end here.
`
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('//')),
);

/** Keys on their way to a device: the engine passes them on and answers at once. */
const KEYS = /^terminal\.input(?:_many)?$/;

/** The last words of reads that the engine answers from its own store, without asking a device or anybody else. */
const QUICK = new Set(['attach', 'facets', 'get', 'info', 'list', 'methods', 'query', 'query_many', 'state', 'status', 'summary']);

/** Modules whose reads go out to a device. */
const REMOTE = new Set(['sftp']);

export type RequestKind = 'quick read' | 'read' | 'change';

export function requestKind(method: string): RequestKind {
  if (!READS.has(method)) return 'change';
  const words = method.split('.');
  return QUICK.has(words.at(-1) ?? '') && !REMOTE.has(words[0] ?? '') ? 'quick read' : 'read';
}

function slowError(): RpcError {
  return new RpcError('timeout', 'Nocturne did not answer within a minute. It may be busy; try again.');
}

/** For a change whose answer was lost: nobody knows whether it was done. */
export function unknownOutcomeError(): RpcError {
  return new RpcError(
    'timeout',
    'The connection to Nocturne was lost before it answered. This may have been done or not: look before you do it again.',
  );
}

/**
 * A read asked while the connection was dead, when there is one again: it
 * waits over a connection that may never answer, and holds one of the six a
 * browser has. So it is asked anew, which only a read may be.
 */
export const ASK_AGAIN = unreachableError();

export interface Flight {
  /** Aborted when the call is given up. */
  readonly signal: AbortSignal;
  /** Why the call was given up, or null while it was not. */
  readonly givenUp: RpcError | null;
  /** The answer has begun to arrive. */
  answering(): void;
  /** The call is over, one way or the other. */
  end(): void;
}

export interface RequestLimits {
  begin(method: string): Flight;
  /** The connection is dead, and has been for `silentMs` already. */
  lost(silentMs?: number): void;
  /** There is a connection again. */
  back(): void;
}

/** How soon a quick read that waits behind a long answer is looked at again. */
const LOOK_AGAIN_MS = 15_000;

/** `isLineBusy` says whether a long answer is arriving, behind which others have to wait. */
export function createRequestLimits(isLineBusy: () => boolean = () => false): RequestLimits {
  interface Waiting {
    read: boolean;
    keys: boolean;
    isAnswering: boolean;
    giveUp(error: RpcError): void;
    limit(ms: number, error: () => RpcError): void;
  }
  const waiting = new Set<Waiting>();
  let isLost = false;
  /** When the connection died, on the monotonic clock. */
  let lostAt = 0;

  return {
    begin(method) {
      const kind = requestKind(method);
      const controller = new AbortController();
      let givenUp: RpcError | null = null;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const entry: Waiting = {
        read: kind !== 'change',
        keys: KEYS.test(method),
        isAnswering: false,
        giveUp(error) {
          givenUp ??= error;
          controller.abort();
        },
        limit(ms, error) {
          clearTimeout(timer);
          timer = setTimeout(() => entry.giveUp(error()), ms);
        },
      };
      waiting.add(entry);
      if (isLost) {
        if (entry.read) entry.limit(READ_WHILE_LOST_MS, unreachableError);
        else entry.limit(CHANGE_WHILE_LOST_MS, unknownOutcomeError);
      } else if (kind === 'quick read') {
        const look = () => {
          if (isLineBusy()) timer = setTimeout(look, LOOK_AGAIN_MS);
          else entry.giveUp(slowError());
        };
        timer = setTimeout(look, READ_MS);
      }
      return {
        signal: controller.signal,
        get givenUp() {
          return givenUp;
        },
        answering() {
          clearTimeout(timer);
          entry.isAnswering = true;
        },
        end() {
          clearTimeout(timer);
          waiting.delete(entry);
        },
      };
    },

    lost(silentMs = 0) {
      if (isLost) return;
      isLost = true;
      lostAt = performance.now() - silentMs;
      for (const entry of [...waiting]) {
        if (entry.read) entry.giveUp(unreachableError());
        else entry.limit(CHANGE_AFTER_LOSS_MS, unknownOutcomeError);
      }
    },

    back() {
      if (!isLost) return;
      isLost = false;
      const keysLimit = Math.min(performance.now() - lostAt + KEYS_AFTER_RETURN_MS, CHANGE_AFTER_LOSS_MS);
      for (const entry of [...waiting]) {
        if (!entry.read) entry.limit(entry.keys ? keysLimit : CHANGE_AFTER_LOSS_MS, unknownOutcomeError);
        else if (!entry.isAnswering) entry.giveUp(ASK_AGAIN);
      }
    },
  };
}
