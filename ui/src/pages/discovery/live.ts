/**
 * A scan while it runs and after: merging what streams in with what is read,
 * and saying what the counters are counts *of*.
 *
 * Two sources describe a running scan and neither is complete. `discovery.found`
 * streams each find as it is made, up to a cap the engine sets (200)
 * so a /16 does not flood a bus every window shares; past the cap
 * `discovery.progress` carries only counters and the finds are in
 * `discovery.scan_get`, which serves the live set. So the table is the union
 * of the last read and what streamed in since, keyed by `findKey`, unless a
 * filter is on: then it is what was read, read again as finds stream in. And
 * the job (`jobs.changed`) is the progress, because the scan's own record is
 * written about once a second and says how far it was, not how far it is.
 *
 * The record's counters are what the scan saw *when it ran*. "New" in
 * particular goes stale the moment someone adds or ignores a find, while the
 * finds themselves are re-read against the inventory every time; the header
 * says which is which instead of showing a stale "3 new" over a table with
 * one new row in it.
 */

import type { Job } from "@/api/types/core";
import type { Found, Scan, ScanKind, ScanState } from "@/api/types/discovery";
import type { StatusTone } from "@/design/tone";
import { formatCount, plural } from "@/lib/format";
import { compareIp } from "@/lib/net";
import { findKey } from "./reading";

/**
 * The finds to show: the last read, plus what has streamed in since that the
 * read did not have yet. A read wins over an event for the same find,
 * because a read has been checked against the inventory and the ignore list
 * as they are now.
 */
export function mergeFinds(
  read: readonly Found[],
  streamed: readonly Found[],
): Found[] {
  const byKey = new Map<string, Found>();
  for (const host of streamed) byKey.set(findKey(host), host);
  for (const host of read) byKey.set(findKey(host), host);
  return [...byKey.values()].sort((a, b) => compareIp(a.address, b.address));
}

/**
 * Runs `run` when it is asked to, at most once every `every` milliseconds:
 * the first of a burst at once, and all that ask while it is held back
 * together when the time is over. The last of a burst always counts.
 */
export function paced(
  run: () => void,
  every: number,
): { ask: () => void; stop: () => void } {
  let earliest = 0;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  const go = () => {
    waiting = undefined;
    earliest = performance.now() + every;
    run();
  };
  return {
    ask() {
      if (waiting !== undefined) return;
      const left = earliest - performance.now();
      if (left <= 0) go();
      else waiting = setTimeout(go, left);
    },
    stop() {
      clearTimeout(waiting);
      waiting = undefined;
    },
  };
}

// ------------------------------------------------------------------ state

export const STATE_LABEL: Record<ScanState, string> = {
  running: "Running",
  finished: "Finished",
  cancelled: "Stopped",
  failed: "Failed",
};

export const STATE_TONE: Record<ScanState, StatusTone> = {
  running: "info",
  finished: "ok",
  cancelled: "idle",
  failed: "crit",
};

export const KIND_LABEL: Record<ScanKind, string> = {
  sweep: "Sweep",
  crawl: "Crawl",
};

/** The engine writes `state` as a string; anything it adds later reads as itself. */
export function stateLabel(state: string): string {
  return (STATE_LABEL as Record<string, string>)[state] ?? state;
}

export function stateTone(state: string): StatusTone {
  return (STATE_TONE as Record<string, StatusTone>)[state] ?? "idle";
}

export function kindLabel(kind: string): string {
  return (KIND_LABEL as Record<string, string>)[kind] ?? kind;
}

// --------------------------------------------------------------- progress

export interface Progress {
  done: number;
  /** `0` while the amount of work is not known yet (a crawl learns it level by level). */
  total: number;
  /** What the job is doing now, in the engine's words; empty when it says nothing. */
  message: string;
}

/** Progress of a running scan: the job's, since the scan record is written at the end. */
export function progressOf(
  job: Pick<Job, "done" | "total" | "message"> | undefined,
): Progress | null {
  if (!job) return null;
  return { done: job.done, total: job.total, message: job.message };
}

/**
 * "4 of 254 addresses probed" for a sweep, "2 of 5 devices asked so far" for
 * a crawl — asked, because one that could not be read counts as well, and "so
 * far", because the total grows as the crawl meets more devices to read.
 */
export function progressLine(kind: string, progress: Progress): string {
  if (kind === "crawl") {
    return progress.total > 0
      ? `${formatCount(progress.done)} of ${plural(progress.total, "device")} asked so far`
      : "Reading the first devices";
  }
  return progress.total > 0
    ? `${formatCount(progress.done)} of ${plural(progress.total, "address", "addresses")} probed`
    : "Starting";
}

// --------------------------------------------------------------- counters

export interface Counter {
  label: string;
  value: string;
  /** A sentence for the tooltip: what exactly is being counted. */
  detail: string;
}

