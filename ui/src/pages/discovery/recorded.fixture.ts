/**
 * Answers recorded from a real `nocturne-server` (this build, 4 December
 * 2026), for the unit tests of this folder. Nothing here was written by
 * hand: each constant is the JSON a call or an event returned, pasted as it
 * came. The devices behind them are real software on loopback — the consoles
 * of simulated lab devices served over SSH and Telnet by `labs.expose`, and
 * net-snmp's `snmpd` — and the crawls ran through the real collectors against
 * the demo campus lab. Typed against `api/types`, so a type that drifts from
 * the wire fails the typecheck here.
 *
 * Not imported by the screen: test data only.
 */

import type { Job } from '@/api/types/core';
import type {
  AddPreview,
  DiscoveryFinishedEvent,
  DiscoveryFoundEvent,
  DiscoverySettings,
  Found,
  Ignored,
  Scan,
  Suggestions,
} from '@/api/types/discovery';

/** A finished sweep of 127.77.0.0/29 (ports only) that found three lab consoles exposed with `labs.expose`. */
export const SWEEP_SCAN: Scan = {
  "id": "lrblrouwzthbezuq",
  "kind": "sweep",
  "targets": "127.77.0.0/29",
  "note": "lab consoles",
  "job_id": "l2auxsmi5pxfocy7",
  "started_at": 1796354277342,
  "finished_at": 1796354277383,
  "state": "finished",
  "error": null,
  "planned": 6,
  "probed": 6,
  "found": 3,
  "identified": 0,
  "new": 3,
  "probes_sent": 18,
  "allow_public": false
};

/** One of those finds while it was new: an SSH console on an ephemeral port, so no `ssh_banner` (that is read on port 22 only) and no device type. */
export const SWEEP_NEW: Found = {
  "address": "127.77.0.2",
  "alive": true,
  "rtt_ms": 0.086,
  "via": "tcp/42937",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 42937,
      "service": "",
      "banner": "SSH-2.0-Nocturne_0.1.0"
    }
  ],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "127.77.0.2",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [],
  "told_by": null,
  "found_at": 1796354277346,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/42937",
      "detail": "accepted a TCP connection on port 42937"
    },
    {
      "field": "open_ports",
      "source": "tcp/42937",
      "detail": "port 42937 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    }
  ]
};

/** The Telnet console of the same sweep, while new. */
export const SWEEP_TELNET_NEW: Found = {
  "address": "127.77.0.3",
  "alive": true,
  "rtt_ms": 0.022,
  "via": "tcp/39729",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 39729,
      "service": "",
      "banner": "telnet"
    }
  ],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "127.77.0.3",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [],
  "told_by": null,
  "found_at": 1796354277346,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/39729",
      "detail": "accepted a TCP connection on port 39729"
    },
    {
      "field": "open_ports",
      "source": "tcp/39729",
      "detail": "port 39729 is open and said `telnet`"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    }
  ]
};

/** 127.77.0.2 re-read after `discovery.add` put it in the inventory. */
export const SWEEP_MANAGED: Found = {
  "address": "127.77.0.2",
  "alive": true,
  "rtt_ms": 0.086,
  "via": "tcp/42937",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 42937,
      "service": "",
      "banner": "SSH-2.0-Nocturne_0.1.0"
    }
  ],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "127.77.0.2",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": "ogrixg6roeunkwfj",
  "device_name": "127.77.0.2",
  "ignored": false,
  "path": [],
  "told_by": null,
  "found_at": 1796354277346,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/42937",
      "detail": "accepted a TCP connection on port 42937"
    },
    {
      "field": "open_ports",
      "source": "tcp/42937",
      "detail": "port 42937 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    },
    {
      "field": "device_id",
      "source": "inventory",
      "detail": "`127.77.0.2` is already in the inventory with this address"
    }
  ]
};

/** 127.77.0.4 re-read after `discovery.ignore`. */
export const SWEEP_IGNORED: Found = {
  "address": "127.77.0.4",
  "alive": true,
  "rtt_ms": 0.036,
  "via": "tcp/39513",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 39513,
      "service": "",
      "banner": "SSH-2.0-Nocturne_0.1.0"
    }
  ],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "127.77.0.4",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": true,
  "path": [],
  "told_by": null,
  "found_at": 1796354277346,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/39513",
      "detail": "accepted a TCP connection on port 39513"
    },
    {
      "field": "open_ports",
      "source": "tcp/39513",
      "detail": "port 39513 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    }
  ]
};

