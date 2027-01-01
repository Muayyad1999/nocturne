/**
 * A scan while it runs and after. The records are answers recorded from a
 * real engine (`recorded.fixture.ts`): a sweep that ended, one caught two
 * seconds in, the same one stopped, a crawl, and one that could not read
 * every device it was started from.
 */

import { describe, expect, it } from "vitest";
import { formatCount } from "@/lib/format";
import {
  beyondReachLine,
  countersOf,
  coverageLine,
  mergeFinds,
  nextLimit,
  noEchoLine,
  progressLine,
  progressOf,
  scanLine,
  stateLabel,
  stateTone,
  unreadLine,
} from "./live";
import {
  CANCELLED_SCAN,
  CRAWL_LAB_ONLY,
  CRAWL_PARTIAL_SCAN,
  CRAWL_SCAN,
  FINISHED_EVENT,
  FOUND_EVENT,
  RUNNING_JOB,
  RUNNING_SCAN,
  SNMP_IDENTIFIED,
  SWEEP_MANAGED,
  SWEEP_NEW,
  SWEEP_SCAN,
  SWEEP_TELNET_NEW,
} from "./recorded.fixture";

describe("finds that stream in", () => {
  it("join the last read without repeating an address", () => {
    const merged = mergeFinds(
      [SWEEP_TELNET_NEW],
      [FOUND_EVENT.host, SNMP_IDENTIFIED],
    );
    expect(merged.map((host) => host.address)).toEqual([
      "127.77.0.2",
      "127.77.0.3",
      "127.77.0.9",
    ]);
  });

  it("give way to a read of the same address, which knows where it stands now", () => {
    // The recorded event is from a sweep after 127.77.0.2 was added; this is
    // what one from before says, and the read came after.
    const event = { ...FOUND_EVENT.host, device_id: null, device_name: null };
    expect(event.address).toBe(SWEEP_MANAGED.address);
    expect(SWEEP_MANAGED.device_id).not.toBeNull();
    const merged = mergeFinds([SWEEP_MANAGED], [event]);
    expect(merged).toHaveLength(1);
    expect(merged[0]?.device_id).toBe(SWEEP_MANAGED.device_id);
  });

  it("are two finds when one address was met in a lab and on the real network", () => {
    // The recorded lab find, and the same address as a crawl from a device on
    // the real network would report it.
    const inside = CRAWL_LAB_ONLY;
    const outside = { ...SWEEP_NEW, address: inside.address };
    const merged = mergeFinds([inside], [outside]);
    expect(merged).toHaveLength(2);
    expect(merged.map((host) => host.lab_id).sort()).toEqual(
      [inside.lab_id, null].sort(),
    );
  });

  it("are ordered by address, numerically", () => {
    const late = { ...SWEEP_NEW, address: "127.77.0.10" };
    expect(
      mergeFinds([late], [SNMP_IDENTIFIED]).map((host) => host.address),
    ).toEqual(["127.77.0.9", "127.77.0.10"]);
  });
});

