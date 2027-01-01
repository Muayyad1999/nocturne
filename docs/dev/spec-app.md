# The core: devices (`nocturne-app`)

What the inventory keeps about a device, what is refused, what a test of it
asks, and the form all of this is typed into. The rest of the core is described
where it is used: how feature crates build on it in `features/README.md`, what
is polled and when in `features/monitor.md`, the SNMP client in
`spec-snmp.md`, what the screens look like in `spec-ui-pages.md`.

Sections marked **contract** are fixed: screens, the assistant and other
features are written against them.

The network this has to serve first is an ordinary one: a few routers and
switches with a command line, and many small PoE switches. One or two of those
can be managed, by SNMP and a web page, and have no command line at all; the
others cannot be managed and have no address. A device of the second kind is
worth having only when it can be *given the login it is asked with*; one of the
third kind can be on the list, without an address, and is never asked anything.

## Words

* **The login of the command line** — `credential_id`: what Nocturne logs in
  with.
* **The SNMP login** — `monitor.snmp_credential_id`: a login of its own to ask
  the device with over SNMP. A login *holds something to ask with* when it has a
  community (versions 1 and 2c) or a version 3 user. One login can be both.
* **Only monitored** — `transport: "none"`, *Monitor only* on the screen:
  Nocturne never logs in to it. It is pinged and read over SNMP.
* **Without an address** — only monitored, and `address` is empty: a switch
  without management, a camera behind its recorder. Nobody can be asked, so it is
  on the list and not watched.
* **Simulated** — a device of a lab (`lab` is set). It has no SNMP agent and is
  read through its command line. Its address, if it has one, belongs to somebody
  else on the real network, so a test sends nothing there and neither the form
  nor a bulk edit switches SNMP on for it.

## What a device is monitored with (contract)

```
monitor: {
  enabled: bool,                    // default true
  icmp: bool,                       // default true
  snmp: bool,                       // default false
  snmp_credential_id: string|null,  // null: the login of the command line
  snmp_port: 1..65535|null,         // null: 161
  interval_s: 5..86400              // default 60, for the ping and SNMP alike
}
```

`devices.create` and `devices.update` take the block whole: what is left out of
it gets its default, so a screen sends back what it read. `""` for the login and
`0` for the port mean "none of its own" and are kept as `null`. An interval
outside its limits is brought to the nearer one.

* **Which login is used**: the SNMP login, or else the one of the command line.
  Monitoring, SNMP checks and `devices.test` all go by this rule.
* **A login that is being chosen has to be able to do it.** One that does not
  exist, or holds neither a community nor a version 3 user, is refused. It is
  not checked again while it stays chosen: a login that lost its community must
  not keep anybody from giving the device another name.
* **SNMP switched on with nothing to ask with is kept, and never silently.** The
  engine takes it, because devices arrive from imports, from discovery and from
  labs before their login does. Everything that shows such a device says it: the
  form (which does not let anybody *make* it so), the bulk edit, the test, the
  device's page, and Monitoring's "SNMP cannot be read".

* **Without an address nothing is watched.** Only a device that is only monitored
  and a simulated one may have none; every other connection is refused without it,
  at `address`. `enabled` of a device that is only monitored is stored as `false`
  for as long as its address is empty, whoever switches it on, a bulk edit
  included. Giving it an address does not switch it on again: the form offers that.

### Refusals

A refusal about one parameter is `invalid` and carries
`details: {"field": "<parameter>"}`, so that a form says it at the field:
`name`, `address`, `port`, `credential_id`, `jump_device_id` and
`monitor.snmp_credential_id` for `devices.create` and `devices.update`;
`snmp_credential_id`, `snmp_port` and `interval_s` for `devices.bulk_update`
(which passes on the first list for a device that cannot take the edit). A name
that is taken is `conflict`.

## `devices.bulk_update` (contract)

`{ids, …patch}` → `{count, without_snmp}`. Only what is in the patch is changed.

