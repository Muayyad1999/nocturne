/**
 * Answers recorded from this build's engine on 25 December 2026, for the unit
 * tests of this folder. Nothing here was written by hand: each constant is
 * the JSON a call or an event returned, pasted as it came.
 *
 * All but three were answered by a real `nocturne-server` that sent real
 * packets to real services on loopback: the consoles of simulated lab devices,
 * served over SSH and Telnet by `labs.expose`, and net-snmp's `snmpd`
 * (configured to describe itself as a Debian host). The crawls ran through the
 * real collectors against the demo campus lab, of which nothing had been read
 * before. `CRAWL_SILENT` and `CRAWL_REFUSED` are about addresses that are not
 * on loopback, so nothing was sent for them: they are the same engine's
 * answers in the crate's test harness, where a probe layer that stays silent
 * stands in for the network and SW1 is a fake device served over SSH.
 * `FAILED_EVENT` comes from the harness too: only a broken store fails a scan.
 *
 * Typed against `api/types`, so a type that drifts from the wire fails the
 * typecheck here. Not imported by the screen: test data only.
 */

import type { Job } from '@/api/types/core';
import type {
  AddPreview,
  AddResult,
  DiscoveryAddedEvent,
  DiscoveryFinishedEvent,
  DiscoveryFoundEvent,
  DiscoveryIgnoredChangedEvent,
  DiscoveryProgressEvent,
  DiscoveryScansChangedEvent,
  DiscoverySettings,
  Found,
  Ignored,
  IgnoreResult,
  Scan,
  ScanDeleteResult,
  StartedScan,
  Suggestions,
  UnignoreResult,
} from '@/api/types/discovery';

/**
 * A finished sweep of 127.77.0.0/29 (ports only) that found three lab consoles exposed with
 * `labs.expose`.
 */
export const SWEEP_SCAN: Scan = {
  "id": "knprop6dn6vtca5n",
  "kind": "sweep",
  "targets": "127.77.0.0/29",
  "note": "lab consoles",
  "job_id": "36ttmmwfhcxrcuge",
  "started_at": 1798169336842,
  "finished_at": 1798169336889,
  "state": "finished",
  "error": null,
  "planned": 6,
  "probed": 6,
  "found": 3,
  "identified": 0,
  "new": 3,
  "probes_sent": 18,
  "allow_public": false,
  "devices_read": null,
  "devices_failed": null
};

/**
 * One of those finds while it was new: an SSH console on an ephemeral port, so no `ssh_banner`
 * (that is read on port 22 only) and no device type.
 */