describe("the counters of a scan", () => {
  it("are not shown while it runs: its record is behind the table beside it", () => {
    expect(RUNNING_SCAN.state).toBe("running");
    expect(countersOf(RUNNING_SCAN)).toBeNull();
  });

  it('say that "new" is what was new when it ran', () => {
    const counters = countersOf(SWEEP_SCAN) ?? [];
    const labels = counters.map((counter) => counter.label);
    expect(labels).toEqual([
      "Planned",
      "Probed",
      "Answered",
      "Identified",
      "New when it ran",
      "Probes sent",
    ]);
    expect(
      counters.find((counter) => counter.label === "New when it ran")?.value,
    ).toBe(formatCount(SWEEP_SCAN.new));
    expect(
      counters.find((counter) => counter.label === "Answered")?.detail,
    ).toMatch(/did not answer is not in the list/);
  });

  it("count devices read and finds, not addresses that answered, for a crawl", () => {
    // A crawl's finds include addresses that never answered, or were never probed.
    const counters = countersOf(CRAWL_SCAN) ?? [];
    expect(counters.map((counter) => counter.label)).toEqual([
      "Devices read",
      "Finds",
      "Probed",
      "Identified",
      "New when it ran",
      "Probes sent",
    ]);
    // It was made from a lab device: many finds, and nothing was sent anywhere.
    const value = (label: string) =>
      counters.find((counter) => counter.label === label)?.value;
    expect(CRAWL_SCAN.found).toBeGreaterThan(0);
    expect(value("Finds")).toBe(formatCount(CRAWL_SCAN.found));
    expect(value("Probed")).toBe("0");
    expect(value("Probes sent")).toBe("0");
  });

  it("do not claim how many devices an old crawl read: its record does not say", () => {
    // The recorded crawl as a version that did not count them left it.
    const old = { ...CRAWL_SCAN, devices_read: null, devices_failed: null };
    expect(
      (countersOf(old) ?? []).map((counter) => counter.label),
    ).not.toContain("Devices read");
    expect(unreadLine(old)).toBeNull();
  });

  it("come with what is missing when a device could not be read", () => {
    expect(CRAWL_PARTIAL_SCAN).toMatchObject({
      devices_read: 1,
      devices_failed: 1,
    });
    expect(unreadLine(CRAWL_PARTIAL_SCAN)).toBe(
      "1 device could not be read, so what it knows is missing here. The reason is under “What it did”.",
    );
    expect(unreadLine(CRAWL_SCAN)).toBeNull();
    expect(unreadLine(SWEEP_SCAN)).toBeNull();
  });

  it("come with what was left out when a crawl was told of more than it may probe", () => {
    // As the engine records it: it counts what was named, and lists what it looked at.
    const capped = { ...CRAWL_SCAN, planned: CRAWL_SCAN.found + 1_904 };
    expect(beyondReachLine(capped)).toBe(
      `The devices read named ${formatCount(1_904)} more addresses than a crawl may probe. Nothing was sent to them, and they are not in this list: start from fewer devices, or go fewer levels out.`,
    );
    expect(
      beyondReachLine({ ...capped, planned: CRAWL_SCAN.found + 1 }),
    ).toContain(
      "1 more address than a crawl may probe. Nothing was sent to it, and it is not in this list",
    );
    expect(beyondReachLine(CRAWL_SCAN)).toBeNull();
    // A crawl that was stopped has not got to all of them, which is not the same.
    expect(beyondReachLine({ ...capped, state: "cancelled" })).toBeNull();
    // Of a sweep, `planned` is what it set out to probe and `found` what answered.
    expect(SWEEP_SCAN.planned).toBeGreaterThan(SWEEP_SCAN.found);
    expect(beyondReachLine(SWEEP_SCAN)).toBeNull();
  });

  it("say when hosts may be missing because no ping could be sent", () => {
    const no_echo = "the system’s `ping` program was not found";
    const line = `Echo requests could not be sent, so a host that answers only to ping is missing here: ${no_echo}.`;
    expect(noEchoLine({ ...SWEEP_SCAN, no_echo })).toBe(line);
    expect(noEchoLine({ ...RUNNING_SCAN, no_echo })).toBe(line);
    // A crawl lists what the tables had, answered or not.
    expect(noEchoLine({ ...CRAWL_SCAN, no_echo })).toBe(
      `Echo requests could not be sent, so a host that answers only to ping is listed here without an answer: ${no_echo}.`,
    );
    // That scan says so as its error.
    expect(noEchoLine({ ...SWEEP_SCAN, state: "failed", no_echo })).toBeNull();
    expect(noEchoLine({ ...SWEEP_SCAN, no_echo: null })).toBeNull();
    // A scan recorded before this was says nothing about it.
    expect(noEchoLine(SWEEP_SCAN)).toBeNull();
  });

  it("read as one line in the list of scans", () => {
    expect(scanLine(SWEEP_SCAN)).toBe("3 of 6 addresses answered · 3 new then");
    expect(scanLine(RUNNING_SCAN)).toBe("Running…");
    expect(scanLine(CRAWL_SCAN)).toBe(
      `${formatCount(CRAWL_SCAN.found)} finds · 0 new then`,
    );
    expect(scanLine({ ...CANCELLED_SCAN, state: "failed" })).toBe(
      "Failed before anything answered",
    );
  });
});

describe("the progress of a running scan", () => {
  it("comes from its job", () => {
    const progress = progressOf(RUNNING_JOB);
    expect(progress).toEqual({ done: 0, total: 14, message: "" });
    expect(progress && progressLine("sweep", progress)).toBe(
      "0 of 14 addresses probed",
    );
  });

  it("is not a fraction for a crawl, whose total grows as it goes", () => {
    expect(progressLine("crawl", { done: 1, total: 3, message: "" })).toBe(
      "1 of 3 devices asked so far",
    );
    expect(progressLine("crawl", { done: 0, total: 0, message: "" })).toBe(
      "Reading the first devices",
    );
  });

  it("is unknown, not zero, until the job has answered", () => {
    expect(progressOf(undefined)).toBeNull();
  });
});

describe("the state of a scan", () => {
  it("is named and toned, and a state the engine adds later reads as itself", () => {
    expect(stateLabel(CANCELLED_SCAN.state)).toBe("Stopped");
    expect(stateTone(CANCELLED_SCAN.state)).toBe("idle");
    expect(stateLabel(FINISHED_EVENT.summary.state)).toBe("Finished");
    expect(stateLabel("paused")).toBe("paused");
    expect(stateTone("paused")).toBe("idle");
  });
});

describe("a capped list", () => {
  it("says how much of the whole it shows", () => {
    expect(coverageLine(3, 3)).toBeNull();
    expect(coverageLine(1_000, 4_096)).toBe(
      `Showing ${formatCount(1_000)} of ${formatCount(4_096)} finds`,
    );
  });

  it("asks for more a page at a time, up to what one read can give", () => {
    expect(nextLimit(1_000, 4_096)).toBe(2_000);
    expect(nextLimit(4_000, 4_096)).toBe(5_000);
    expect(nextLimit(5_000, 9_000)).toBeNull();
    expect(nextLimit(1_000, 800)).toBeNull();
  });
});