/** net-snmp's snmpd on 127.77.0.9 answering a v2c credential: matched to the `linux` profile by sysDescr. */
export const SNMP_IDENTIFIED: Found = {
  "address": "127.77.0.9",
  "alive": true,
  "rtt_ms": 0.069,
  "via": "icmp",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [],
  "snmp": {
    "credential_id": "e2yjaadrudpfucls",
    "credential_name": "Lab read-only community",
    "sys_name": "lab-snmp-host",
    "sys_descr": "Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64",
    "sys_object_id": "1.3.6.1.4.1.8072.3.2.10",
    "uptime_s": 21
  },
  "ssh_banner": null,
  "profile": {
    "id": "linux",
    "name": "Linux",
    "method": "snmp",
    "evidence": "sysDescr: Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64"
  },
  "suggested": {
    "name": "lab-snmp-host",
    "transport": "none",
    "role": "",
    "profile": "linux",
    "site": "",
    "snmp_credential_id": "e2yjaadrudpfucls"
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [],
  "told_by": null,
  "found_at": 1796355565436,
  "evidence": [
    {
      "field": "alive",
      "source": "icmp",
      "detail": "answered an echo request in 0.1 ms"
    },
    {
      "field": "snmp",
      "source": "snmp",
      "detail": "the agent answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
    },
    {
      "field": "profile",
      "source": "snmp",
      "detail": "the device type `linux` matched on sysDescr: Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64"
    },
    {
      "field": "suggested.name",
      "source": "snmp",
      "detail": "the device calls itself `lab-snmp-host` (sysName)"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    }
  ]
};

/** A one-level crawl from the demo campus's Campus/DS1 with ARP tables, candidates probed on TCP port 2 only. */
export const CRAWL_SCAN: Scan = {
  "id": "xmzdekrfdkqqihj5",
  "kind": "crawl",
  "targets": "Campus/DS1",
  "note": "silent candidates (arp)",
  "job_id": "23ne5icx5rqhnczu",
  "started_at": 1796355509965,
  "finished_at": 1796355510204,
  "state": "finished",
  "error": null,
  "planned": 18,
  "probed": 3,
  "found": 18,
  "identified": 0,
  "new": 3,
  "probes_sent": 6,
  "allow_public": false
};

/** A candidate from DS1's ARP table that was probed and answered nothing. */
export const CRAWL_SILENT: Found = {
  "address": "10.10.10.100",
  "alive": false,
  "rtt_ms": null,
  "via": "neighbor",
  "hostname": null,
  "mac": "02:4e:43:d1:04:01",
  "vendor": null,
  "open_ports": [],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "10.10.10.100",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "Lab: Campus",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [
    "Campus/DS1"
  ],
  "told_by": {
    "device_id": "kav73t4cfenyx43s",
    "device_name": "Campus/DS1",
    "protocol": "arp",
    "local_interface": "Vlan10",
    "remote_interface": "",
    "reported_name": "",
    "capabilities": ""
  },
  "found_at": 1796355510192,
  "evidence": [
    {
      "field": "alive",
      "source": "neighbor",
      "detail": "did not answer any probe; `Campus/DS1` has it in its arp table"
    },
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`Campus/DS1` listed it in its arp table on Vlan10"
    },
    {
      "field": "mac",
      "source": "neighbor",
      "detail": "`Campus/DS1` has 10.10.10.100 at 02:4e:43:d1:04:01"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    }
  ]
};

/** A CDP neighbour of DS1 already in the inventory (by a collected interface address): never probed. */
export const CRAWL_MANAGED: Found = {
  "address": "10.10.99.13",
  "alive": false,
  "rtt_ms": null,
  "via": "neighbor",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "10.10.99.13",
    "transport": "none",
    "role": "switch",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": "tg2avd5ggzwmh5iq",
  "device_name": "Campus/AS3",
  "ignored": false,
  "path": [
    "Campus/DS1"
  ],
  "told_by": {
    "device_id": "kav73t4cfenyx43s",
    "device_name": "Campus/DS1",
    "protocol": "cdp",
    "local_interface": "GigabitEthernet1/0/13",
    "remote_interface": "GigabitEthernet0/1",
    "reported_name": "AS3",
    "capabilities": "Switch IGMP"
  },
  "found_at": 1796355510182,
  "evidence": [
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`Campus/DS1` listed it in its cdp table as `AS3` on GigabitEthernet1/0/13 (its GigabitEthernet0/1)"
    },
    {
      "field": "suggested.name",
      "source": "icmp",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
    },
    {
      "field": "suggested.role",
      "source": "neighbor",
      "detail": "`Campus/DS1` reports this neighbour's capabilities as `Switch IGMP`"
    },
    {
      "field": "device_id",
      "source": "inventory",
      "detail": "`Campus/AS3` is already in the inventory with this address"
    }
  ]
};