export const SWEEP_NEW: Found = {
  "address": "127.77.0.2",
  "alive": true,
  "rtt_ms": 0.205,
  "via": "tcp/38873",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 38873,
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
  "lab_id": null,
  "found_at": 1798169336849,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/38873",
      "detail": "accepted a TCP connection on port 38873"
    },
    {
      "field": "open_ports",
      "source": "tcp/38873",
      "detail": "port 38873 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/** The Telnet console of the same sweep, while new. */
export const SWEEP_TELNET_NEW: Found = {
  "address": "127.77.0.3",
  "alive": true,
  "rtt_ms": 0.037,
  "via": "tcp/33651",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 33651,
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
  "lab_id": null,
  "found_at": 1798169336849,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/33651",
      "detail": "accepted a TCP connection on port 33651"
    },
    {
      "field": "open_ports",
      "source": "tcp/33651",
      "detail": "port 33651 is open and said `telnet`"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/** 127.77.0.2 re-read after `discovery.add` put it in the inventory. */
export const SWEEP_MANAGED: Found = {
  "address": "127.77.0.2",
  "alive": true,
  "rtt_ms": 0.205,
  "via": "tcp/38873",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 38873,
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
  "device_id": "pi54grptqifj4aj2",
  "device_name": "127.77.0.2",
  "ignored": false,
  "path": [],
  "told_by": null,
  "lab_id": null,
  "found_at": 1798169336849,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/38873",
      "detail": "accepted a TCP connection on port 38873"
    },
    {
      "field": "open_ports",
      "source": "tcp/38873",
      "detail": "port 38873 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    },
    {
      "field": "device_id",
      "source": "inventory",
      "detail": "`127.77.0.2` is in the inventory at this address"
    }
  ]
};

/** 127.77.0.4 re-read after `discovery.ignore`. */
export const SWEEP_IGNORED: Found = {
  "address": "127.77.0.4",
  "alive": true,
  "rtt_ms": 0.154,
  "via": "tcp/46379",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [
    {
      "port": 46379,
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
  "lab_id": null,
  "found_at": 1798169336849,
  "evidence": [
    {
      "field": "alive",
      "source": "tcp/46379",
      "detail": "accepted a TCP connection on port 46379"
    },
    {
      "field": "open_ports",
      "source": "tcp/46379",
      "detail": "port 46379 is open and said `SSH-2.0-Nocturne_0.1.0`"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/**
 * net-snmp's snmpd on 127.77.0.9 answering an echo request and a v2c credential: matched to the
 * `linux` profile by sysDescr.
 */
export const SNMP_IDENTIFIED: Found = {
  "address": "127.77.0.9",
  "alive": true,
  "rtt_ms": 0.839,
  "via": "icmp",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [],
  "snmp": {
    "credential_id": "5atvq7spi2ji35sm",
    "credential_name": "Lab read-only community",
    "port": 161,
    "sys_name": "lab-snmp-host",
    "sys_descr": "Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64",
    "sys_object_id": "1.3.6.1.4.1.8072.3.2.10",
    "uptime_s": 2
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
    "snmp_credential_id": "5atvq7spi2ji35sm"
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [],
  "told_by": null,
  "lab_id": null,
  "found_at": 1798169337713,
  "evidence": [
    {
      "field": "alive",
      "source": "icmp",
      "detail": "answered an echo request in 0.8 ms"
    },
    {
      "field": "snmp",
      "source": "snmp",
      "detail": "the agent on UDP port 161 answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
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
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/**
 * A sweep of three addresses with no echo requests and no ports, only SNMP on UDP port 1161: one
 * GET each.
 */
export const SNMP_ONLY_SCAN: Scan = {
  "id": "53fv3mc46tir34pr",
  "kind": "sweep",
  "targets": "127.77.0.8-127.77.0.10",
  "note": "agents on 1161",
  "job_id": "fs6bs456obtagsag",
  "started_at": 1798169337833,
  "finished_at": 1798169338651,
  "state": "finished",
  "error": null,
  "planned": 3,
  "probed": 3,
  "found": 1,
  "identified": 1,
  "new": 1,
  "probes_sent": 3,
  "allow_public": false,
  "devices_read": null,
  "devices_failed": null
};

/** The same agent, found by SNMP alone. */
export const SNMP_ONLY: Found = {
  "address": "127.77.0.9",
  "alive": true,
  "rtt_ms": null,
  "via": "snmp",
  "hostname": null,
  "mac": null,
  "vendor": null,
  "open_ports": [],
  "snmp": {
    "credential_id": "5atvq7spi2ji35sm",
    "credential_name": "Lab read-only community",
    "port": 1161,
    "sys_name": "lab-snmp-host",
    "sys_descr": "Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64",
    "sys_object_id": "1.3.6.1.4.1.8072.3.2.10",
    "uptime_s": 3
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
    "snmp_credential_id": "5atvq7spi2ji35sm"
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [],
  "told_by": null,
  "lab_id": null,
  "found_at": 1798169337836,
  "evidence": [
    {
      "field": "snmp",
      "source": "snmp",
      "detail": "the agent on UDP port 1161 answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
    },
    {
      "field": "alive",
      "source": "snmp",
      "detail": "answered SNMP; no echo request was sent and no TCP port was tried"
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
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/**
 * A one-level crawl from the demo campus's Campus/DS1 with ARP tables, a credential to offer and
 * the settings' ports: all of it stayed inside the lab.
 */
export const CRAWL_SCAN: Scan = {
  "id": "l2gjnqmsvtbchzbv",
  "kind": "crawl",
  "targets": "Campus/DS1",
  "note": "from the distribution switch",
  "job_id": "762jlind7nn3cpdl",
  "started_at": 1798169339330,
  "finished_at": 1798169342358,
  "state": "finished",
  "error": null,
  "planned": 18,
  "probed": 0,
  "found": 18,
  "identified": 0,
  "new": 0,
  "probes_sent": 0,
  "allow_public": false,
  "devices_read": 1,
  "devices_failed": 0
};

/**
 * A CDP neighbour of DS1, matched to the lab's own device by an interface the crawl read through
 * the simulator.
 */
export const CRAWL_MANAGED: Found = {
  "address": "10.10.99.11",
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
    "name": "10.10.99.11",
    "transport": "none",
    "role": "switch",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": "q4dyyvmpbk3bpij7",
  "device_name": "Campus/AS1",
  "ignored": false,
  "path": [
    "Campus/DS1"
  ],
  "told_by": {
    "device_id": "nrfhl7c7hy7ldnyq",
    "device_name": "Campus/DS1",
    "protocol": "cdp",
    "local_interface": "GigabitEthernet1/0/11",
    "remote_interface": "GigabitEthernet0/1",
    "reported_name": "AS1",
    "capabilities": "Switch IGMP",
    "prefix": ""
  },
  "lab_id": "c755y33we7nepsle",
  "found_at": 1798169342342,
  "evidence": [
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`Campus/DS1` listed it in its cdp table as `AS1` on GigabitEthernet1/0/11 (its GigabitEthernet0/1)"
    },
    {
      "field": "lab_id",
      "source": "lab",
      "detail": "`Campus/DS1` is a simulated device, so 10.10.99.11 exists only inside its lab: nothing was sent to it on the real network"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    },
    {
      "field": "suggested.role",
      "source": "neighbor",
      "detail": "`Campus/DS1` reports this neighbour's capabilities as `Switch IGMP`"
    },
    {
      "field": "device_id",
      "source": "inventory",
      "detail": "`Campus/AS1`, a device of the same lab, is in the inventory, and its interface Vlan99 holds this address (as last collected)"
    }
  ]
};

/** An address in one of its tables that no device of the inventory holds. */
export const CRAWL_LAB_ONLY: Found = {
  "address": "10.10.30.100",
  "alive": false,
  "rtt_ms": null,
  "via": "neighbor",
  "hostname": null,
  "mac": "02:4e:43:d1:09:01",
  "vendor": null,
  "open_ports": [],
  "snmp": null,
  "ssh_banner": null,
  "profile": null,
  "suggested": {
    "name": "10.10.30.100",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [
    "Campus/DS2"
  ],
  "told_by": {
    "device_id": "2quuuwyhw2oimfwe",
    "device_name": "Campus/DS2",
    "protocol": "arp",
    "local_interface": "Vlan30",
    "remote_interface": "",
    "reported_name": "",
    "capabilities": "",
    "prefix": ""
  },
  "lab_id": "c755y33we7nepsle",
  "found_at": 1798169344816,
  "evidence": [
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`Campus/DS2` listed it in its arp table on Vlan30"
    },
    {
      "field": "lab_id",
      "source": "lab",
      "detail": "`Campus/DS2` is a simulated device, so 10.10.30.100 exists only inside its lab: nothing was sent to it on the real network"
    },
    {
      "field": "mac",
      "source": "neighbor",
      "detail": "`Campus/DS2` has 10.10.30.100 at 02:4e:43:d1:09:01"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    }
  ]
};

/**
 * The next hop of one of DS1's routes: a routing table names the network behind it, not the
 * device.
 */
export const CRAWL_NEXT_HOP: Found = {
  "address": "10.0.0.1",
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
    "name": "10.0.0.1",
    "transport": "none",
    "role": "",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": "r2ghgofoymzo43qu",
  "device_name": "Campus/EDGE",
  "ignored": false,
  "path": [
    "Campus/DS1"
  ],
  "told_by": {
    "device_id": "nrfhl7c7hy7ldnyq",
    "device_name": "Campus/DS1",
    "protocol": "route",
    "local_interface": "GigabitEthernet1/0/1",
    "remote_interface": "",
    "reported_name": "",
    "capabilities": "",
    "prefix": "0.0.0.0/0"
  },
  "lab_id": "c755y33we7nepsle",
  "found_at": 1798169345219,
  "evidence": [
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`Campus/DS1` has it as the next hop to `0.0.0.0/0` in its route table on GigabitEthernet1/0/1"
    },
    {
      "field": "lab_id",
      "source": "lab",
      "detail": "`Campus/DS1` is a simulated device, so 10.0.0.1 exists only inside its lab: nothing was sent to it on the real network"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    },
    {
      "field": "device_id",
      "source": "inventory",
      "detail": "`Campus/EDGE`, a device of the same lab, is in the inventory, and its interface GigabitEthernet0/1 holds this address (as last collected)"
    }
  ]
};

/** A crawl from DS1 and from a device at an address where nothing listens. */
export const CRAWL_PARTIAL_SCAN: Scan = {
  "id": "iikyy7cuuvvvaszd",
  "kind": "crawl",
  "targets": "GHOST, Campus/DS1",
  "note": "",
  "job_id": "hfulhokfr3k4du32",
  "started_at": 1798169345336,
  "finished_at": 1798169345553,
  "state": "finished",
  "error": null,
  "planned": 5,
  "probed": 0,
  "found": 5,
  "identified": 0,
  "new": 0,
  "probes_sent": 0,
  "allow_public": false,
  "devices_read": 1,
  "devices_failed": 1
};

/**
 * A neighbour of a device on the real network that was probed and answered nothing (test harness,
 * see above).
 */
export const CRAWL_SILENT: Found = {
  "address": "10.0.0.2",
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
    "name": "10.0.0.2",
    "transport": "none",
    "role": "switch",
    "profile": "",
    "site": "HQ",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [
    "SW1"
  ],
  "told_by": {
    "device_id": "vqk2ky3wc4dudogo",
    "device_name": "SW1",
    "protocol": "cdp",
    "local_interface": "GigabitEthernet0/1",
    "remote_interface": "GigabitEthernet1/0/1",
    "reported_name": "SW2.campus.example",
    "capabilities": "Switch IGMP",
    "prefix": ""
  },
  "lab_id": null,
  "found_at": 1798169414182,
  "evidence": [
    {
      "field": "alive",
      "source": "neighbor",
      "detail": "did not answer any probe; `SW1` has it in its cdp table"
    },
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`SW1` listed it in its cdp table as `SW2.campus.example` on GigabitEthernet0/1 (its GigabitEthernet1/0/1)"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "tcp",
      "detail": "neither port 22 nor port 23 accepted a connection, so Nocturne would only monitor it"
    },
    {
      "field": "suggested.role",
      "source": "neighbor",
      "detail": "`SW1` reports this neighbour's capabilities as `Switch IGMP`"
    }
  ]
};

/**
 * A neighbour in public address space, which the settings do not allow: listed, and sent nothing
 * (test harness).
 */
export const CRAWL_REFUSED: Found = {
  "address": "203.0.113.1",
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
    "name": "203.0.113.1",
    "transport": "none",
    "role": "switch",
    "profile": "",
    "site": "",
    "snmp_credential_id": null
  },
  "device_id": null,
  "device_name": null,
  "ignored": false,
  "path": [
    "SW1"
  ],
  "told_by": {
    "device_id": "vqk2ky3wc4dudogo",
    "device_name": "SW1",
    "protocol": "cdp",
    "local_interface": "GigabitEthernet0/24",
    "remote_interface": "GigabitEthernet1/0/1",
    "reported_name": "isp-gw",
    "capabilities": "Switch IGMP",
    "prefix": ""
  },
  "lab_id": null,
  "found_at": 1798169414182,
  "evidence": [
    {
      "field": "told_by",
      "source": "neighbor",
      "detail": "`SW1` listed it in its cdp table as `isp-gw` on GigabitEthernet0/24 (its GigabitEthernet1/0/1)"
    },
    {
      "field": "address",
      "source": "settings",
      "detail": "203.0.113.1 is a public address, and Settings → Discovery does not allow probing public address space, so nothing was sent to it"
    },
    {
      "field": "suggested.name",
      "source": "address",
      "detail": "nothing named it, so the address is the name"
    },
    {
      "field": "suggested.transport",
      "source": "default",
      "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
    },
    {
      "field": "suggested.role",
      "source": "neighbor",
      "detail": "`SW1` reports this neighbour's capabilities as `Switch IGMP`"
    }
  ]
};

/** `discovery.scans` two seconds into a sweep at three probes a second. */
export const RUNNING_SCAN: Scan = {
  "id": "tyk26ui3eifugzrb",
  "kind": "sweep",
  "targets": "127.77.1.0/28",
  "note": "slow, to be stopped",
  "job_id": "hgvw4uowtczxzzvv",
  "started_at": 1798169345599,
  "finished_at": null,
  "state": "running",
  "error": null,
  "planned": 14,
  "probed": 0,
  "found": 0,
  "identified": 0,
  "new": 0,
  "probes_sent": 5,
  "allow_public": false,
  "devices_read": null,
  "devices_failed": null
};

/** `jobs.get` for that sweep at the same moment. */
export const RUNNING_JOB: Job = {
  "id": "hgvw4uowtczxzzvv",
  "kind": "discovery.scan",
  "title": "Scanning 127.77.1.0/28 (14 addresses)",
  "state": "running",
  "origin": "user",
  "device_ids": [],
  "done": 0,
  "total": 14,
  "message": "",
  "started_at": 1798169345600,
  "finished_at": null,
  "error": null,
  "result": null,
  "log": [
    {
      "ts": 1798169345600,
      "level": "info",
      "message": "14 addresses, at most 3 probes per second, 64 at a time"
    }
  ],
  "log_dropped": 0
};

/** The same sweep after `jobs.cancel`. */
export const CANCELLED_SCAN: Scan = {
  "id": "tyk26ui3eifugzrb",
  "kind": "sweep",
  "targets": "127.77.1.0/28",
  "note": "slow, to be stopped",
  "job_id": "hgvw4uowtczxzzvv",
  "started_at": 1798169345599,
  "finished_at": 1798169347628,
  "state": "cancelled",
  "error": null,
  "planned": 14,
  "probed": 0,
  "found": 0,
  "identified": 0,
  "new": 0,
  "probes_sent": 7,
  "allow_public": false,
  "devices_read": null,
  "devices_failed": null
};

/** `discovery.preview` with `all: true` of the console sweep, while all three were new. */
export const PREVIEW_ALL: AddPreview = {
  "scan_id": "knprop6dn6vtca5n",
  "rows": [
    {
      "address": "127.77.0.2",
      "name": "127.77.0.2",
      "profile": "",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor": true,
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "snmp_port": null,
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/38873",
          "detail": "accepted a TCP connection on port 38873"
        },
        {
          "field": "open_ports",
          "source": "tcp/38873",
          "detail": "port 38873 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "address",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        }
      ]
    },
    {
      "address": "127.77.0.3",
      "name": "127.77.0.3",
      "profile": "",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor": true,
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "snmp_port": null,
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/33651",
          "detail": "accepted a TCP connection on port 33651"
        },
        {
          "field": "open_ports",
          "source": "tcp/33651",
          "detail": "port 33651 is open and said `telnet`"
        },
        {
          "field": "suggested.name",
          "source": "address",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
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
      "monitor": true,
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "snmp_port": null,
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/46379",
          "detail": "accepted a TCP connection on port 46379"
        },
        {
          "field": "open_ports",
          "source": "tcp/46379",
          "detail": "port 46379 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "address",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        }
      ]
    }
  ],
  "new": 3,
  "skipped": 0
};

/**
 * `discovery.preview` of a find already added and one ignored: both skipped, each with the
 * engine's reason.
 */
export const PREVIEW_SKIPS: AddPreview = {
  "scan_id": "knprop6dn6vtca5n",
  "rows": [
    {
      "address": "127.77.0.2",
      "name": "127.77.0.2",
      "profile": "",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor": true,
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "snmp_port": null,
      "credential_id": null,
      "status": "skip",
      "reason": "already in the inventory as `127.77.0.2`",
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/38873",
          "detail": "accepted a TCP connection on port 38873"
        },
        {
          "field": "open_ports",
          "source": "tcp/38873",
          "detail": "port 38873 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "address",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        },
        {
          "field": "device_id",
          "source": "inventory",
          "detail": "`127.77.0.2` is in the inventory at this address"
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
      "monitor": true,
      "monitor_snmp": false,
      "snmp_credential_id": null,
      "snmp_port": null,
      "credential_id": null,
      "status": "skip",
      "reason": "on the ignore list",
      "evidence": [
        {
          "field": "alive",
          "source": "tcp/46379",
          "detail": "accepted a TCP connection on port 46379"
        },
        {
          "field": "open_ports",
          "source": "tcp/46379",
          "detail": "port 46379 is open and said `SSH-2.0-Nocturne_0.1.0`"
        },
        {
          "field": "suggested.name",
          "source": "address",
          "detail": "nothing named it, so the address is the name"
        },
        {
          "field": "suggested.transport",
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        }
      ]
    }
  ],
  "new": 0,
  "skipped": 2
};

/** `discovery.preview` of the find made by SNMP alone, with `defaults: {site: 'HQ'}`. */
export const PREVIEW_SNMP: AddPreview = {
  "scan_id": "53fv3mc46tir34pr",
  "rows": [
    {
      "address": "127.77.0.9",
      "name": "lab-snmp-host",
      "profile": "linux",
      "transport": "none",
      "site": "HQ",
      "role": "",
      "tags": [],
      "monitor": true,
      "monitor_snmp": true,
      "snmp_credential_id": "5atvq7spi2ji35sm",
      "snmp_port": 1161,
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "snmp",
          "source": "snmp",
          "detail": "the agent on UDP port 1161 answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
        },
        {
          "field": "alive",
          "source": "snmp",
          "detail": "answered SNMP; no echo request was sent and no TCP port was tried"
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
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        }
      ]
    }
  ],
  "new": 1,
  "skipped": 0
};

/** The same with `defaults: {monitor: false}`. */
export const PREVIEW_UNMONITORED: AddPreview = {
  "scan_id": "53fv3mc46tir34pr",
  "rows": [
    {
      "address": "127.77.0.9",
      "name": "lab-snmp-host",
      "profile": "linux",
      "transport": "none",
      "site": "",
      "role": "",
      "tags": [],
      "monitor": false,
      "monitor_snmp": true,
      "snmp_credential_id": "5atvq7spi2ji35sm",
      "snmp_port": 1161,
      "credential_id": null,
      "status": "new",
      "reason": null,
      "evidence": [
        {
          "field": "snmp",
          "source": "snmp",
          "detail": "the agent on UDP port 1161 answered the credential `Lab read-only community` with sysDescr `Linux lab-snmp-host 6.1.0-28-amd64 #1 SMP Debian 6.1.119-1 x86_64`"
        },
        {
          "field": "alive",
          "source": "snmp",
          "detail": "answered SNMP; no echo request was sent and no TCP port was tried"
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
          "source": "default",
          "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
        },
        {
          "field": "monitor",
          "source": "user",
          "detail": "the import asked for the devices to join with monitoring off"
        }
      ]
    }
  ],
  "new": 1,
  "skipped": 0
};

/**
 * `discovery.suggest` from the server in this build's sandbox: its network is TEST-NET-1 space, so
 * a sweep of it needs public scans allowed.
 */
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
    "note": "a lab console, not a device",
    "at": 1798169337140
  }
];

/**
 * A `discovery.found` payload from the event stream of a second sweep, by when 127.77.0.2 was
 * managed.
 */
export const FOUND_EVENT: DiscoveryFoundEvent = {
  "scan_id": "gemxihcfywyjqdm2",
  "host": {
    "address": "127.77.0.2",
    "alive": true,
    "rtt_ms": 0.224,
    "via": "tcp/38873",
    "hostname": null,
    "mac": null,
    "vendor": null,
    "open_ports": [
      {
        "port": 38873,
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
    "device_id": "pi54grptqifj4aj2",
    "device_name": "127.77.0.2",
    "ignored": false,
    "path": [],
    "told_by": null,
    "lab_id": null,
    "found_at": 1798169337280,
    "evidence": [
      {
        "field": "alive",
        "source": "tcp/38873",
        "detail": "accepted a TCP connection on port 38873"
      },
      {
        "field": "open_ports",
        "source": "tcp/38873",
        "detail": "port 38873 is open and said `SSH-2.0-Nocturne_0.1.0`"
      },
      {
        "field": "device_id",
        "source": "inventory",
        "detail": "`127.77.0.2` is in the inventory at this address"
      },
      {
        "field": "suggested.name",
        "source": "address",
        "detail": "nothing named it, so the address is the name"
      },
      {
        "field": "suggested.transport",
        "source": "default",
        "detail": "neither port 22 nor port 23 was tried, so Nocturne would only monitor it"
      }
    ]
  }
};

/** The `discovery.finished` payload of the same sweep. */
export const FINISHED_EVENT: DiscoveryFinishedEvent = {
  "scan_id": "gemxihcfywyjqdm2",
  "summary": {
    "scan_id": "gemxihcfywyjqdm2",
    "state": "finished",
    "probed": 6,
    "planned": 6,
    "found": 3,
    "identified": 0,
    "new": 1,
    "probes_sent": 18
  }
};

/** The same event for a scan whose job failed (test harness). */
export const FAILED_EVENT: DiscoveryFinishedEvent = {
  "scan_id": "c32mict7kld36w5b",
  "summary": {
    "scan_id": "c32mict7kld36w5b",
    "state": "failed",
    "error": "the database could not be written: disk I/O error",
    "probed": 1,
    "found": 2,
    "identified": 0,
    "new": 2,
    "probes_sent": 7
  }
};

/**
 * A `discovery.progress` payload of a sweep of 510 addresses that all answered, once 200 of them
 * had been announced.
 */
export const PROGRESS_EVENT: DiscoveryProgressEvent = {
  "scan_id": "oi5o5criicwefid7",
  "probed": 233,
  "found": 219,
  "streaming": false
};

/** What `discovery.scan` returned for the console sweep. */
export const STARTED: StartedScan = {
  "job_id": "36ttmmwfhcxrcuge",
  "scan_id": "knprop6dn6vtca5n"
};

/** `discovery.add` of one new find and one on the ignore list. */
export const ADD_RESULT: AddResult = {
  "created": [
    "pi54grptqifj4aj2"
  ],
  "skipped": [
    {
      "address": "127.77.0.3",
      "reason": "on the ignore list"
    }
  ]
};

/** The `discovery.added` payload of that add. */
export const ADDED_EVENT: DiscoveryAddedEvent = {
  "scan_id": "knprop6dn6vtca5n",
  "device_ids": [
    "pi54grptqifj4aj2"
  ]
};

/** `discovery.ignore` of one address. */
export const IGNORE_RESULT: IgnoreResult = {
  "ignored": [
    "127.77.0.4"
  ]
};

/** The `discovery.ignored_changed` payload of that. */
export const IGNORED_EVENT: DiscoveryIgnoredChangedEvent = {
  "ignored": [
    "127.77.0.4"
  ]
};

/** `discovery.unignore` of one address. */
export const UNIGNORE_RESULT: UnignoreResult = {
  "unignored": [
    "127.77.0.3"
  ]
};

/** The `discovery.ignored_changed` payload of that. */
export const UNIGNORED_EVENT: DiscoveryIgnoredChangedEvent = {
  "unignored": [
    "127.77.0.3"
  ]
};

/** `discovery.scan_delete` of one scan. */
export const DELETE_RESULT: ScanDeleteResult = {
  "deleted": 1
};

/** The `discovery.scans_changed` payload of that. */
export const DELETED_EVENT: DiscoveryScansChangedEvent = {
  "deleted": 1
};