| Field | |
|---|---|
| `site`, `role`, `profile`, `credential_id` | text; empty clears it |
| `protected`, `monitor_enabled` | true or false |
| `monitor_snmp` | true or false |
| `snmp_credential_id` | a login that holds something to ask with; `""` for the one each device logs in with |
| `snmp_port` | 1 to 65535; `0` for the usual one, 161 |
| `interval_s` | 5 to 86400 seconds; anything else is refused, not brought nearer: a mistake made for forty devices at once should be seen |
| `add_tags`, `remove_tags` | lists |

* **Each of them once.** An id that is named twice is one device, in `count` and
  in the audit entry.
* **All of them or none.** The whole edit is worked out and checked for every
  device before the first is stored, and they are stored together. One audit entry and one `devices.changed`
  name all of them.
* **Simulated devices keep their SNMP settings.** What the patch says of SNMP
  (`monitor_snmp`, `snmp_credential_id`, `snmp_port`) is for the others;
  `without_snmp` says how many were passed over in this, and is `0` when the
  patch says nothing of SNMP. They take everything else in it.

## `devices.test` (contract)

`{id}` → what came of trying everything that is switched on for the device. A
test that fails is a call that succeeds. Nothing is changed on the device.

```
{
  ok, failed_at, error, elapsed_ms,
  info, hostname, profile, profile_detected, detection, warnings: [..],
  snmp: {
    ok: bool,
    sys_name: string|null,        // what it calls itself, on one line; null when it has no name
    sys_descr: string|null,       // how it describes itself
    detection: Detection|null,    // the device type that description belongs to
    warnings: [string],           // what to know although it answered
    error: {code, message, details?}|null,
    elapsed_ms: number
  } | null                        // null: not switched on, or simulated
}
```

| Device | `ok` and the first two lines are about | `failed_at` |
|---|---|---|
| with a command line | logging in, whatever SNMP says | `connect`, `login` |
| only monitored, SNMP on | what SNMP came to: it is the whole test | `snmp` |
| without an address | nothing: `error` is `invalid` at `address`, `snmp` is null | null |
| only monitored, SNMP off | nothing: `ok` is false, `error` says that there is nothing to test, `snmp` is null | null |

The login and SNMP are tried side by side. A password that is wrong says nothing
about the counters, and the other way round, so neither hides the other.

**What is asked.** One GET for `sysName`, `sysDescr` and `sysObjectID`, then one
GETNEXT for the first row of the interface table. A table is never walked: the
question has to be cheap for the smallest switch there is. The device is asked
exactly the way monitoring asks it (its login, its port, an IP address and never
a host name, because monitoring looks none up, and straight to it, through no
jump host): a test that reached it some other way would promise readings that
never come.

**What is said.**

| `error.code` | What happened |
|---|---|
| `timeout` | Silence. An agent never says that a community is wrong, so this is never called a wrong community: SNMP may be off there, it may expect another one, or something on the way drops the question. Of a question in version 2c it says that an old agent may know version 1 only, which it meets with the same silence. Of a device behind a jump host it adds that SNMP does not go through one |
| `unauthorized`, `details.field` is `monitor.snmp_credential_id` | It answered and refuses the login. Only version 3 does that. A wrong privacy passphrase is among it, although net-snmp's agent says nothing to one: the client asks without privacy to find out |
| `unauthorized`, `details.reason` is `vault_locked` | The vault is locked, and what to ask with is in it. Nothing was asked, and nobody may call it a refusal by the device |
| `unavailable` | The question could not be sent, or the answer was something else than an answer to it |
| `invalid` | It cannot be asked as it is set up; `details.field` is `monitor.snmp_credential_id` or `address` |

An answer without ports is a warning, not a success to be proud of: the community
many switches are delivered with may read their name and nothing else, and
monitoring would find nothing to read.

A device that is only monitored and has no device type keeps the one its
description was recognised as (`state.detected_profile`), the way a login keeps
what it finds out. For a device with a command line the login decides; SNMP does
not answer for it.