/** `discovery.scans` two seconds into a sweep at three probes a second: a running record has no counters yet. */
export const RUNNING_SCAN: Scan = {
  "id": "yfvgytq3yoc4racz",
  "kind": "sweep",
  "targets": "127.77.1.0/28",
  "note": "slow, to be stopped",
  "job_id": "fgehjlnvgddjhjix",
  "started_at": 1796355590085,
  "finished_at": null,
  "state": "running",
  "error": null,
  "planned": 14,
  "probed": 0,
  "found": 0,
  "identified": 0,
  "new": 0,
  "probes_sent": 0,
  "allow_public": false
};

/** `jobs.get` for that sweep at the same moment. */
export const RUNNING_JOB: Job = {
  "id": "fgehjlnvgddjhjix",
  "kind": "discovery.scan",
  "title": "Scanning 127.77.1.0/28 (14 addresses)",
  "state": "running",
  "origin": "user",
  "device_ids": [],
  "done": 0,
  "total": 14,
  "message": "",
  "started_at": 1796355590091,
  "finished_at": null,
  "error": null,
  "result": null,
  "log": [
    {
      "ts": 1796355590100,
      "level": "info",
      "message": "14 addresses, at most 3 probes per second, 64 at a time"
    }
  ],
  "log_dropped": 0
};

/** The same sweep after `jobs.cancel`. */
export const CANCELLED_SCAN: Scan = {
  "id": "yfvgytq3yoc4racz",
  "kind": "sweep",
  "targets": "127.77.1.0/28",
  "note": "slow, to be stopped",
  "job_id": "fgehjlnvgddjhjix",
  "started_at": 1796355590085,
  "finished_at": 1796355592252,
  "state": "cancelled",
  "error": null,
  "planned": 14,
  "probed": 0,
  "found": 0,
  "identified": 0,
  "new": 0,
  "probes_sent": 21,
  "allow_public": false
};

/** `discovery.preview` of a find already added and one ignored: both skipped, each with the engine's reason. */
export const PREVIEW_SKIPS: AddPreview = {
  "scan_id": "lrblrouwzthbezuq",
  "rows": [
    {
      "address": "127.77.0.2",
      "name": "127.77.0.2 (127.77.0.2)",
      "profile": "",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "credential_id": null,
      "status": "skip",
      "reason": "already in the inventory as `127.77.0.2`",
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/42937",
          "detail": "accepted a TCP connection on port 42937"
        },
        {
          "field": "open_ports",
          "source": "tcp/42937",
          "detail": "port 42937 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "icmp",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "tcp",
          "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
        },
        {
          "field": "device_id",
          "source": "inventory",
          "detail": "`127.77.0.2` is already in the inventory with this address"
        },
        {
          "field": "suggested.name",
          "source": "inventory",
          "detail": "a device named `127.77.0.2` already exists, so the address was appended"
        }
      ]
    },
    {
      "address": "127.77.0.4",
      "name": "127.77.0.4",
      "profile": "",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "credential_id": null,
      "status": "skip",
      "reason": "on the ignore list",
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/39513",
          "detail": "accepted a TCP connection on port 39513"
        },
        {
          "field": "open_ports",
          "source": "tcp/39513",
          "detail": "port 39513 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "icmp",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "tcp",
          "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
        }
      ]
    }
  ],
  "new": 0,
  "skipped": 2
};