/**
 * The scan's counters as it recorded them when it ended. A running scan shows
 * none: its record is up to a second behind the table beside it, and before
 * the first write it holds zeroes that nothing counted.
 */
export function countersOf(scan: Scan): Counter[] | null {
  if (scan.state === "running") return null;
  const crawl = scan.kind === "crawl";
  const count = (label: string, value: number, detail: string): Counter => ({
    label,
    value: formatCount(value),
    detail,
  });
  const probed = count(
    "Probed",
    scan.probed,
    crawl
      ? "Addresses something was sent to. Nothing is sent to one that is in the inventory, inside a lab, or kept out by the settings."
      : "Addresses probed before it ended.",
  );
  const rest = [
    count("Identified", scan.identified, "Finds a device type was matched to."),
    count(
      "New when it ran",
      scan.new,
      "Could be added at the time: not in the inventory, not ignored, not only in a lab. The table says where each stands now.",
    ),
    count(
      "Probes sent",
      scan.probes_sent,
      "Echo requests, TCP connections and SNMP requests actually sent.",
    ),
  ];
  if (!crawl) {
    return [
      count("Planned", scan.planned, "Addresses the sweep set out to probe."),
      probed,
      count(
        "Answered",
        scan.found,
        "Addresses that answered something. One that did not answer is not in the list.",
      ),
      ...rest,
    ];
  }
  const finds = count(
    "Finds",
    scan.found,
    "Addresses the devices read had in their tables, whether they answered or not. Where a long table was cut short is under “What it did”.",
  );
  // A crawl recorded before the engine counted them does not say how many.
  if (scan.devices_read === null) return [finds, probed, ...rest];
  const read = count(
    "Devices read",
    scan.devices_read,
    "Devices whose neighbour, ARP or routing table was read. A table one of them did not show is named under “What it did”.",
  );
  return [read, finds, probed, ...rest];
}

/**
 * What a crawl does not know, or null when it read every device it asked: the
 * finds are only what the devices it could read had in their tables.
 */
export function unreadLine(scan: Scan): string | null {
  if (scan.kind !== "crawl" || !scan.devices_failed) return null;
  return `${plural(scan.devices_failed, "device")} could not be read, so what ${scan.devices_failed === 1 ? "it knows" : "they know"} is missing here. The reason is under “What it did”.`;
}

/**
 * What is not known because no ping could be sent, or null when they could: a
 * sweep lacks the hosts that answer nothing else, a crawl lists them all the
 * same. A scan that failed for it says so itself.
 */
export function noEchoLine(scan: Scan): string | null {
  if (!scan.no_echo || scan.state === "failed") return null;
  const lost =
    scan.kind === "crawl"
      ? "is listed here without an answer"
      : "is missing here";
  return `Echo requests could not be sent, so a host that answers only to ping ${lost}: ${scan.no_echo}.`;
}

/**
 * What a crawl that ended was told of and did not look at, or null when there
 * is no such address: a crawl probes as many as a scan may cover and no more,
 * and those past that are not among its finds.
 */
export function beyondReachLine(scan: Scan): string | null {
  const more = scan.planned - scan.found;
  if (scan.kind !== "crawl" || scan.state !== "finished" || more <= 0)
    return null;
  return `The devices read named ${plural(more, "more address", "more addresses")} than a crawl may probe. Nothing was sent to ${more === 1 ? "it, and it is" : "them, and they are"} not in this list: start from fewer devices, or go fewer levels out.`;
}

/** One line for the list of scans: what it found, as it ran. */
export function scanLine(scan: Scan): string {
  if (scan.state === "running") return "Running…";
  if (scan.state === "failed" && scan.found === 0)
    return "Failed before anything answered";
  const answered =
    scan.kind === "crawl"
      ? `${plural(scan.found, "find")}`
      : `${formatCount(scan.found)} of ${plural(scan.planned, "address", "addresses")} answered`;
  return `${answered} · ${formatCount(scan.new)} new then`;
}

// --------------------------------------------------------------- coverage

/**
 * "Showing 1 000 of 4 096 finds" when the table holds less than the engine
 * has, else null. A capped list that does not say so reads as the whole.
 */
export function coverageLine(shown: number, total: number): string | null {
  if (shown >= total) return null;
  return `Showing ${formatCount(shown)} of ${plural(total, "find")}`;
}

/** The engine pages `scan_get` at most this many finds at a time. */
export const MAX_PAGE = 5_000;
/** Finds read per step of *Load more*. */
export const PAGE = 1_000;

/** The next limit to ask for, or null when the engine will give no more in one read. */
export function nextLimit(limit: number, total: number): number | null {
  if (limit >= total || limit >= MAX_PAGE) return null;
  return Math.min(limit + PAGE, MAX_PAGE);
}