Neither the community nor a passphrase is in the answer, in an error, in a log
line or in the audit trail; an error names the login.

*To be joined up:* `connect/try_snmp.rs` opens a client of its own for the test.
When the core has one shared by everything that reads a device over SNMP
(`nocturne_app::snmp`), the test asks through that.

## The form (`ui/src/pages/devices/DeviceDrawer.tsx`)

One form for adding and editing, for every kind of device. Under the switch
*Interface counters and health over SNMP*:

| Field | At first | |
|---|---|---|
| *SNMP login* | "The same as above" when the login of the command line holds something to ask with; otherwise nothing, and it is asked for | the logins that hold a community or a version 3 user, by name, with the version; *New SNMP login…*; *Change "…"…* |
| *SNMP port* | 161 | not called "Port": the form of a device with a command line has one of those already |
| *Ask every* | 60 s | shown with the ping as well: it is one interval for both |

* **What follows is said at the top**, before anything is saved: "Nocturne
  connects to it as soon as it is saved, and nothing is changed on it", or for a
  device that is only monitored that it is watched from then on and never logged
  in to, or with neither the ping nor SNMP that nothing will be known about it,
  or with monitoring off that it is read only when somebody asks. Other pages
  that lead to the form say the same.
* **A login is made where it is needed.** *New SNMP login…* opens a box in place:
  version, name, and the community, or the user with two passphrases and their
  methods. It is kept in the vault like any other login. When there is none that
  could be chosen, switching SNMP on opens the box by itself. Its name is filled
  in ("SNMP"), because one community usually opens every switch of a building.
  Enter keeps it; Escape leaves the box and not the form.
* **A login nobody uses in the end is asked about.** When the form is closed and a
  login that was made in it is used neither by this device nor by any other, it
  would stay in the vault where nobody knows what it is for: "Keep the login
  “SNMP”?", with *Take out of the vault* and *Keep it*. Escape keeps it. A login
  that was there before, or was only changed here, is never asked about.
* **A locked vault is no dead end.** When a login cannot be kept because of it, the
  box says so with *Unlock the vault…* beside it, and what was typed stays.
* **What was typed is not lost.** Saving the device keeps a login that was typed
  and not saved yet, first; so does a test, or the old login would answer for the
  new one.
* **SNMP on with nothing to ask with is stopped**, at the field, and only when
  saving would make it so: a device that already was that way can still be given
  another site, and is told about.
* **Somebody who knows an address and a web page** is told under *Connection* that
  *Monitor only* is the choice for it; after that an address is all the form needs.
* **An address that is in the inventory already** is said where it is typed, with
  the name of that device and the way to it, and is not refused: two sites behind
  jump hosts may use the same addresses.
* **Nothing out of sight keeps a device from being saved.** What is wrong in a
  field that is not there or is switched off is held against nobody, and the
  setting that is stored stays. A refusal by the engine about such a field is
  said at the end of the form.
* **A poll does not undo typing.** Devices are read again every few seconds. The
  form takes what changed in the fields nobody has touched and leaves the others.
* **A way SNMP does not take** is said beside the login: it is not sent to a host
  name, and not through the jump host the login goes through.
* **A device that is only monitored** has no field for a port, a login of a
  command line or a jump host, and its test is the test of SNMP. A device that
  loses its command line here loses them with it; if SNMP was asked with that
  login, it is kept as the SNMP login. A device that was only monitored already
  keeps the ones it has, because somebody gave them to it on purpose (a camera's
  login and port are kept there): the form says "The login “Cameras” is kept with
  it", and *Take it off* does that.
* **A simulated device** can have SNMP switched off and not on.
* **A name of any length stays inside.** The names of devices and logins, and
  what a device calls itself, need not have a place to break at. They wrap where
  they are read, and are cut on a button, which is still called by the whole name.

**Check it works** asks what is switched on, and its button says what that is:

| Switched on | Button | |
|---|---|---|
| a command line, with or without SNMP | *Test connection* | a box for the login, one for SNMP when it was asked |
| only monitored, SNMP | *Test SNMP* | "SNMP answers: it calls itself AS1", how it describes itself, how long it took |
| only monitored, the ping | *Ping it* | `probe.ping` of the address as it is typed, three times, one line |
| nothing | none | what to switch on |

A test works on a stored device. When something was changed, or a login is being
typed, the button says that it saves first (*Save and test SNMP*).

A device that answered is worth more than "ok". When its description is one a
device type knows, that type is offered, beside the one that was chosen when that is
another; when it is listed under its address, the name it gives itself is. When
the login found one kind of device and the description is that of another, both
are named and nothing is offered: which of them is right is not known here. After silence there is *Ping it*, which tells a switch
that is off from a community that is wrong. What is not the device's doing is put
right from the answer: a refused host key leads to its question, and a locked
vault has *Unlock the vault…*, once, also when the login and SNMP both wait for
it (`spec-way-back-in.md`). Where nothing was sent because of how the device is set
up here or of Nocturne itself (no login, a camera, a jump host without a login, a lab
that is gone: `unauthorized`, `invalid`, `not_found`, `unavailable` or `internal` at
`connect`), it says that the device was not tried, and not that the address may be
wrong. That *Monitor only* is the choice for a device with only a web page is said
when it is this device's own login that is missing. Every answer stands below the end of
a long form, so it is brought into sight whole once it has arrived, and in one
step for somebody who asked the system for less motion.

**A switch with no address** is added with *Monitor only*, a name, and the address
left empty; any other connection still asks for the address. The form then says at
its top that nothing is asked of it, that it is on the list and not watched, and
*Monitor this device* is off and cannot be switched on. "What if it has no
address?", where the address is asked for, says this beforehand, and that the port
of the managed switch it hangs on, drawn on the map, is what can be watched. How to
tell one from the other stands there too, by the CONSOLE socket, the SYS light and,
for ONV, the M in the model name. When such a device is given an address later, the
form offers *Watch it from now on*. Its page says "None: it has no address to ask",
and a bulk edit that switches monitoring on names the devices that stay unwatched.

`/devices/<id>?edit=monitoring` opens the form of a device at how it is
monitored: with the focus on the SNMP login, and when that is missing the reason
beside it, or on the first switch when SNMP or all of the monitoring is off. It
is where a message that a device cannot be read over SNMP, or that nothing is
switched on for it, leads: from the device's own page, and from the strip above
Monitoring, which has one line, and one link, for each such device. Closing the form
takes the parameter out of the address. While Nocturne asks for the master
password the form lies under the question, and has the focus after it.

**Bulk edit** sets the same four (SNMP, its login with *New…*, its port, *Ask
every*), says in one sentence what it is about to do, and names the devices that
would be switched on with nothing to ask them with.

## Tests

Engine, through `App::rpc`: `connect/try_snmp/tests.rs` (every row of the tables
above against an agent in process, and net-snmp's `snmpd` in versions 1, 2c and 3
where it is installed) and `inventory.rs`
(`bulk_update_sets_how_devices_are_monitored`,
`a_bulk_edit_that_cannot_be_written_to_the_end_is_not_half_done`,
`a_bulk_edit_one_device_cannot_take_changes_none_of_them`,
`editing_a_device_keeps_its_snmp_login`,
`what_cannot_be_monitored_with_is_refused_by_the_name_of_its_field`).
Interface: `ui/src/pages/devices/*.test.ts(x)`, and `ui/tests/device-login.spec.ts`
from the form to the counters, against switches that answer real SNMP.

## Not here yet

* Testing a device before it is stored, and naming the stage a login failed at.
* The four settings as columns of an import, and refusing a field of
  `devices.bulk_update` that does not exist.
* SNMP to a device that is known by a host name. Monitoring sends it to an
  address only, so the test and the form say that instead of trying.
* Monitoring asks a simulated device that has SNMP switched on all the same
  (`plan` in `nocturne-monitor/src/poll.rs`).