/** `discovery.preview` of the snmpd find with `defaults: {site: 'HQ'}`. */
export const PREVIEW_SNMP: AddPreview = {
  "scan_id": "n7sajvokyxl5c3sj",
  "rows": [
    {
      "address": "127.77.0.9",
      "name": "lab-snmp-host",
      "profile": "linux",
      "transport": "none",
      "site": "HQ",
      "role": "",
      "tags": [],
      "monitor_snmp": true,
      "snmp_credential_id": "e2yjaadrudpfucls",
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "alive",
          "source": "icmp",
          "detail": "answered an echo request in 0.1 ms"
        },
        {
          "field": "snmp",
          "source": "snmp",
          "detail": "the agent answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
        },
        {
          "field": "profile",
          "source": "snmp",
          "detail": "the device type `linux` matched on sysDescr: Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64"
        },
        {
          "field": "suggested.name",
          "source": "snmp",
          "detail": "the device calls itself `lab-snmp-host` (sysName)"
        },
        {
          "field": "suggested.transport",
          "source": "tcp",
          "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
        }
      ]
    }
  ],
  "new": 1,
  "skipped": 0
};

/** `discovery.suggest` from the server in this build's sandbox: its network is TEST-NET-1 space, so a sweep of it needs public scans allowed. */
export const SUGGESTIONS: Suggestions = {
  "networks": [
    {
      "cidr": "192.0.2.0/24",
      "interface": "eth0",
      "hosts": 254,
      "address": "192.0.2.2",
      "too_large": false,
      "needs_allow_public": true
    }
  ],
  "gateways": [
    {
      "address": "192.0.2.1",
      "interface": "eth0",
      "destination": "0.0.0.0/0"
    }
  ],
  "local": false,
  "max_hosts": 4096
};

/** `settings.get {section: 'discovery'}` with nothing changed: the engine's defaults. */
export const SETTINGS: DiscoverySettings = {
  "max_hosts": 4096,
  "rate": 500,
  "concurrency": 64,
  "timeout_ms": 800,
  "ports": "22,23,80,443,161,8291",
  "allow_public": false,
  "never_scan": [],
  "keep_scans": 20,
  "max_crawl_depth": 3
};

/** `discovery.ignored` after one address was ignored with a note. */
export const IGNORED: Ignored[] = [
  {
    "address": "127.77.0.4",
    "note": "",
    "at": 1796354443688
  }
];

/** A `discovery.found` payload from the event stream during a sweep. */
export const FOUND_EVENT: DiscoveryFoundEvent = {
  "scan_id": "uymlgqy5ibhuprgy",
  "host": {
    "address": "127.77.0.2",
    "alive": true,
    "rtt_ms": 0.045,
    "via": "tcp/42937",
    "hostname": null,
    "mac": null,
    "vendor": null,
    "open_ports": [
      {
        "port": 42937,
        "service": "",
        "banner": "SSH-2.0-Nocturne_0.1.0"
      }
    ],
    "snmp": null,
    "ssh_banner": null,
    "profile": null,
    "suggested": {
      "name": "127.77.0.2",
      "transport": "none",
      "role": "",
      "profile": "",
      "site": "",
      "snmp_credential_id": null
    },
    "device_id": "ogrixg6roeunkwfj",
    "device_name": "127.77.0.2",
    "ignored": false,
    "path": [],
    "told_by": null,
    "found_at": 1796354457651,
    "evidence": [
      {
        "field": "alive",
        "source": "tcp/42937",
        "detail": "accepted a TCP connection on port 42937"
      },
      {
        "field": "open_ports",
        "source": "tcp/42937",
        "detail": "port 42937 is open and said `SSH-2.0-Nocturne_0.1.0`"
      },
      {
        "field": "device_id",
        "source": "inventory",
        "detail": "`127.77.0.2` is already in the inventory with this address"
      },
      {
        "field": "suggested.name",
        "source": "icmp",
        "detail": "nothing named it, so the address is the name"
      },
      {
        "field": "suggested.transport",
        "source": "tcp",
        "detail": "neither port 22 nor port 23 is open, so Nocturne would only monitor it"
      }
    ]
  }
};

/** The `discovery.finished` payload of the same sweep. */
export const FINISHED_EVENT: DiscoveryFinishedEvent = {
  "scan_id": "uymlgqy5ibhuprgy",
  "summary": {
    "scan_id": "uymlgqy5ibhuprgy",
    "state": "finished",
    "probed": 6,
    "planned": 6,
    "found": 3,
    "identified": 0,
    "new": 1,
    "probes_sent": 18
  }
};
