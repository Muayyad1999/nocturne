# Device profiles: teaching Nocturne a new kind of device

Nocturne talks to a device through a **profile**: one YAML file that says what
the prompt looks like, how to turn paging off, which commands are safe, and
how to turn what the device prints into the data the rest of Nocturne works
with. Adding a device type means writing one of these files. No code, no
rebuild, no restart of anything but the session you are in.

This guide is for the engineer who knows the device, not for a Rust
developer. If you can read a `show` command's output and write a regular
expression, you can write a profile.

Contents:

1. [What you get out of a profile](#what-you-get-out-of-a-profile)
2. [Where profiles live](#where-profiles-live)
3. [A profile, built up in steps](#a-profile-built-up-in-steps)
4. [The file, field by field](#the-file-field-by-field)
5. [Parsers](#parsers)
6. [Expressions](#expressions)
7. [`extends`: sharing what is the same](#extends-sharing-what-is-the-same)
8. [Testing a profile](#testing-a-profile)
9. [Maturity: how far to trust a profile](#maturity-how-far-to-trust-a-profile)
10. [Checklist for a new profile](#checklist-for-a-new-profile)
11. [Cameras and recorders: a make is a file](#cameras-and-recorders-a-make-is-a-file)

---

## What you get out of a profile

| What the profile says | What Nocturne can then do |
|---|---|
| `detect` | Recognise the device from SNMP, its SSH banner or one probe command |
| `cli` | Log in, keep its place in the output, drive the pager, notice a refused command |
| `config` | Fetch the configuration, diff two fetches, apply lines, save, arm a dead-man switch |
| `policy` | Tell a read from a change, or from a command that interrupts service, before anything is sent — the AI and the automation never get past this |
| `collect` | Fill the common model: interfaces, neighbours, VLANs, MAC table, ARP, routes, health, inventory, per-class QoS statistics, radios and their peers |
| `radio` | Read radios that sit in menus a device may or may not have, and ask each radio for what its listing does not say |
| `snmp` | Read CPU, memory and temperature without a login |

A camera or a recorder has no command line, and its file has other blocks:
see [the last chapter](#cameras-and-recorders-a-make-is-a-file).

Everything is optional. A profile with nothing but a prompt and a read-only
list already gives you a usable terminal with a safety net; you can add the
collectors later.

Two rules run through the whole format:

* **Nothing is invented.** A command that fails is reported as failed. A field
  the device does not print is left empty, never filled with a guess.
* **Default deny.** A command is a change unless `policy.read_only` recognises
  it, and a command on `policy.disruptive` or `policy.dangerous` is never
  read-only, whatever `read_only` says. Collectors may only run commands that
  come out read-only, and a profile that breaks that rule is rejected when it
  is loaded, not when it is run.

## Where profiles live

* The **built-in pack** ships inside Nocturne: `generic`, `cisco_ios`,
  `mikrotik_routeros`, `linux` and the abstract base `_cli_ios_like`.
* **Your profiles** are kept by Nocturne itself, not in a directory you have
  to find: paste the YAML into the profile editor (or hand it to the
  assistant and let it draft one). Nocturne checks it, tells you about every
  problem at once, and only then saves it.
* A profile of yours with the **same id as a built-in replaces it**. Delete
  yours and the built-in comes back. That is the supported way to fix a
  built-in for your network without waiting for a release.
* Ids use lower-case letters, digits and underscores (`arista_eos`). An id
  starting with `_` is an abstract base: it cannot be chosen for a device, it
  only exists to be extended.

## A profile, built up in steps

We will write a profile for **Arista EOS** from nothing. Each step below is a
complete, loadable profile — paste any of them into Nocturne and it will
work, as far as it goes.

### Step 1 — the smallest thing that works

A prompt, and the commands you promise are read-only.

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
cli:
  # `sw1>` and `sw1#`, and nothing else on the line.
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})[>#]\s?$'
policy:
  read_only:
    - '^show\s+\S'
    - '^ping\s+\S'
```

That is enough to open a terminal, follow the prompt and stop the AI from
sending anything that is not a `show`. The `(?P<host>…)` group matters: it is
how the driver tells *your* device's prompt from a line of output that happens
to end in `#`.

### Step 2 — the modes the CLI has

EOS, like IOS, has an unprivileged mode, a privileged mode and a
configuration mode. Say how each prompt looks and how to get in.

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
cli:
  # The hostname, then an optional (config…) part: `sw1(config-if-Et1)#`.
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})(?:\([\w.\-:+/]{1,40}\))?[>#]\s?$'
  user_prompt: '>\s?$'
  config_prompt: '\([^()\s]+\)#\s?$'
  enable:
    command: enable
    password_prompt: '(?i)password:\s*$'
  login:
    username_prompt: '(?i)(?:user ?name|login):\s*$'
    password_prompt: '(?i)password:\s*$'
    failure: '(?i)(?:login incorrect|authentication failed)'
config:
  syntax: ios
  enter: [configure terminal]
  exit: [end]
  save: [write memory]
  running: show running-config
policy:
  read_only:
    - '^show\s+\S'
    - '^ping\s+\S'
```

Try the prompt patterns against prompts you have really seen, including the
awkward ones: an FQDN hostname with dots, a hostname with a dash, a
`(config-if-range)#`, the standby supervisor's `-stby` suffix. Then try them
against ordinary output — a profile whose prompt pattern matches a line of a
`show running-config` will cut every command short.

### Step 3 — paging, and the pager when paging will not go away

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
cli:
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})(?:\([\w.\-:+/]{1,40}\))?[>#]\s?$'
  # Sent once, right after login.
  init:
    - terminal length 0
    - terminal width 32767
  # Met only when `terminal length 0` was refused — by an authorisation
  # server, or on a console line. Space asks for the next page.
  pager:
    pattern: '^\s*--\s?More\s?--'
    key: ' '
policy:
  read_only:
    - '^show\s+\S'
    - '^terminal (length|width)\b'
```

`init` commands run once per session. Keep them to paging and terminal width:
they run before anything is classified, so they must be commands you would be
happy for the AI to run on every login.

### Step 4 — how the device says "no"

Nocturne has to know a refused command from a successful one, or it will
happily report an empty interface list as the truth.

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
cli:
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})(?:\([\w.\-:+/]{1,40}\))?[>#]\s?$'
  errors:
    - '^% Invalid input'
    - '^% Incomplete command'
    - '^% Ambiguous command'
    - '^% Authorization denied'
    - '^% (?:Interface|VLAN) does not exist'
policy:
  read_only: ['^show\s+\S']
```

Test these from both sides: output that **must** be caught, and output that
must **not**. `% Access VLAN does not exist. Creating vlan 30` is not a
failure, it is the device telling you what it just did.

### Step 5 — facts

Now the data. Each kind lists steps; each step runs one command, parses it
and maps the parsed fields onto the model.

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
ntc_platform: arista_eos
cli:
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})(?:\([\w.\-:+/]{1,40}\))?[>#]\s?$'
policy:
  read_only: ['^show\s+\S']
collect:
  facts:
    - command: show version
      # The bundled ntc-templates template for this platform and command.
      parser: {ntc: auto}
      map:
        model: MODEL
        serial: SERIAL_NUMBER
        os_version: IMAGE
        # "1 hour and 5 minutes" → 3900
        uptime_s: UPTIME | duration
        os: "'EOS'"
        vendor: "'Arista'"
        extra.system_mac: SYS_MAC | mac
    # The hostname is not in `show version` on this platform.
    - command: show hostname
      parser: {regex: '^Hostname:\s+(?P<hostname>\S+)'}
      map:
        hostname: hostname
```

`facts` is one row, so the steps are merged into it: the first step that
fills a field wins, and a step that could add nothing is skipped. A field
whose expression comes out empty is left out — not set to `""`.

### Step 6 — interfaces, and enriching them

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: Arista EOS switches.
ntc_platform: arista_eos
cli:
  prompt: '^(?P<host>[A-Za-z0-9][\w.\-]{0,62})(?:\([\w.\-:+/]{1,40}\))?[>#]\s?$'
policy:
  read_only: ['^show\s+\S']
collect:
  interfaces:
    - command: show interfaces
      parser: {ntc: auto}
      map:
        name: INTERFACE
        description: DESCRIPTION
        # "Ethernet3 is administratively down, line protocol is down"
        admin_up: "not LINK_STATUS is startingwith('administratively')"
        oper_up: "PROTOCOL_STATUS is startingwith('up')"
        mtu: MTU
        mac: MAC_ADDRESS | mac
        kind: HARDWARE_TYPE
        ipv4: "[IP_ADDRESS] if IP_ADDRESS else []"
  vlans:
    - command: show vlan
      parser: {ntc: auto}
      map:
        id: VLAN_ID
        name: VLAN_NAME
        status: STATUS
        interfaces: INTERFACES
```

A second step for a kind can either **add rows** or **enrich the rows the
first step made**. `merge_on: name` makes it an enrichment: each of its rows
is merged into the row whose `name` matches (interface names are compared
the way the device would, so `Et1` finds `Ethernet1`), fields that are
already filled are kept, and a row that matches nothing is dropped.
`optional: true` says the step may fail — an older release without the
command, a router without `show interfaces switchport` — without failing the
kind.

### Step 7 — the finished profile

The real thing inherits the IOS-style behaviour from `_cli_ios_like` instead
of repeating it, and adds detection so a new device identifies itself.

```yaml
# profile
id: arista_eos
name: Arista EOS
vendor: Arista
os: EOS
description: >-
  Arista EOS switches (7000 series, CCS, vEOS). Prompts, enable, configuration
  mode and the command policy come from the IOS-style base.
extends: _cli_ios_like
ntc_platform: arista_eos
maturity: experimental
detect:
  sysdescr: ['Arista Networks EOS']
  sysobjectid: ['1.3.6.1.4.1.30065.']
  probes:
    - command: show version
      matches: '(?m)^Arista\s+\S'
  priority: 55
cli:
  init:
    - terminal length 0
    - terminal width 32767
config:
  running: show running-config
  ignore:
    - '^! Command: show running-config'
    - '^! device: .* running '
    - '^! boot system flash:'
collect:
  facts:
    - command: show version
      parser: {ntc: auto}
      map:
        model: MODEL
        serial: SERIAL_NUMBER
        os_version: IMAGE
        uptime_s: UPTIME | duration
        os: "'EOS'"
        vendor: "'Arista'"
    - command: show hostname
      parser: {regex: '^Hostname:\s+(?P<hostname>\S+)'}
      map: {hostname: hostname}
  interfaces:
    - command: show interfaces
      parser: {ntc: auto}
      map:
        name: INTERFACE
        description: DESCRIPTION
        admin_up: "not LINK_STATUS is startingwith('administratively')"
        oper_up: "PROTOCOL_STATUS is startingwith('up')"
        mtu: MTU
        mac: MAC_ADDRESS | mac
        kind: HARDWARE_TYPE
        ipv4: "[IP_ADDRESS] if IP_ADDRESS else []"
  vlans:
    - command: show vlan
      parser: {ntc: auto}
      map:
        id: VLAN_ID
        name: VLAN_NAME
        status: STATUS
        interfaces: INTERFACES
snmp:
  # hrProcessorLoad: one row per core, each the percentage of the last minute
  # that core was not idle; the rows are averaged. (What one published
  # recording of an EOS 4.15 agent serves. The built-in arista_eos profile leaves it out
  # until it has been read from a switch, and leaves memory out because the
  # only pairs that agent serves count the page cache as used.)
  cpu: [1.3.6.1.2.1.25.3.3.1.2]
```

## The file, field by field

### Top level

| Key | Meaning |
|---|---|
| `id` | Unique key: lower-case letters, digits, `_`. A leading `_` means abstract. |
| `name`, `vendor`, `os`, `description` | What the UI shows. `os` is also the operating-system family in `facts`. |
| `extends` | Id of the profile to inherit from. |
| `ntc_platform` | Platform name in the ntc-templates index, for `parser: {ntc: auto}`. |
| `maturity` | `verified`, `community` or `experimental`. Never inherited. |
| `unverified` | Kinds this profile collects with a parser that has not yet met output recorded from a real device, e.g. `[qos]`. See [Maturity](#maturity-how-far-to-trust-a-profile). Each must be a kind the profile has `collect` steps for. |
| `interface_names` | `cisco` (default: `Gi1/0/1` is expanded to `GigabitEthernet1/0/1` everywhere, so data from different commands joins up) or `verbatim` (names are kept exactly as printed — right for RouterOS, Linux, Junos). |

### `detect`

| Key | Meaning |
|---|---|
| `banner` | Patterns for the SSH identification string, the pre-login banner and the login screen. |
| `sysdescr` | Patterns for SNMP `sysDescr`. |
| `sysobjectid` | `sysObjectID` prefixes, e.g. `1.3.6.1.4.1.30065.`. |
| `probes` | `command` + `matches`: a command to try on an unidentified device and the pattern its answer must match. Probe commands must be read-only under this profile's own policy and under that of `generic`: they are typed into a device of which nobody knows yet what it is. |
| `priority` | Higher wins when several profiles match. The built-ins use 60 for a vendor CLI, 20 for Linux, -100 for `generic`. |

Detection runs cheapest first: SNMP, then the banner, then — only if those
say nothing — a login with the `generic` profile and the probe commands, in
priority order, each distinct command once. A probe the device rejects is not
a failure: what a device says when it does not understand a command often
identifies it just as well. If nothing matches, the session stays on
`generic`, which is still a usable terminal.

What a probe found is remembered with what the device showed by itself: how
its SSH server names itself, what its login screen looks like and the name in
its prompt. When one of them is another at the next login, nothing of the
remembered type is sent and the device is asked again. The same happens when its
address, port, transport, jump host or lab node is changed, and when a later
answer matches the probe of another type and none of its own; that session ends
with the reason. A login screen alone is enough for one session and is never
remembered: it is a text that somebody typed.

### `cli`

| Key | Meaning |
|---|---|
| `prompt` | Matches a whole prompt line. A `(?P<host>…)` group pins it to this device's hostname. |
| `user_prompt`, `config_prompt` | Which prompts mean unprivileged and configuration mode. |
| `enable` | `command` and `password_prompt`, where the platform has a privileged mode. |
| `login` | `username_prompt`, `password_prompt`, `failure`, and `username_suffix` — appended to the user name when the driver authenticates (RouterOS's `+ct511w4098h`, which turns colour, terminal detection and paging off). |
| `init` | Commands sent once after login. |
| `pager` | `pattern` of the "more" prompt and the `key` that continues (` `, the next page, on most). |
| `newline` | What Enter is. `"\n"` by default, `"\r"` on RouterOS. Over Telnet a `"\n"` goes out as `"\r\n"`, the only line end the standard knows. |
| `exit` | How to log out politely. |
| `ping` | The command that has the device ping `{address}`, in a form that **ends by itself**: `/ping {address} count={count}` on RouterOS, where a bare one never stops. `{count}` is the number of packets and may be left out. The toolbox, the assistant and a change that expects a ping to answer all use it. Left out, the command of the platform's family is taken (`repeat 5` on IOS and EOS, `count 5` on NX-OS and IOS-XR, `-c 5` on VRP, Comware and Linux), and where there is no such family the bare `ping {address}`, if the policy lets that through. A type whose ping is no read by its own policy does not load. |
| `errors` | Output patterns that mean the command was refused. |
| `answers` | `prompt`/`answer` pairs for questions the device asks on its own (`[confirm]`, a licence question). |
| `unsolicited` | Lines the device prints by itself — console log messages. A prompt followed only by these still counts as the prompt. |
| `timeout_s` | Seconds of silence before a command is called hung. |
| `longest_s` | Seconds one command may take in all, however much it prints meanwhile. 900 by default. |
| `most_mb` | Megabytes one command may print. 32 by default. |
| `typing` | How the console reads what is typed to it; see [Typing](#typing-what-the-console-takes-as-text). Leave it out and the strictest reading holds. |

A command that reaches one of the three limits is interrupted with Ctrl+C and
its session is closed. Nothing is typed into it any more, because what was
running may have been a pager or a question, and the next command would be its
answer. Whoever wants to go on opens a new session.

**What a type sends by itself is judged when it is loaded**, since nobody sees
it before it is sent. Each line of `init`, `exit`, `enable.command` and of
`config.enter`, `exit`, `commit`, `abort`, `save` and `guard` has to be one of
the commands that place is for (they are listed in `profile_lines.yaml` of
`nocturne-drivers`) or a read under the type's own policy. `config.running` and
`config.startup` have to be reads. An answer (`answers`) and the key of the pager
are typed at whatever looks like the question, so none may hold a line break or be
a command on `dangerous` or `disruptive`. Anything else is an error that names the
line, and the type is not used.

#### Typing: what the console takes as text

To a console's line editor some characters are keys and not text. Ctrl+U takes
the line back, a tab completes the word before it, `?` is answered with help,
and a console that reads seven bits of a byte takes the letter `ي` for `Y` and
Enter. So every command is looked at before it is typed: it is typed whole, or
nothing is sent and the refusal says which letter it was and what it would
have done.

Some things are refused on every platform, whatever the profile says: control
characters, tabs (in a change a tab between words becomes a blank before the
plan is made), characters nobody can see, and a line break, except inside a
`banner` in configuration mode on `syntax: ios`, of a kind the profile names.
The rest is the platform's:

| Key | Default | Meaning |
|---|---|---|
| `characters` | `ascii` | `ascii`: only plain Latin letters, digits and signs are typed. `utf8`: letters of every script are. Say `utf8` only for a console you have seen take them on the command line, not merely show them. |
| `help_key` | `'?'` | The key that is answered with help at once. `null` where there is none (a shell). |
| `help_as` | `null` | What to type to have the help key taken as a letter: `"\x16?"` (Ctrl+V, then `?`), or an escape of the platform's quoted strings that begins with a backslash, such as `'\3F'`, which is then used only between double quotation marks. `null`: a line with the help key in it is refused. |
| `byte_escapes` | `false` | `true` where the console reads a backslash and two hexadecimal digits between double quotation marks as one byte. A letter it does not take is still refused, and the refusal offers it as its bytes (`م` is `\D9\85`). It also says what becomes of a letter that is typed all the same: it is left out without a word, as RouterOS does. |
| `separator` | `null` | The sign that ends a command in the middle of a line, such as `';'`: what stands after it would be run as the next command, in a description too. A line of a change with it in it is refused. |
| `evaluates` | `null` | The sign that is not text between double quotation marks either, such as RouterOS's `'$'` (`"$name"`, `"$[command]"`). It is refused there unless a backslash stands before it, and offered as `\$`. |
| `recalls` | `null` | The sign a shell puts an earlier command in the place of: `'!'` (`!reboot`, `!?reboot?`). It is refused in every line, quoted or not, except before a blank, before `=` and at the end. |
| `longest_line` | `253` | The longest line the console takes; what is typed beyond it would be lost, so a longer one is refused. |
| `banners` | `[]` | For `syntax: ios`: the kinds of `banner` (`[motd, login]`) whose text the console reads from one sign to the next, over several lines too. A banner of another kind is typed only when it is one line whose text ends on it. Name only what every release you use knows: on one that does not know the kind, the lines of its text are run as commands. |

What the built-in types say, and the page each value comes from, is in the
comments of the profiles themselves:

| | `characters` | `?` as text | `longest_line` |
|---|---|---|---|
| `cisco_ios` | `ascii` | Ctrl+V | 253 |
| `cisco_nxos`, `arista_eos` | `ascii` | Ctrl+V | 1024 |
| `cisco_xr`, `juniper_junos` | `ascii` | refused | 1024 |
| `hp_procurve`, `generic` | `ascii` | refused | 253 |
| `mikrotik_routeros` | `ascii`, others as `\D9\85` in quotation marks | `\3F`, in quotation marks | 4096 |
| `linux` | `ascii` | a letter like any other | 4095 |

`;` ends a command on `cisco_nxos`, and `$` between double quotation marks is
evaluated by `mikrotik_routeros`. `!` brings an earlier command back on `linux`.

Banners of several lines: `motd`, `login`, `exec` and `incoming` on `cisco_ios`
and `cisco_xr`, `motd` on `cisco_nxos` and `hp_procurve`, none on `arista_eos`,
whose console asks for the text and ends it at a line `EOF`; there a banner is
set by hand in the terminal.

253 is measured on IOS, 1024 is Cisco's own figure for IOS XR, and a RouterOS 6
and 7 have stored a line of 4096 letters whole. For NX-OS, EOS and Junos no
published limit was found, only longer lines that their makers have people type
(an SSH key): 1024 lets those through and is not a limit anybody has measured. A line that a console did cut
is found by the check of the configuration after the change. If yours takes
longer lines, say so in a profile of your own:

```yaml
# profile
id: my_junos
name: Junos, long lines
extends: juniper_junos
maturity: experimental
cli:
  typing:
    longest_line: 4000
```

A profile's own commands (`init`, `collect`, `save`, answers, the dead-man
switch) are held to the same rules when the profile is loaded, so a command
that could not be typed is a problem of the profile and not a surprise on the
first device.

### `config`

| Key | Meaning |
|---|---|
| `syntax` | `ios`, `vrp`, `set`, `routeros` or `flat`. Decides how the configuration is parsed into blocks and how a difference becomes commands. |
| `enter`, `exit` | Commands that enter and leave configuration mode. Empty means the platform has none, and lines are applied at the prompt. |
| `commit`, `abort` | For platforms with a candidate configuration. |
| `save` | Commands that persist the running configuration. Empty means there is no command for it; say why in a comment, so the next reader knows it is not an oversight. |
| `saves_itself` | `true` when the device writes every line away by itself as it accepts it (RouterOS), or when nothing takes effect before a commit that also saves it (Junos, IOS XR). A change then says so instead of leaving the reader to wonder whether a restart loses it. Counts only with an empty `save`. |
| `computed` | Whether commands Nocturne **works out** from two configurations may be sent to this platform: an intended configuration, a restore, a fix of drift, an undo, and the way back after a failure. `false` refuses all of them; lines a person typed still go through. Left out, it is allowed wherever `syntax` has a modelled grammar, and refused on `routeros`. Say `false` for every platform whose results were never compared with what a real device ends up with. |
| `computed_why` | The sentence a person reads when `computed` is `false`: that it cannot be done, and what they can do instead. Required with it. |
| `ordered` | Patterns for lines whose order among themselves means something (a firewall's rules). The same lines in another order are then a difference: no comparison calls the device in step with the configuration it was compared with. Where an entry takes several lines, put its name in a group (`^set firewall filter \S+ term (\S+)`): then the order of the names is compared and not that of the lines. Lines are otherwise compared as a set, because devices print things in an order of their own. |
| `running`, `startup` | Commands that print each configuration. Leave `running` empty for a platform that has no such thing. |
| `no_startup` | Patterns for what `startup` answers when nothing was ever saved. That is an answer, not a read that failed: a guard that reloads such a device would bring it back empty, so the change pipeline arms none on it. |
| `ignore` | Patterns for lines to drop from a fetched configuration. **This is what makes two fetches of an unchanged device compare equal**: timestamps, byte counts, "Last configuration change at …", RouterOS's dated export header, log lines a console printed into the listing. |
| `errors` | Patterns for a rejected configuration line, when they differ from `cli.errors`. |
| `answers` | Questions asked while configuring. |
| `guard` | The platform's dead-man switch: `name`, `arm` (with `{minutes}`), `disarm`, `effect`. `reload in 5` on IOS, `commit confirmed` on Junos. If the platform has none that can be armed by sending a command, leave it out and say why — do not invent one. |
| `apart` | Configuration the device keeps apart from the one `running` prints: the VLANs of an IOS switch, unless it is in VTP transparent mode. `what` names it in a sentence; `lines` are patterns for the first line of each of its sections (a running configuration that has one prints it after all); `moved_by` are patterns for other lines that decide whether it is printed; `fixed` are patterns for the sections every such device has and no configuration of it shows (VLAN 1), which no change may be about; `collect` is the collector that reads it, `always` lists expressions of which each is true for at least one of its rows (an answer without such a row is not the whole list, and never "it has none"), `when` which of its rows a configuration would speak of, and `write` the lines it would have for a row, each an expression that gives the line, or nothing. `shows` are patterns for the lines of a section that the rows say something about: a change to any other is refused, because nobody could tell whether it is there. Without `apart` the change pipeline takes the running configuration for all there is, and can neither check nor undo a change to what is not in it. |
| `secrets` | Extra patterns with a `(?P<secret>…)` group, so passwords and keys are redacted before anything is shown, logged or sent to the AI. Where a collection quotes what a command printed (the line no parser could place, a row that did not fit), no other patterns are asked: have one for every secret a listing can print, and begin it with the word the device prints in front. `^` and `$` are the ends of a line there. |

### `policy`

| Key | Meaning |
|---|---|
| `read_only` | Patterns for commands that only display things. Everything else is a change. Each begins with `^`, and none may match a command that changes something: a fixed list of those is tried when the type is loaded. |
| `change` | What looks like a read and is none, tested before `read_only`: `match`, and `says`, which is shown after the command, so that a person knows what to write instead. `unless` is a pattern for the commands that `match` too and are not meant. A command in `[ ]` is tried too. With `into` (for `shell: true`) it counts only where the output goes on, behind a `|`, into a command that matches. |
| `disruptive` | Patterns for commands that change no configuration but interrupt service while they run: a radio survey, which takes the radio off the air. |
| `dangerous` | Patterns for commands that can take the device, its configuration or its software away: `reload`, `erase`, `format`, `delete`, `write erase`, `/system reset-configuration`, a factory reset; and for what nothing afterwards can check or undo, such as `/tool fetch`. Where a console runs a command by its first letters, a pattern begins with the fewest that are enough. |
| `runs` | Patterns for what may stand in front of another command and runs it: `^do\s+`, `^sudo\s+`. What follows is tried on `dangerous` and `disruptive` too. |
| `line` | How this CLI takes a line apart: what a `|`, a `;`, a quotation mark or a bracket means. Below. |
| `shell` | `true` when the CLI is a POSIX shell. The shell's own rules then take the place of `line`. |

A line is a read only when Nocturne can take **all** of it apart the way the
device does, and every part is on a list: the command on `read_only`, what
follows each `|` on `line.filters`, what stands in square brackets on
`line.inside`. Anything else is a change. An unprotected `>` or `<` is never
part of a read, nor is a control character (a key press to the device: Ctrl+U
takes back what was typed before it, a tab completes a word), a character that is not ASCII, or a line of more than 1000 characters.
What passes here is still typed only where the console takes it as text
([Typing](#typing-what-the-console-takes-as-text)).

A profile that says nothing about `line` gets the strictest reading there is,
since an unknown device may be anything: each of
``; & < > ` $ ( ) [ ] { } !`` makes the line a change, between quotes as well.
After a `|` it may use these filters, by their full names: `begin`, `count`,
`display`, `except`, `exclude`, `find`, `grep`, `include`, `last`, `match`,
`no-more`, `section`. A search takes one text there. So say only what makes the
device *less* strict, and take it from the maker's documents or a device you
tried it on.

| `line` key | Meaning |
|---|---|
| `plain` | The characters that are only text on this CLI: `"()[]"` on IOS, where a search pattern needs them. |
| `separators` | Characters that end one command and start the next. Each command is judged by itself. |
| `quotes` | The quotation marks, each with the characters that act between two of them all the same: `{'"': '$`'}`. A mark that is not named protects nothing. |
| `escape` | Between two quotation marks, the character that makes the next one plain text: `\`. |
| `path` | The character between the menus of a path, which this CLI takes for a blank. With `/`, `/ip/address/print` is judged as `/ip address print`, on every list. |
| `menus` | The menus of a path, each with what is below it: `{ip: {"arp addr*ess": , firewall: filter nat}}`. Names that share what follows stand together, and a `*` stands after the letters that are enough. With them, the first word of a path that is no menu is the action, whatever follows: `/system identity set name print` is a `set`. A menu alone on a line is entered, and the lines after it are tried on `dangerous` and `disruptive` with the menu in front: `/user`, then `remove 0`. |
| `lead` | A pattern for the word that may stand before a read and changes nothing of it: `do` on IOS, `run` on Junos. What follows is judged as if it stood alone. |
| `inside` | Patterns for the commands that may stand in `[ ]` in a read. The command around them sees an allowed one as `[]`. |
| `scripts` | Patterns for what stands right before a text that the device keeps and runs later, such as `on-event=` of a scheduler. That text is tried on `dangerous` and `disruptive` like a command, so a reboot at night is as dangerous as one now. |
| `filters` | What may follow a `|`, by full name. Naming any replaces the ones above. `{}` means this CLI has none. |
| `short_filters` | `true` when a filter may be shortened as long as it means one: `| inc`. |

A filter is a pattern for everything that may follow its name (`''` for
nothing), or a mapping (`{}` takes any text):

| Filter key | Meaning |
|---|---|
| `takes` | That pattern. |
| `to_end` | `true` when the filter searches for all the rest of the line, so that a `|` without a blank before it means "or": `| include vlan|interface` on IOS. |
| `exact` | `true` for a program, which has no short form. |
| `does` | For a filter that does more than filter: what it does. It never stands in a read, and neither does a short form that could mean it. |

```yaml
# profile
id: example_line
name: Example (how a line is read)
description: A CLI with filters after a pipe, two commands on a line and quotation marks.
maturity: experimental
policy:
  read_only: ['^show\s+\S']
  change:
    - {match: '^show tech\b', says: 'writes an archive; `show tech brief` would be a read'}
  dangerous: ['^reload\b']
  runs: ['^do\s+']
  line:
    plain: '()[]{}!'
    separators: ';'
    quotes: {'"': '$`'}
    short_filters: true
    filters:
      include: {to_end: true}
      count: ''
      last: '\d+'
      redirect: {does: writes a file}
```

On this device `show run | inc vlan|interface` is a read, and so is
`show clock ; show log | last 50`. `show run | red flash:x` is a change, and
the reason says what `red` is short for. `show clock ; do reload` is dangerous.

With `shell: true` every command between `;`, `&&`, `||` and `|` is judged by
itself, without its quotes, so `"ss" -'K'` is `ss -K`. Whatever a shell would
put something else in the place of (`$x`, `$(…)`, `*`, `~`, `{a,b}`) is never
part of a read unless two single quotes protect it. Three things differ:

* `read_only`, `change` and the filters are matched **exactly as written**,
  since `ss -k` and `ss -K` are two commands. Everywhere else, and on
  `dangerous` and `disruptive` always, capitals make no difference.
* `line.filters` is the only key of `line`: programs that may stand after a
  `|`, each with a pattern for what it may be given. At the start of a line
  such a program would wait for the keyboard, so there it needs an entry in
  `read_only` that names a file.
* Look up each program in its manual page for the options that write, set,
  kill, restart or never end, and list the options that read instead of
  writing `-\w+`. `sort -o` writes a file, `ss -K` closes connections.

A blank between two quotation marks is not the space between two words: a
pattern sees it as `\u2423` (`[^\s]` matches it, `\s` does not).

Write one space where the device takes any number of them: `dangerous` and
`disruptive` are also tried with every run of blanks as one, so a second space
does not take a command off its list. Both are tried on every part of a line
that the device could run by itself, whatever it stands in: after a separator,
in brackets, on either side of a key press. So the class of a line that is no
read is the true one.

A flood is no read either: it can fill a link and the processor of the device.
The shipped types let a ping send up to 1000 packets and not without a wait
between them. Nor is a command that goes on until somebody stops it: `ping X`
on RouterOS, Junos and Linux, `monitor` without `once`, `tail -f`. Look up which
ones do on your platform, and let `says` name the form that ends.

A command whose purpose is to show a password or a private key is no read, and
on a shell a file is a read by its name only, when it is known to hold none. A
configuration is a read although it holds secrets: `config.secrets` takes those
out of it, and has to know every form in which the device prints them. It finds
a secret by the word in front of it, so whatever prints the secret without that
word is no read either: `/ppp secret get 0 password`, `sysctl -n -a`, a filter
that cuts columns out of a configuration.

The four classes go from harmless to worst — read-only, change, disruptive,
dangerous — and a line with several commands on it is as bad as its worst
command. `dangerous` and `disruptive` are tested before `read_only`, so a
command on both lists is never read-only. That matters for a survey, which
often looks like a read to a pattern written for reads:

```yaml
# profile
id: example_survey
name: Example (a survey is not a read)
description: A radio whose `monitor` only displays, while `monitor scan` takes it off the air.
maturity: experimental
policy:
  read_only: ['^radio (?:print|monitor)\b']
  disruptive: ['^radio monitor scan\b', '^radio align\b']
```

Here `radio monitor wlan1` is read-only and `radio monitor scan wlan1` is
disruptive, though both match `read_only`. Nothing that runs reads ever sends
a disruptive command: collectors, detection probes, the assistant, schedules
and playbooks refuse it as they refuse any command that is not read-only, and
a profile whose `collect` step or detection probe runs one is refused when
it is loaded. The reason its classification gives is that it takes the
radio off the air and can only be run as a survey. List every command that takes the
device off the air, including those the vendor says nothing about: a command
left off the list is taken for whatever `read_only` makes of it.

Write the read-only patterns tightly. `^/ip route print` also matches
`/ip route print file=routes`, which writes a file. Because there is no "not"
in these patterns, anchor the end and list the arguments the read action
really takes; `change` then says why the others are refused.

**A type you wrote or copied before this was so** is read more strictly now.
Without `policy.line`, a line with a bracket, a `;` or an unknown filter in it is
a change; give it the `line` of the built-in type it was made from. And what was
repaired in that built-in type is not in your copy. **Settings → Device types**
lists such copies with the commands each of them still lets through and the ones
it no longer does. Saving yours once, changed or not, takes it off the list.
One that does not load any more stands there as well, and on the pages of its
devices, with the place, the line and what to write instead; **Open** shows it
as you wrote it.

### `operations`

What a person types on the device itself. Nocturne shows it and never sends
it, so it does not have to be read-only under `policy`.

| Key | Meaning |
|---|---|
| `host_key` | The command that prints the device's own SSH host key or its fingerprint. Shown when Nocturne has refused the key a device presented, for whoever has to find out whether it is really the device's. One line. |

Name it only where you know what the device prints: the SHA-256 fingerprint
(`SHA256:…`), the older MD5 one (`43:91:80:…`) or the key itself. All three can
be pasted beside the key that was refused, and are compared there. Say in a
comment which of them it is and where you know it from. Leave it out for a type
that has no such command; the question is then asked without it. The command is
for the console or the machine itself: read over the connection that is in
doubt, the answer is worth as much as the connection.

### `collect`

A map from kind to a list of steps. The kinds are `facts`, `interfaces`,
`neighbors`, `vlans`, `mac_table`, `arp`, `routes`, `health`, `inventory`,
`qos`, `radio` and `radio_peers`; `facts` and `health` are one row, the rest
are tables.

| Key of a step | Meaning |
|---|---|
| `command` | What to run. Must be read-only under this profile's `policy`. |
| `parser` | How to turn the output into rows — see below. |
| `map` | Model field → expression. An empty map passes the parsed row through; fields the model does not know are dropped. |
| `when` | Keep a row only when this expression is true. |
| `merge_on` | Merge this step's rows into earlier rows matched on this model field, instead of adding rows. |
| `optional` | A failure is recorded and skipped instead of failing the kind. |
| `stack`, `absent`, `per`, `for` | For steps of `radio` and `radio_peers` only: see [`radio`](#radio-the-radio-stacks). |

A dotted key fills a nested field: `counters.in_errors`, `extra.image`.

What happens when things go wrong is fixed, and worth knowing:

* a kind with no steps is reported as **unsupported**, not as empty;
* a step that ran and found nothing gives an **empty table**, which is an
  answer: no neighbours, no policy attached. It is stored as such;
* if every step failed, the kind is **failed**, the errors are kept, and
  nothing is stored — what was read before stays, and is never replaced by
  an empty table;
* if one step failed but another produced rows, the kind is kept and a
  **partial** problem says what is missing;
* a row that does not fit the model is dropped and counted, not patched up,
  and the problem quotes the row's fields of the model, nothing else it
  carried; a table none of whose rows fits is **failed**, not empty, and
  nothing is stored;
* a number that does not fit in 64 bits — printed that large, or the sum of
  two that are — is left out and counted, never cut down to the largest
  number that does fit;
* a radio stack that could not be listed fails the whole kind, `optional` or
  not, and one the device does not have is empty: see
  [`radio`](#radio-the-radio-stacks);
* the message of a problem quotes what the device printed, up to 2 000
  characters of it, with `********` for every value `config.secrets` finds in
  what the device printed.

### The `qos` kind

One row per class, per direction, per interface — the per-class statistics of
whatever the platform calls a QoS policy.

| Field | Meaning |
|---|---|
| `interface` | The interface the policy is attached to. Leave it out when the platform attaches the policy to something else (a RouterOS queue on an address). |
| `direction` | `in` or `out`, seen from the device (`input`/`output` and `ingress`/`egress` are understood too). **Required**: a row that does not say which way is dropped and counted as a problem, not filed under one. |
| `policy` | The policy the class belongs to: an IOS policy-map; on RouterOS the menu the queue is in, `queue simple` or `queue tree`. |
| `class` | The class; on RouterOS the queue. `class-default` is a class like any other. |
| `parent` | The class, or queue, this one sits under, when policies nest. A parent's counters include its children's: add up one level, never the whole table. |
| `rate_bps` | What the class is held to or promised: a shaper's rate, a policer's CIR, a priority rate, a bandwidth guarantee, a queue's max-limit. |
| `packets`, `bytes` | Classified into the class. |
| `dropped_packets`, `dropped_bytes` | Every drop, whatever the reason. |
| `queue_dropped_packets` | Dropped from the queue — tail drop, WRED: **congestion**. |
| `police_dropped_packets` | Dropped by a policer: **the policy doing what it was told to**. |
| `queued_packets` | Queue depth at the moment of the read. |
| `offered_rate_bps`, `drop_rate_bps` | Rates as the device averages them itself, kept apart from anything Nocturne computes from the counters. |

Every number is optional. Map only what the platform prints: a counter that
is left out is "the device does not say", and a zero is a zero. That matters
most for the two drop fields — Nocturne alerts on congestion and deliberately
not on a policer, so fill them only where the output really tells the two
apart, and fill `dropped_packets` alone where it does not (RouterOS counts
one kind of drop).

A policy that nests is a tree, and most platforms show the tree by
indentation only. TextFSM cannot count columns, but it can match them:
`cisco_ios` reads the level of a class from the column its `Class-map:` line
starts in, keeps the name of the policy and of the class open at each level in
`Filldown` values, and stops with `-> Error "…"` at anything it cannot place.
Read its `collect.qos` step before writing one for another platform; an
error that fails the read is better than a counter under the wrong parent.

The same goes for an answer the template does not recognise at all. A
template that reads zero rows out of text it does not understand has said
"no policy attached", which nobody said. `cisco_ios` starts in a state that
knows only what may stand before the first interface (nothing, the two lines
of `exec prompt timestamp`, a log message) and stops at anything else, and it
insists on the order interface → attached policy → class, so that a class is
never filed under a name left over from the interface before it.

### Four fields that tell how traffic reaches a device

Four optional fields of the common kinds are there for telling, from the
routes, ARP and bridge tables of the devices on the way, whether the way
between Nocturne and a device crosses a radio link. Map them where the
platform prints them and leave them out where it does not: left out, each
means "not read", never a value. A VLAN whose parent was not read is not a
VLAN that rides on nothing, and a bond whose members were not read is not a
bond without members.

| Field | Meaning |
|---|---|
| `interfaces.parent` | The interface a VLAN interface rides on (RouterOS: `interface=` of `/interface vlan`). |
| `interfaces.members` | A bond's members, as a list (RouterOS: `slaves=` of `/interface bonding`): `"slaves \| split(',') if slaves else none"`. The collector keeps no empty value, so a bond whose listing names no member reads as one whose members were not read; the reach walk treats the two alike. |
| `mac_table.bridge` | The bridge whose table holds the entry (RouterOS: `bridge=` of `/interface bridge host`). Entries of two bridges are never compared. |
| `routes.active` | Whether the device forwards by the route now (RouterOS: the `A` flag). Where it is left out, every route listed counts. |

Under `interface_names: cisco`, `parent`, `members` and `bridge`, and a
radio's `virtual_of`, are expanded to their long form like `name`, so that
they join up with it. A radio's `default_name` is kept as printed: it is
what the device's own export calls the radio.

### The `radio` and `radio_peers` kinds

`radio` is one row per radio interface; `radio_peers` is one row per peer
registered on one. They are two kinds, not one, because a master can hold
several peers and the two reads fail independently.

A `radio` row must say three things, or it is dropped and counted as a
problem:

| Field | Meaning |
|---|---|
| `interface` | The radio interface. |
| `stack` | Which of the platform's radio stacks the row was read from (RouterOS: `wireless`, `wifi`, `w60g`). The collector writes it, from the step's own `stack`; leave it out of `map`. |
| `role` | `master` (the end that owns the frequency: an access point, a bridge), `slave` (the end that looks for it: a station) or `other` (a mode that is neither, such as a sniffer or an alignment mode). Say which mode word is which in the stack's `roles` and map `mode`; the collector writes the role. A stack without `roles` maps it itself, onto these three words, and gives nothing when the mode was not read: any other word is refused, and a mode nobody read is not `other`. |

Everything else is optional, and a figure the device does not print is left
out, never written as zero:

| Field | Meaning |
|---|---|
| `default_name` | The factory name the configuration export addresses the radio by. |
| `mode` | The platform's own word for the mode. |
| `single_peer` | The master serves one station only (its mode, or a cap of one read from the device). Written by the collector from the stack's `single_peer`; leave it out of `map`. Absent is "cannot be told". |
| `virtual_of` | The physical radio a virtual interface sits on; `none` for a physical one. |
| `enabled`, `mac`, `ssid`, `band` | As the device prints them. |
| `bssid` | A station's own statement of the access point it is connected to. |
| `name` | What the peer sees this radio as. |
| `protocol` | `802.11`, `nv2`, `nstreme`. |
| `state`, `radar_wait` | The live status word, and whether it is one of the stack's `radar_wait_states`. |
| `frequency_mhz` | The control frequency in use now. |
| `width_mhz`, `offset_mhz` | The width of the whole channel, and its centre minus the control frequency (may be negative). For a master they come from `configured_width` through the stack's `layout`, where it has one; map what the device says of its channel now all the same, and a radio on which the two disagree is named. For a slave, map them only from a live figure. |
| `configured_frequency`, `configured_width` | As written in the configuration: a number, `auto`, a channel name. |
| `scan_list` | A station's list of places to look, as written (`default,5560`). |
| `scan_numbers`, `scan_opaque` | The plain frequencies in that list, comma separated, and the entries that are not plain frequencies (`default`, a list name, a range). Written by the collector where the stack has a `scan_list`. |
| `scan_effective` | The list the device says it will walk, where it prints one. |
| `country`, `regulatory_mode`, `installation` | The regulatory settings, as written. |
| `tx_power_dbm`, `noise_floor_dbm` | Where the platform prints them. |
| `peers` | How many peers are registered. |
| `auto_channel` | A master chooses its own channel. The collector writes `false` for a slave, and leaves it out for a master whose channel is in doubt. |
| `managed_by` | What else owns the radio's settings (`capsman`, `nv2-sync`); `none` when nothing does. |

**"No" is an answer.** Where a field answers a question, map the device's
"no" to a value too: `managed_by: none`, `virtual_of: none`, `auto_channel:
false`. Left out, the field says "not read", and a radio whose answer was not
read is never taken for one that said no.

A `radio_peers` row must name its `interface` and the peer's `peer_mac`; a row
without the MAC is dropped and counted as a problem. `stack` is written by the
collector, as in `radio`. The rest is optional: `peer_name`, `signal_dbm`
(what this end receives), `signal_chains` (per chain, `-61,-63`),
`remote_signal_dbm` (what the peer says it receives), `noise_floor_dbm`,
`snr_db`, `tx_rate_bps`, `rx_rate_bps`, `tx_mcs`, `rx_mcs`, `tx_quality_pct`,
`rx_quality_pct`, `quality_kind`, `tx_frames`, `tx_retries`, `uptime_s` and
`distance_m`. Two of them need care:

* `quality_kind` says what the quality figures are: `ccq`, where 100 is good,
  or `per`, an error rate, where 0 is good. Fill it wherever you fill them; an
  error rate is never read as a quality.
* `tx_retries` is retransmitted frames, derived from the platform's counters
  by your expression. Leave it out where the protocol gives those counters no
  such meaning.

Ask the device for the properties you map and nothing else (RouterOS:
`proplist=`): some platforms print a wireless passphrase in a full listing.

### `radio`: the radio stacks

A *stack* is one of the menus a platform keeps radios in, with commands and
words of its own. RouterOS has `wireless`, `wifi` and `w60g`, and a router may
have any of them or none. Declare each under `radio.stacks`, by the word its
menu has on the device, and say on every step of `radio` and `radio_peers`
which one it reads:

```yaml
# profile
id: example_radios
name: Example (two radio stacks)
description: A router with radios in either of two menus, in both, or in neither.
maturity: experimental
interface_names: verbatim
cli:
  errors: ['^(?:bad command name|expected end of command|not enough permissions)\b']
config:
  secrets: ['\bpassphrase="(?P<secret>(?:[^"\\]|\\.)*)"']  # a `\"` does not end it
policy:
  read_only: ['^/interface [\w-]+ (?:print(?: detail| proplist=[\w,-]+)*|monitor [\w.-]+ once)$']
radio:
  stacks:
    wireless:
      values: {interface: '\d*[A-Za-z_][\w.-]*'}  # a word, and not a bare number
    w60g: {}
collect:
  radio:
    - command: /interface wireless print detail proplist=name,mode
      stack: wireless
      absent: ['^bad command name wireless\b']
      parser: kv
      map:
        interface: name
        mode: mode
        role: "'master' if mode == 'ap-bridge' else 'slave' if mode == 'station' else 'other' if mode else none"
        enabled: "'X' not in flags"
    - command: /interface wireless monitor {interface} once
      stack: wireless
      per: row
      for: enabled
      merge_on: interface
      parser: colon
      map: {state: status}
    - command: /interface w60g print detail proplist=name,mode
      stack: w60g
      absent: ['^bad command name w60g\b']
      parser: kv
      map:
        interface: name
        mode: mode
        role: "'master' if mode in ['ap-bridge', 'bridge'] else 'slave' if mode else none"
```

| Key of a step | Meaning |
|---|---|
| `stack` | The stack the step reads. **Required** in the two radio kinds, and written into every radio the step lists. A step that adds to rows (`merge_on`) adds to those of its own stack, and is not run on a device where that stack has none. |
| `absent` | Patterns for the answers that mean the device has no such stack. Only on a step that lists one. |
| `per: row` | Run the command once for each radio of the stack, with the radio's name in place of `{interface}`, and add what it reads to that radio's row. Only in `radio`, and always with `merge_on: interface`. A radio for which it prints nothing the step reads is named in a **partial** problem, unless the step is `optional`. In one collection the step is run for the first 1 000 radios; a **partial** problem says when there are more. |
| `for` | Which of those radios: an expression over the row as the steps before have mapped it (`for: enabled`). What a device printed is still text there, so turn it into a number before comparing it (`frequency_mhz \| num > 5000`). Without `for`, all of them. |

Four rules, because the difference between "no radio" and "could not look" is
what everything built on these rows depends on:

* **A stack the device does not have is empty, not failed.** `absent` says
  how the device answers for a menu it does not know. Each pattern must hold
  the menu's word: RouterOS says `bad command name` to every word it does not
  know, and a mistyped `prnt` must not read as "no radio".
* **A stack that could not be listed fails the kind**, whatever the other
  stacks gave and also when the step is `optional`: a table without it would
  say that the device has none of its radios. Nothing is stored, what was read
  before stays, and the problem names every stack that failed. An answer
  nobody declared counts as a failure with the `kv` parser; with another
  parser, make sure `cli.errors` knows how the device refuses. A stack none
  of whose rows fits the model fails the kind as well, and every item listed
  is a row, also one `map` finds nothing in: what is no radio, leave out with
  `when`.
* **A listing that asks for certain properties never falls back to one that
  asks for all of them.** Once a listing of a stack is refused, no other step
  of that stack is run: the full listing is the one with the passphrase in it.
* **A name is checked before it goes into a command.** On most platforms a
  radio can be called anything. `values.interface` is the pattern the *whole*
  name must match, and the command with the name in it must be read-only under
  `policy`: a radio named `scan` would turn `monitor {interface}` into a
  survey. A radio that fails either test is still listed, is not asked for
  more, and is named in a **partial** problem. Write the pattern for plain
  words; nothing is quoted or escaped for you. And leave out a name that the
  device can take for something else: RouterOS takes a number for a place in
  the last listing, so `monitor 1` could give the figures of another radio than
  the one called `1`.

The steps that list a stack are run first, wherever they stand, and then the
others in their order; and a kind that has a `per: row` step is collected after
the other kinds. A radio that does not answer ends the session: this way it
costs the details that were still to be asked for, and never a table.

#### What the words of a stack mean

A stack says more than its name. Its tables turn the words the device prints
into the fields everything else works with, so that no expression and no Rust
has to know them:

| Key of a stack | Meaning |
|---|---|
| `roles: {master, slave}` | The platform's mode words for each end. Any other mode is `other`. |
| `single_peer: {modes, cap}` | The modes in which a master takes one station only, and the cap on its stations that means the same: `{property, equals}`, the property and the number as the listing prints them for one station. Give both: a 0 is "no limit" on many devices. |
| `layout` | Configured width → `{width, offset}` in MHz: the width of the whole channel, and its centre minus the control frequency. Leave out the forms in which the device chooses. A width that is in no row, on a master that does not choose, is named in a **partial** problem. |
| `scan_list: {split, number}` | What stands between two entries, and what the whole of an entry matches when it is a plain frequency. Every other entry is *opaque* and covers nothing, whatever it looks like: what `default` stands for only the device knows. |
| `radar_wait_states` | The words of `state` for waiting out a radar check. |
| `provides` | Per protocol, the figures the platform gives: `signal`, `remote_signal`, `noise_floor`, `snr`, `quality`, `retries`, `rates`, `uptime`, `distance`. One that is not listed is "not available", which is not the same as one that was not read. |
| `rates` | Band → `ht` or `vht`, the rate table. |
| `owner` | `master` (the default), or `both` where each end is configured with the frequency; such a pair is only read. |
| `follow` | How the slave arrives after the master moved: `scan` (it walks its list) or `protocol` (the master announces the move). |
| `since` | The software version the stack's lines exist from, as numbers and dots. |

And three keys hold for every stack of the profile: `radio.reach` lists the
interface kinds that are `wired`, `bridges`, `vlans` and `bonds`, which is how
Nocturne tells whether it reaches a device over the very link it is about to
move; `radio.guard` is described below; and `radio.simulated` belongs to the
simulator's own profile. A profile of yours cannot set it, and a profile that
`extends` one that does is not given it.

#### What is asked of a radio, and what is changed on it

Everything a change of channel needs is data too. This is an invented
platform; no profile Nocturne ships has such a section yet:

```yaml
# profile
id: example_radio_change
name: Example (a radio that can be moved)
description: A radio whose channel can be changed, with a revert the device runs by itself.
maturity: experimental
policy:
  read_only: ['^show\b']
  disruptive: ['^radio \S+ scan\b']
radio:
  stacks:
    radio:
      menu: '^radio '                      # the configuration lines of this stack
      line: '^radio {default_name} '       # the one line that is a radio
      line_parser: {regex: '(?P<key>[a-z-]+)=(?P<value>\S+)'}   # takes it apart
      roles: {master: [root], slave: [non-root]}
      follow: scan
      layout:
        "20": {width: 20, offset: 0}
        "40-above": {width: 40, offset: 10}
      scan_list: {split: ',', number: '[0-9]{4,5}'}
      values:                              # what may be put into a command
        interface: '[a-z]+[0-9]+'
        default_name: '[a-z]+[0-9]+'
        control_mhz: '[0-9]{4,5}'
        scan_list: '[a-z0-9,]{1,200}'
      refuse:
        - {when: "managed_by != 'none'", why: "{managed_by} owns this radio's settings"}
        - {when: auto_channel, why: this radio is choosing its own channel}
      requires: [mode, country, regulatory_mode, configured_frequency, configured_width,
                 managed_by, auto_channel, virtual_of, default_name]
      config_fields: [configured_frequency, configured_width, scan_list, country, mode]
      allowed:                             # what the device says it may use
        steps:
          - command: show radio channels {interface}
            parser: {regex: '(?m)^(?P<mhz>\d{4}) +(?P<widths>\S+) +(?P<radar>yes|no)'}
            map: {control_mhz: mhz, widths: "widths | split(',')", radar: "radar == 'yes'"}
      survey:
        - id: scan
          command: radio {interface} scan
          link_effect: down
          measures: networks
          max_s: 60
          parser: {regex: '(?m)^(?P<mac>[0-9a-f:]{17}) +(?P<ssid>\S+) +(?P<mhz>\d{4})'}
          map: {address: mac, ssid: ssid, control_mhz: mhz}
      change:
        set_channel: {lines: ['radio {interface} set channel {control_mhz}'], keys: [channel]}
        set_scan: {lines: ['radio {interface} set scan-list {scan_list}'], keys: [scan-list]}
      never: ['\bset (?:country|power|width)\b']
      timing: {follow_estimate_s: 120, management_return_s: 60, measured: false}
      unverified:
        reads: [master, slave]
        operations: {allowed: [master], scan: [master, slave], set_channel: [master], set_scan: [slave]}
  reach: {wired: [ethernet], bridges: [bridge], vlans: [vlan], bonds: [bond]}
  guard:
    name: scheduled revert
    body: ['schedule remove {name}', '{rollback}', 'log mark "{name} ran"']
    join: '; '
    escape: [['\', '\\'], ['"', '\"']]
    arm: ['schedule add {name} every {delay} run "{body}"']
    delay: '{seconds}s'
    clock:
      command: show clock
      fields: {now: '^(\S+ \S+)'}
      instant: '{now}'
      formats: ['%Y-%m-%d %H:%M:%S']
    check: show schedule {name}
    armed: {run_count: 'runs=(\d+)', next_run: 'next=(\S+ \S+)', formats: ['%Y-%m-%d %H:%M:%S']}
    tolerance_s: 10
    mark_read: {command: show log marks, present: '{name} ran'}
    disarm: ['schedule remove {name}']
    leftover: {command: show schedule, name: '(?m)^(nocturne-guard-\S+)'}
    line: '^schedule add nocturne-guard-'
    effect: the device sets the old values back by itself
    unverified: [master, slave]
```

| Key of a stack | Meaning |
|---|---|
| `menu`, `line`, `line_parser` | The stack's lines in the configuration, the one of a radio (`{default_name}` is put in as a literal), and a `regex` that takes that line apart: each match is one property, its groups are `key` and `value`. A match with an empty `key` is passed over. |
| `values` | The pattern the **whole** of each value must match before it goes into a command: fields of the `radio` row, and `control_mhz`. A pattern that admits a space serves only where the value stands between double quotes, and one that admits a `"` or a `$` serves nowhere. Keep `,` out of a radio's name: `a,b` is two radios. Whatever the pattern, a value with a letter beyond ASCII is not put into a command: RouterOS 7 drops such letters as they are typed, and what is left can be another radio's name. |
| `allowed`, `effective_scan_list` | Reads: the channels the device says it may use (`control_mhz`, `widths`, `radar`, `max_power_dbm`, `restrictions`), and the list a slave will walk (`control_mhz`). `steps` have a `command`, a `parser`, a `map` and, from the second on, `merge_on`. Map `radar` to nothing when the device prints no mark: that is not "no radar". `allowed.indoor_only` lists the restriction words that mean "not outdoors". |
| `survey` | Measurements that take the radio off the air: `link_effect` is `down`, `none` or `unknown` (the default, treated as `down`), `measures` is `networks`, `max_s` the longest it may take. Rows: `address`, `ssid`, `name`, `control_mhz`, `width_mhz`, `offset_mhz`, `signal_dbm`, `noise_floor_dbm`. |
| `change` | The two things that are ever changed: `set_channel` on a master and `set_scan` on a slave. `keys` are the properties of the radio's line the change may alter, and no other. |
| `never` | What no line sent to a radio may match, in any case. Put every regulatory setting here: most are ordinary writable properties, and "the device accepted it" protects nothing. |
| `refuse`, `requires` | Radios nothing is planned for, each with a sentence in which `{field}` is the row's value; and the fields without which nothing is planned. |
| `config_fields` | The fields of the row that are configuration, not live figures. |
| `unbounded_power` | Regulatory modes in which the device does not lower its power by itself. |
| `timing` | How long a slave takes to follow and the device to answer again, and whether that was `measured`. |
| `unverified` | What has not met a real device (below). |

`radio.guard` is the revert the *device* runs when nobody confirms in time. It
differs from `config.guard` in that it carries the lines that undo the change:
`{rollback}` in `body`. The body first removes its own entry, with the line
`disarm` has for it, so that it runs once whatever becomes of the rest, and last
leaves a mark, which is the only proof that it ran. The joined body goes through `escape`, one replacement after
the other, and into `arm`. Its four reads (`clock`, `check`, `mark_read`,
`leftover`) have patterns of their own, whose first group is the value. Every
guard's name begins with `nocturne-guard-`, and `leftover.name` and `line` must
hold that, or they would find somebody else's entries. The first group of
`leftover.name` takes the whole name, with the `-1` or `-2` some end in: an
entry is removed by it. A date
format is written with `%Y %m %d %e %b %a %H %M %S` and literal text, and
gives a whole date and time; one of `armed.formats` may leave out the year or
the whole date, and then means the next such moment from the device's clock on.

Two things to try on a real device before anything else, because what looks
right is not on RouterOS:

* **What its timer goes by.** Set the device's clock back an hour while the
  revert is armed, and cut its power: it must come all the same. On RouterOS an
  entry without a start time is due one interval after it was added, by the
  *calendar*. With the clock set back it came late by the whole step, and on a
  router that started again with its clock lost (many boards have no battery
  for it) it was due days later. An entry with
  `start-time=startup` goes by the time since the router started, and neither
  moves it. But it runs at whole numbers of its interval after that start, so
  the first run can come a second after it was armed: the interval has to be
  chosen so that it does not. That count begins when the scheduler comes up, 20
  to 40 seconds after the router's `uptime` does on the routers tried, and not
  the same at every start: read it off an entry's `next-run`, not off `uptime`.
* **Whether the mark is there before the revert ran.** RouterOS 7 logs a new
  scheduler entry with its whole script, so a body with
  `:log info "{name} ran"` in it leaves its mark by being armed. Write the mark
  so that the body does not hold its text:
  `:log info ("{name}" . " ran")`.

The loader refuses, among other things:

* an `allowed`, `effective_scan_list` or guard read that `policy` does not class
  as read-only, a survey it does not class as `disruptive`, and a line of
  `change`, `arm` or `disarm` that is anything but a change;
* a line of the guard's `body` that `policy` classes as dangerous or disruptive:
  the device runs it with nobody watching;
* a `{name}` with no pattern under `values`, and a command that does not name
  its radio;
* a pattern under `values` that lets more than the value into a command, the
  command of a `per: row` step among them;
* a `layout` whose centre no 20 MHz piece of the channel can have (80 MHz wide
  and 20 from the control frequency);
* a `map` with a field the rows do not have, or without the one that makes it a
  row;
* a `refuse` rule over a field that is not in `requires`: a field nobody read is
  empty, an empty one reads as "no", and the rule would let through the radio it
  is there to stop;
* a `change` in a stack that lacks anything the change rests on: `menu`, `line`,
  `line_parser`, `never`, `timing`, `follow`, the `roles`, `layout` and `allowed`
  for a channel, `scan_list` where the slave scans, and `radio.guard`; or that
  does not require `mode`, `country`, `regulatory_mode`, `configured_frequency`,
  `configured_width`, `managed_by`, `auto_channel`, `virtual_of` and
  `default_name`.

**Labels are by stack and by role.** A recording of a master says nothing about
a slave, nor one of `wireless` about `wifi`. So neither `radio` nor
`radio_peers` may stand in the profile's own `unverified` list. Each stack has
`unverified.reads`, the roles whose reads have met no device, and
`unverified.operations`, for each of `allowed`, `effective_scan_list`, a
survey's `id`, `set_channel`, `set_scan`, `config_check` and `single_peer` the
roles it was not checked on; the guard has a list of its own. While
`single_peer` is listed, that field is left out of every row; while `slave` is
listed under `reads`, a slave's row has no `width_mhz` and no `offset_mhz`.

### `snmp`

Where the monitor reads CPU, memory and temperature without a login. Six
lists, each of entries:

```yaml
snmp:
  cpu:            [entry, …]   # a CPU percentage, busy
  memory_used:    [entry, …]   # memory quantities, in any unit as long as
  memory_free:    [entry, …]   #   the three agree
  memory_total:   [entry, …]
  memory_percent: [entry, …]   # an object that is already "percent of memory in use"
  temperature:    [entry, …]   # degrees Celsius
```

**Nothing is scaled, turned round or filtered unless the entry says so.**
An object that is idle rather than busy, free rather than used, in tenths,
or one kind of row among several must say so, or be left out. A figure that
no documented object gives honestly is left out of the block and stays
unknown; it is never approximated from something near it.

An entry is a bare OID, or a mapping:

| Key | Meaning |
|---|---|
| `oid` | As a bare OID: text ending in `.0` is one object, fetched with GET; anything else is a column, walked, and every row counts. |
| `instance` | Exactly this OID, fetched with GET whatever it ends in (`hrStorageUsed.65536`). An agent that does not have it gives no reading, which is not an error. Give `oid` or `instance`, not both. |
| `signed` | `true` when the agent sends a signed 32-bit object in an unsigned type, as RouterOS before 7.12 sends `mtxrGaugeValue` (−1 °C as 4294967295): a Counter32, Gauge32 or TimeTicks value of 2^31 or more is read as value − 2^32, the negative number it is. |
| `where` | Tests on sibling columns, read in the same walk and matched by row index: `{oid: <column>, is: <value>}`, `{oid: <column>, in: [<value>, …]}` or `{oid: <column>, matches: '<regex>'}`. A row counts only if every test holds; a row whose test cell is missing does not count. Values are compared as text with the cell's plain rendering: integers in decimal, object identifiers dotted with no leading dot, strings trimmed. A column only. |
| `absent` | Raw values that mean "no reading" (`[0]`, `[-1000000000, 1000000000]`): the MIB's own, or the source's where the agent passes on what its source says (the `linux` profile lists the kernel's two for a thermal zone). Such a row is dropped before any arithmetic, and is no problem with the read. |
| `si_scale` | A sibling column holding an RFC 3433 `EntitySensorDataScale` (units(9) = 10^0, milli(8) = 10^-3 …): value × 10^(3·(n − 9)). A row without the cell, or with n outside 1–17, is dropped. A column only. |
| `precision` | A sibling column holding an RFC 3433 `EntitySensorPrecision`: value ÷ 10^n for n in 1–9; −8 to 0 leave the value. A row without the cell, or with n outside −8–9, is dropped. A column only. |
| `scale` | Multiply: `0.1` for tenths, `0.001` for thousandths. |
| `complement` | The reading is this number minus the value: `100` for a percentage that is idle or free. |
| `combine` | `cpu` only, a column only: `mean` (the default; the rows are cores of one machine) or `max` (the rows are separate processors, such as stack members or line cards: the busiest is the figure). |
| `label` | `temperature` only: the sensor's name in the series, the label itself for one object and `<label>.<row index>` for a column. Without it the name is the row index, or empty for one object. Two entries of one list may not share a label. |
| `fallback` | `temperature` only: `true` reads the entry only when none of the entries above it that are not fallbacks gave a sensor. For an older object that reports the same sensors as a newer one, which listed plainly beside it would count every sensor twice. It needs an entry above it that is not a fallback. |

The arithmetic runs in the order raw → `signed` → `absent` → `si_scale` →
`precision` → `scale` → `complement`.

How the lists are read:

* **`cpu`**: the entries are tried in order, and the first that gives a
  number is the reading, its rows combined by its `combine`; the entries
  after it are not read. Put the object that answers on current releases
  first and an older one after it, for the releases that lack the first.
* **`memory_*`**: per list, the first number of the first entry that gives
  one. The figure is used ÷ total, else used ÷ (used + free), else
  (total − free) ÷ total; only when none of these gives one is the first
  number of `memory_percent` the figure. Pair columns only when their first
  rows are the same row, or name the rows with `instance`.
* **`temperature`**: every entry is read and every row it gives is a sensor.
  Two entries are two sensors, so never list two objects that report the
  same sensors side by side: mark the older one `fallback: true`, and it is
  read only where the entries above it gave no sensor.

An object the agent does not have is an answer, not an error: that figure
is unknown, and over SNMPv1 too, where an agent refuses the whole request
for one missing object (the monitor asks again without it). A timeout fails
the read, as it does for the interfaces. What the agent answered but cannot
be what the entry says is not stored, and the reason is shown on the
device's SNMP source (`sources.snmp.error`, while `sources.snmp.ok` stays
true): a CPU or memory percentage outside 0–100, a temperature outside
−100–300 °C, a negative amount of memory, a Gauge32 amount of
4294967295 (the value an agent gives for that much or more; to a `signed`
entry it is −1), a table with as many rows as one walk takes, and two
sensors of one name (neither is stored). Many sensors of one entry refused
for one reason, or many names shared by the same entries, are one problem,
said once with how many there were.

```yaml
# profile
id: example_snmp_entries
name: Example (entries that say which row and what unit)
description: Each key of an SNMP entry once; not advice for any platform.
maturity: experimental
snmp:
  cpu:
    - oid: 1.3.6.1.4.1.9.9.109.1.1.1.1.7         # cpmCPUTotal1minRev: one row per processor
      combine: max
    - oid: 1.3.6.1.4.1.2021.11.11.0              # ssCpuIdle.0: idle, turned round
      complement: 100
  memory_used:
    - oid: 1.3.6.1.2.1.25.2.3.1.6                # hrStorageUsed, the RAM row
      where:
        - {oid: 1.3.6.1.2.1.25.2.3.1.2, is: 1.3.6.1.2.1.25.2.1.2}   # hrStorageType = hrStorageRam
  memory_total:
    - oid: 1.3.6.1.2.1.25.2.3.1.5                # hrStorageSize, the same test, so the same row
      where:
        - {oid: 1.3.6.1.2.1.25.2.3.1.2, is: 1.3.6.1.2.1.25.2.1.2}
  memory_percent:
    - 1.3.6.1.4.1.9.9.305.1.1.2.0                # cseSysMemoryUtilization.0, percent
  temperature:
    - oid: 1.3.6.1.2.1.99.1.1.1.4                # entPhySensorValue
      where:
        - {oid: 1.3.6.1.2.1.99.1.1.1.1, is: 8}   # entPhySensorType = celsius(8)
      si_scale: 1.3.6.1.2.1.99.1.1.1.2           # entPhySensorScale
      precision: 1.3.6.1.2.1.99.1.1.1.3          # entPhySensorPrecision
      absent: [-1000000000, 1000000000]
    - oid: 1.3.6.1.4.1.14988.1.1.3.100.1.3       # mtxrGaugeValue, sent unsigned by some releases
      signed: true
      where:
        - {oid: 1.3.6.1.4.1.14988.1.1.3.100.1.4, is: 1}   # mtxrGaugeUnit = celsius(1)
      label: gauge                               # its row numbers would otherwise meet the table's above
    - instance: 1.3.6.1.4.1.14988.1.1.3.10.0     # mtxrHlTemperature.0, tenths
      scale: 0.1
      label: board
      fallback: true                             # only where the table above gave none
```

(The memory pair above is a form, not advice: on net-snmp the RAM row of
hrStorageTable counts the page cache as used.)

**What the built-in blocks rest on.** No SNMP walk recorded from a device is
in this repository, and `maturity` does not cover the block (see
[Maturity](#maturity-how-far-to-trust-a-profile)). The blocks of
`cisco_ios`, `cisco_nxos`, `cisco_xr`, `hp_procurve`, `juniper_junos` and
`mikrotik_routeros` are written from the vendors' MIB files, read on
2026-11-23 and named with their revisions in the comment above each block,
and the monitor's tests read them against rows written by hand in the layout
that published recordings of real devices show. That says the block asks
for the objects its comments name and that the arithmetic is right for rows
laid out like those; it says nothing about a device. The `linux` block is
the only one a test reads from a real agent: net-snmp on the machine that
runs the tests, its CPU and memory compared with `/proc`. Its temperature
entry has not been read from an agent with a sensor. Every OID a built-in
block names must be an object the application's own name table knows, with
that object's name as the first word of the comment on its line; the
monitor's tests check that. Rows written by hand in the layout of a
recording are synthetic, whoever made the recording.

## Parsers

| Parser | Written as | Use it for |
|---|---|---|
| ntc-templates | `{ntc: auto}` or `{ntc: cisco_ios_show_vlan}` | Anything the bundled template library covers (~980 templates). `auto` resolves the template from `ntc_platform` plus the command. |
| TextFSM | `{textfsm: "…"}` | A table the library does not cover, or a field its template leaves out. |
| Regex | `{regex: '…'}` | One or two values out of free text. Every match is a row of its named groups. |
| Key/value | `kv` | RouterOS `print detail` / `print terse` listings. |
| Colon | `colon` | A `key: value` property sheet → one row. |
| JSON | `{json: 'path.to.*'}` | Platforms that can emit JSON. `*` means every element or every value. |
| Raw | `raw` | The whole output as one row with one field, `output`. |

**ntc** — value names are upper case (`HARDWARE`, `SERIAL`); you can use them
as written or lower-cased. A template that cannot be found is a profile error
at load time, not a surprise at 3 a.m.

```yaml
# profile
id: example_ntc
name: Example (ntc)
description: The bundled template library, resolved from the command.
ntc_platform: cisco_ios
policy: {read_only: ['^show\s+\S']}
collect:
  facts:
    - command: show version
      parser: {ntc: auto}
      map: {hostname: HOSTNAME, model: HARDWARE | first, uptime_s: UPTIME | duration}
```

**textfsm** — for the fields a bundled template does not capture. Write it
inline; `$$` is a literal `$`.

```yaml
# profile
id: example_textfsm
name: Example (TextFSM)
description: A template written in the profile for the counters IOS prints.
policy: {read_only: ['^show\s+\S']}
collect:
  interfaces:
    - command: show interfaces
      parser:
        textfsm: |
          Value Required INTERFACE (\S+)
          Value IN_OCTETS (\d+)

          Start
            ^\S+\s+is\s+.+?,\s+line\s+protocol.*$$ -> Continue.Record
            ^${INTERFACE}\s+is\s+.+?,\s+line\s+protocol
            ^\s+\d+\s+packets\s+input,\s+${IN_OCTETS}\s+bytes
      map:
        name: INTERFACE
        counters.in_octets: IN_OCTETS
```

**regex** — each match is a row; name every group you want.

```yaml
# profile
id: example_regex
name: Example (regex)
description: Two numbers out of a line of prose.
policy: {read_only: ['^show\s+\S']}
collect:
  health:
    - command: show processes cpu
      parser: {regex: 'CPU utilization for five seconds: (?P<five_seconds>\d+)%'}
      map: {cpu_pct: five_seconds}
```

**kv** — RouterOS listings. Rows get `index`, `flags` and `comment` on top of
the device's own properties, with `-` turned into `_`
(`mac-address` → `mac_address`). Wrapped lines, comments that run over
several lines, RouterOS 7's lower-case flags and items without an index are
all handled. A listing that has items but none in `key=value` form — a table,
which is what RouterOS prints where `detail` or `terse` is left out — fails
the step: it is not an empty listing, and is not read as one.

```yaml
# profile
id: example_kv
name: Example (key=value)
description: A RouterOS detail listing.
policy: {read_only: ['^/\S+ print( detail)?$']}
collect:
  interfaces:
    - command: /interface print detail
      parser: kv
      map:
        name: name
        description: comment
        admin_up: "'X' not in flags"
        oper_up: "'R' in flags"
        mtu: actual_mtu or mtu
```

**colon** — a property sheet becomes one row; keys become field names the
same way.

```yaml
# profile
id: example_colon
name: Example (property sheet)
description: RouterOS /system resource print.
policy: {read_only: ['^/system resource print$']}
collect:
  health:
    - command: /system resource print
      parser: colon
      map:
        cpu_pct: cpu_load | num
        memory_total: total_memory | bytes
        uptime_s: uptime | duration
```

**json** — the path selects the rows. `interfaces.*` means "every value of
the `interfaces` object"; an empty path means the document itself. A map key
is kept as `_key`.

```yaml
# profile
id: example_json
name: Example (JSON)
description: iproute2's JSON output.
policy: {shell: true, read_only: ['^ip -json (?:address|route) show$']}
collect:
  routes:
    - command: ip -json route show
      parser: {json: '*'}
      map:
        prefix: "'0.0.0.0/0' if dst == 'default' else dst"
        next_hop: gateway
        interface: dev
```

**raw** — the whole output in one field, for when a regex over everything is
simpler than a template.

```yaml
# profile
id: example_raw
name: Example (raw)
description: Reading one thing out of a whole page of output.
policy: {read_only: ['^show\s+\S']}
collect:
  facts:
    - command: show version
      parser: raw
      map:
        os: "'IOS-XE' if output is matching('IOS[ -]XE') else 'IOS'"
```

## Expressions

A `map` value and a `when` condition are
[MiniJinja](https://docs.rs/minijinja) expressions — the Jinja2 expression
syntax you already know from Ansible. The variables are the parsed row's
fields, plus `row` (the whole row, for a field whose name is not a valid
identifier) and `facts` (when facts were collected earlier in the same run).

A bare field name is the commonest expression of all:

```yaml
map: {name: INTERFACE}
```

Quote a literal, or it is read as a field name: `os: "'EOS'"`.

Filters Nocturne adds for network data:

| Filter | Example | Result |
|---|---|---|
| `duration` | `"2 weeks, 3 days" \| duration` | `1468800` (seconds) |
| `bps` | `"10 Gb/s" \| bps` | `10000000000` (bits per second) |
| `bytes` | `"64.0MiB" \| bytes` | `67108864` |
| `num` | `"17%" \| num` | `17` (nothing, when it is not a number). Whole numbers are exact up to 2⁶⁴−1, so 64-bit counters can be added up. |
| `mac` | `"aabb.ccdd.eeff" \| mac` | `"aa:bb:cc:dd:ee:ff"` |
| `ifname` | `"Gi1/0/1" \| ifname` | `"GigabitEthernet1/0/1"` |
| `cidr(mask)` | `"10.0.0.1" \| cidr("255.255.255.0")` | `"10.0.0.1/24"` |
| `cidr(a, b)` | `cidr(IP_ADDRESS, PREFIX_LENGTH)` | pairs two lists item by item |
| `format_each(t)` | `addr_info \| format_each("{local}/{prefixlen}")` | `["10.0.0.1/24", …]` |
| `regex_search(p)` | `version \| regex_search('^(\S+)')` | the first group, or nothing |
| `regex_replace(p, r)` | `name \| regex_replace(',$', '')` | the text with the matches replaced |

and the test `is matching('…')`. MiniJinja's own filters and tests work too;
the built-in profiles use `first`, `last`, `join`, `length`, `lower`,
`upper`, `capitalize`, `trim`, `default`, `list`, `reject`, `selectattr`, and
the tests `is startingwith(…)`, `is defined`, `equalto`.

Useful shapes:

```yaml
# A conditional, read as a sentence.
admin_up: "not LINK_STATUS is startingwith('administratively')"
# A fall-back chain: the first thing that is not empty.
device: NEIGHBOR_NAME or CHASSIS_ID
# A list, or an empty list — never a list with an empty string in it.
ipv4: "[IP_ADDRESS] if IP_ADDRESS else []"
# A lookup table with a fall-back.
protocol: "({'C': 'connected', 'S': 'static'}[PROTOCOL]) or PROTOCOL"
# Arithmetic.
memory_used: "(total_memory | bytes) - (free_memory | bytes)"
```

A field whose expression gives nothing — undefined, none, an empty string, an
empty list — is left out of the row. That is how "the device did not say" is
kept apart from "the device said nothing".

## `extends`: sharing what is the same

A child profile names its parent and states only what differs:

* maps are merged key by key,
* lists and plain values are **replaced** as a whole,
* `maturity` is never inherited: every profile states its own.

So a child that sets `cli.init` replaces the whole list, while leaving
`cli.errors` alone keeps the parent's. The built-in `_cli_ios_like` carries
the prompts, `enable`, `configure terminal`/`end`, the `%` error patterns and
the IOS-style command policy; `cisco_ios` adds detection, the collectors and
the reload-timer guard, and that is all it has to say.

Use a base when two platforms share a *CLI*, not when they share a vendor.

### Adding to an inherited list

Replacing is the right default — a child that lists its own `init` commands
means *those* commands — but it is wrong when you want the parent's list
**and** one more entry. Write `<name>_extra` and your entries are appended:

```yaml
extends: _cli_ios_like
policy:
  # NX-OS spells these as one word, so the inherited `ping`/`traceroute`
  # patterns cannot match them. The other eight stay exactly as the base
  # defines them.
  read_only_extra:
    - '^ping6\s+\S'
    - '^traceroute6\s+\S'
```

Use it, and do not copy a list in to add to it. Copying a list is how a
security-relevant one gets weakened: this repository has already had a secret
pattern that captured a key *number* instead of a key, written by an author
who needed one more pattern and restated nine. Restating
`policy.read_only` or `policy.dangerous` means retyping patterns that decide
whether a command may be sent to a device at all.

The extras go on the end, which is what order means for the lists where order
matters (`cli.init`) and does not matter for those where it does not (any
match in `policy.read_only` wins). It is refused, with the reason, if the
profile has no `extends`, if the value is not a list, or if the parent holds
that name as a single value rather than a list.

## Testing a profile

### While you write it

Paste the output of one command into the profile editor's preview and it
shows you the rows your `map` produces, including the fields that came out
empty. Offline, the same thing from a directory of files, one per command:

```
cargo run -p nocturne-drivers --example try_profile -- my_profile.yaml ./captures interfaces
```

The file names are the command with everything that is not a letter, a digit,
`.`, `+` or `-` turned into `_`: `show version` → `show_version.txt`,
`/ip route print detail` → `ip_route_print_detail.txt`,
`cat /proc/meminfo` → `cat_proc_meminfo.txt`. A command that is run for each
radio (`per: row`) has a file for each: the name of the command as the profile
writes it, `@`, and the radio, so `/interface wireless monitor {interface} once`
for `wlan1` → `interface_wireless_monitor_interface_once@wlan1.txt`. What
cannot stand in a file name is written as its bytes (`0/1` → `0%2F1`). A command
whose name would have more than 80 characters, such as a listing that names
twenty properties, has its first 71, `~` and a checksum of the command. Run it
without a directory and it prints the names the profile expects.

### Before it ships

A profile in the built-in pack has its own directory of test data under
`crates/nocturne-drivers/tests/profiles/<id>/`. One test walks all of it, so
adding a profile's tests needs no Rust:

```
prompts.yml     exec / user / config prompts that must be recognised,
                `not_prompts` that must not be, `hosts` for the hostname read out of a prompt
errors.yml      exec.rejected / exec.clean (and config.*): output that must be caught as a
                refusal, and output that must not. A `rejected` entry may name the exact
                `error:` line that has to be reported.
policy.yml      read_only / change / disruptive / dangerous: commands with the class they must
                get; a profile with `policy.disruptive` or `policy.dangerous` patterns lists at
                least one command under each
detect.yml      banner / snmp / probe, each with `match` and `reject`, judged against the
                whole pack: evidence that must select this profile, and evidence that must not
captures/<case>/
                <command slug>.txt — the recorded output of each command, verbatim;
                <command slug>@<interface>.txt for a command run for each radio
                expect.yml       — per kind, the exact row `count` and the `rows` that must
                                   come out (each row is found by its first field; every
                                   field listed must match exactly). `count: 0` with no
                                   rows is a read that must work and find nothing.
                                   `origin:` says what the files are (below).
                SOURCE.md        — where every file came from
config/<case>.txt
                a real running configuration: it must survive cleaning unchanged, parse with
                the profile's syntax, and need no commands to be turned into itself.
                `<case>.again.txt`, a second fetch of the same unchanged device, must be
                identical after `config.ignore` has done its work.
session/<case>.yml
                a scripted login: every line the driver must send, what the device answers,
                and what the session must then do (`exec`, `configure`, `save`,
                `fetch_config`) with the result it must get
```

Run one profile's tests while you work on it:

```
NOCTURNE_PROFILE=arista_eos cargo test -p nocturne-drivers --test profiles -- --nocapture
```

Expected values are written by **reading the raw output**, not by running the
collector and pasting what it printed. Otherwise the test only proves the
code does what it does.

### What a capture is: `origin`

A capture proves as much as its source. `expect.yml` says which of three
things the files of a case are, and a case is only as good as its weakest
file:

| `origin` | The files are | Counts towards `verified` |
|---|---|---|
| `recorded` (the default) | Printed by a device of this platform and recorded: the ntc-templates corpus, a device you ran the command on. | yes |
| `documented` | A sample printed in the vendor's own documentation, copied as it stands there. `SOURCE.md` must give the page's address. | no |
| `synthetic` | Written by hand from a documented format, or printed by something that is not the platform — Nocturne's simulator included. (`synthetic: true` is the older spelling.) | no |

A documented sample is worth having — it is the vendor's own account of the
format — but it is not a recording: it has been through an editor and a
typesetter, nobody can say which release printed it, and samples that have
lost their indentation or gained a typing error are easy to find. Never call
anything `recorded` that was not.

A case may also expect the read to **fail** (`problems:` with `code: failed`
and the text the message must contain, and `qos: {}` under `kinds`): that is
how a profile's refusals are tested. Such a case proves the failure is
reported; it does not count as covering the kind.

## Maturity: how far to trust a profile

| `maturity` | What it claims |
|---|---|
| `verified` | Commands, prompts and parsers are checked against recorded output of the real platform by this repository's tests. Reserved for built-in profiles; a kind whose only captures are `synthetic: true` does not count. |
| `community` | Written from the vendor's documentation and other tools' definitions, and sound as far as that goes — but not yet checked against a device. |
| `experimental` | A draft. |

`community` and `experimental` profiles never get write access by default,
and the UI says which you are using. Be honest: a wrong `verified` is worse
than an honest `experimental`, because somebody will trust it at two in the
morning.

`maturity` and `unverified` speak for what a profile reads over the command
line. The `snmp` block is covered by neither: say in a comment above it what
it was written from (the MIB, its revision or the date you read it) and
what, if anything, it has been read from. A `verified` profile whose block
has never met a device says that in its first sentence.

### One read that has not met a real device: `unverified`

Sometimes a profile has earned `verified` for everything it does and then
gains one more read for which no recording exists — the vendor documents the
command, nobody has a device to run it on. Lowering the whole profile to
`community` would take write access away from a platform that has earned it,
and leaving it `verified` would be a lie about that one read. So the profile
says exactly what is true:

```yaml
# profile
id: example_unverified
name: Example (one unverified read)
description: A profile that says which of its reads nobody has seen work on real hardware.
maturity: community
unverified: [qos]
policy: {read_only: ['^show\s+\S']}
collect:
  qos:
    - command: show policy-map interface
      parser: {regex: '(?m)^\s+Class-map: (?P<class>\S+)'}
      map: {class: class, direction: "'out'"}
```

What follows from it:

* Data collected for a listed kind is marked — `collect.get` and
  `collect.status` carry `unverified: true` on it, `profiles.list` lists the
  kinds — and every screen that shows it says the read has not been checked
  against a real device of that platform.
* The profile test accepts documented and synthetic captures for a listed
  kind, and insists on at least one that the read succeeds on.
* **The test fails as soon as a `recorded` capture covers a kind that is
  still listed.** The caveat comes off the day a recording arrives, in the
  same change — not whenever somebody remembers.

The two radio kinds are labelled in the `radio:` section, per stack and role,
and not here: see [`radio`](#radio-the-radio-stacks).

`cisco_ios` and `mikrotik_routeros` list `qos`. If you have such a device,
recording the command is read-only and takes a minute;
`crates/nocturne-drivers/tests/profiles/<id>/captures/SOURCE.md` says how to
anonymise and cite it.

## Checklist for a new profile

- [ ] `id`, `name`, `vendor`, `os`, `description` filled in; `maturity` honest.
- [ ] Prompt patterns tried against real prompts **and** against a real
      `show running-config`, counting false positives.
- [ ] `init` turns paging off; a `pager` is there for when it is refused.
- [ ] Error patterns catch what the device says when it refuses, and leave
      alone the output that merely sounds alarming.
- [ ] Every read-only command a NOC engineer uses daily classifies as
      read-only; nothing that changes state does. Destructive commands are in
      `dangerous`; commands that take the device off the air while they run
      without changing anything (a radio survey) are in `disruptive`.
- [ ] Whatever never ends, floods, writes a file or shows a key is no read,
      and `policy.change` says what would be one.
- [ ] `policy.line` says what the maker's documents say about `|`, `;`, `>`,
      brackets and quotation marks, and every filter that writes, mails or
      runs something is named with `does` or left out.
- [ ] `config.save` is filled in, or `saves_itself` says why it is empty.
- [ ] `config.computed` is `false`, with a `computed_why`, unless what Nocturne
      works out for this platform was applied to a real device and the
      configuration read back afterwards.
- [ ] `config.ordered` names every list the device works through in order.
- [ ] `config.ignore` makes two fetches of an untouched device compare equal.
- [ ] `config.guard` is filled in, or its absence is explained in a comment.
- [ ] `operations.host_key` names the command that prints the device's own SSH
      key, where there is one.
- [ ] Each collector checked against real output of several devices — a
      stack, a chassis, a port that is down, a sub-interface, an interface
      with no address, a VRF.
- [ ] Units: speeds in bits per second, uptime in seconds, memory in bytes,
      MAC addresses normalised, masks as prefix lengths.
- [ ] Nothing is invented anywhere: a field the device does not print is left
      out.
- [ ] Test data under `tests/profiles/<id>/`, with `SOURCE.md` saying where
      every capture came from, and `origin:` saying what it is. Nothing that
      was not recorded from a device is called a recording.
- [ ] A radio listing asks for the properties it maps and no others, and
      `absent` says how the device answers when it has no such menu.
- [ ] A read with no recording behind it is listed under `unverified`.

## Cameras and recorders: a make is a file

A camera has no command line. It is asked over HTTP, and every maker asks
another way: one wants `GET` with the setting in the address, the next a `PUT`
of a whole JSON document, a third XML. What they say is the same, and Nocturne
has one word for it (`video.main.fps`, `time.zone.offset_min`). A file with a
`kind` is the dictionary between the two: how this maker is asked, and what the
answers mean.

Eleven such files ship: the open standard (`onvif_camera`, `onvif_recorder`
over `_onvif_device`), Dahua (`dahua_camera`, `dahua_recorder` over `_dahua`),
Uniview, Hikvision, and `rtsp_camera` for a camera of which nothing is known
but the address of its picture. **None of them has met a camera in our hands.**
They were written from what the makers and the standard publish, and every
request says which.

**What works today:** the files are loaded and checked, their requests are
written and the answers read, here and in the tests. The part that opens the
connection to a camera is not in Nocturne yet; until it is, such a
device is an address with a type, and no request of its file is sent.

You write a twelfth without a line of Rust: 50 to 200 lines of YAML. What you
get for it:

| You write | Nocturne can |
|---|---|
| `streams` | show the picture, and test it |
| `reads` | say what model it is, what its clock says, what its card holds |
| `settings` | show a setting, compare it over forty cameras, change it through the change engine with a way back |
| `operations` | restart it, change its password |
| `use` | turn it, light its lamp |
| `events`, `recordings`, `channels` | hear what it reports, find film, know which camera hangs on which channel of a recorder |

Every block but the first lines is optional, and what is missing falls back to
the open standard if you extend `onvif_camera`.

Before you begin:

* **Write from a document**, from the standard, or from what your own camera
  answers you. Put the source beside each request: `from: doc`, `std` or
  `seen`. Do not take a maker's program apart, and do not copy its texts.
* **No password stands in a file**: no factory login, no list of common ones.
  `first_login: none` says that the person who installs it sets one.
* **Say what you do not know.** `assumed: true` beside a number that is a
  careful guess, `from: seen` beside what no maker publishes.

### Step 1 — the picture

The smallest file that is good for something: where the picture is, and after
how many wrong logins the camera shuts the door. Without a document for the
second, guess low and say so.

```yaml
# profile
id: acme_cube
name: Acme Cube
vendor: Acme
kind: camera
description: A make that does not exist, to show how one is written.
maturity: experimental

detect: {identity: {speaks: rtsp, kind: [camera]}}

api:
  ports: {rtsp: 554}
  login: {ways: [digest], lock: {tries: 3, minutes: 30, locks: [account], assumed: true}}

streams:
  main:  [{rtsp: "/live/1"}]
  light: [{rtsp: "/live/2"}]
```

`kind` is `camera`, `recorder`, `encoder` or `intercom`. `detect.identity` says
when this file is chosen for a device that was found: `builder` names a maker
of the identification packs, `speaks` a language (`onvif`, `rtsp`) when the
maker is not known there. A file that names a builder stands before one that
names a language.

The address is written without a login, always. Nocturne signs in when it
opens the picture, with the login from the vault.

### Step 2 — asking, and reading the answer

Three things come together. A **request** is a line with a name, a class and a
source. The **policy** says the class a second time, as a pattern over the
finished line: the request with its placeholders filled. Both must agree, or
the file does not load. A **read** says what stands where in the answer.

```yaml
# profile
id: acme_cube
name: Acme Cube
vendor: Acme
kind: camera
description: A make that does not exist, to show how one is written.
maturity: experimental

detect: {identity: {speaks: rtsp, kind: [camera]}}

values:
  doc: {is: '^[a-z]{1,20}$', like: about}

policy:
  read_only: ['^GET /v1/settings\?of=[a-z]+$']

api:
  schemes: [https, http]
  ports: {https: 443, http: 80, rtsp: 554}
  login:
    ways: [digest]
    refused: [401]
    lock: {tries: 5, minutes: 10, locks: [account]}
  dialect:
    answers: json
    done: {ok: true}
    absent: {status: [404]}
  requests:
    ask: {get: "/v1/settings?of={doc}", class: read, from: doc}

reads:
  facts:
    - {request: ask, with: {doc: about}, map: {model: type, serial: serial, os_version: software, mac: {at: mac, form: mac}}}
  clock:
    - {request: ask, with: {doc: clock}, map: {now: {at: now, form: device_local}}}
  storage:
    - {request: ask, with: {doc: card}, rows: "cards[*]", optional: true,
       map: {name: slot, total_mb: size, state: {at: health, as: {good: ok, bad: failed}}}}

streams:
  main:  [{rtsp: "/live/1"}]
  light: [{rtsp: "/live/2"}]
```

The camera is asked for `about` and answers

```json answer acme_cube.ask.about
{"ok": true, "type": "Cube 4K", "serial": "AC-000123", "software": "2.1.0", "mac": "00-00-5E-00-53-01"}
```

and `reads.facts` makes of it

```json gives acme_cube.facts
{"model": "Cube 4K", "serial": "AC-000123", "os_version": "2.1.0", "mac": "00:00:5e:00:53:01"}
```

What is not in the answer is left out of the row. A word that is in no row of a
table (`health: worn`) is shown as the camera said it, in quotes, and is never
taken for one of ours:

```json answer acme_cube.ask.card
{"ok": true, "cards": [{"slot": "A", "size": 122880, "health": "ok"}, {"slot": "B", "size": 122880, "health": "worn"}]}
```

```json gives acme_cube.storage
[{"name": "A", "total_mb": 122880, "state": "good"}, {"name": "B", "total_mb": 122880, "state": {"says": "worn"}}]
```

Look twice at three lines of `dialect`. `done` says what a **good** answer
holds: many cameras send `200 OK` with the error inside. `absent` says how a
camera tells that it does not have something: only then is the next way tried,
and never after a refusal or silence. And `login.refused` is the status after
which Nocturne stops asking: three wrong passwords in a row lock a camera for
everybody. So a login that was refused once is not offered again until a person
chooses another one or says *try again*.
A login page, or an answer in another maker's words, is an error and never an
empty list, even with status 200.
Without any `done` the status alone decides whether an order was carried out, so
leave it out only where you know that this maker never hides an error.

### Step 3 — settings, and what it can do

```yaml
# profile
id: acme_cube
name: Acme Cube
vendor: Acme
kind: camera
description: A make that does not exist, to show how one is written.
maturity: experimental

detect: {identity: {speaks: rtsp, kind: [camera]}}

new:    {address: 192.0.2.10, dhcp: true, first_login: none, password: {min: 8, max: 20, kinds: 2, of: [letters, digits, signs], never: "&\""}}
forgot: ["Hold the button beside the card for ten seconds while the lamp is red."]
page:   {path: /, needs: "Any browser."}
says:   {video.light: [Second picture], video.main.key_every: [Key distance]}

values:
  doc:   {is: '^[a-z]{1,20}$', like: about}
  code:  {is: '^[0-9]$', like: "1", number: true}
  num:   {is: '^-?[0-9]{1,3}$', like: "5", number: true}
  user:  {is: '^[A-Za-z0-9_]{1,20}$', like: guard}

policy:
  read_only: ['^GET /v1/settings\?of=[a-z]+$']
  use:
    - {line: '^POST /v1/turn$', field: order, is: [1, 2, 3, 4, 9]}
    - '^GET /v1/picture\?lens=[0-9]{1,4}$'

api:
  schemes: [https, http]
  ports: {https: 443, http: 80, rtsp: 554}
  login:
    ways: [digest]
    onvif_accounts: own
    refused: [401]
    not_allowed: [403]
    lock: {tries: 5, minutes: 10, locks: [account]}
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 512}
  channel: {asks_from: 1, tells_from: 1}
  dialect:
    answers: json
    done: {ok: true}
    absent: {status: [404]}
  secrets: ['(?i)(password|key)$']
  store: {read: ask, write: tell, whole: false}
  requests:
    ask:      {get: "/v1/settings?of={doc}", class: read, may_hold_secrets: true, from: doc}
    tell:     {post: "/v1/settings?{pairs}", class: change, hide: [pairs], from: doc}
    turn:     {post: /v1/turn, json: {order: "{code}", fast: "{num:pan}"}, class: use, from: doc}
    picture:  {get: "/v1/picture?lens={channel}", class: use, answer: jpeg, from: doc}
    restart:  {post: /v1/restart, class: disruptive, from: doc}
    password: {post: /v1/login, json: {who: "{user}", old: "{secret:old}", new: "{secret:new}"}, class: change, hide: [secret:old, secret:new], from: doc}

reads:
  facts:
    - {request: ask, with: {doc: about}, map: {model: type, serial: serial, os_version: software, mac: {at: mac, form: mac}}}
  clock:
    - {request: ask, with: {doc: clock}, map: {now: {at: now, form: device_local}}}
  video_limits:
    - {request: ask, with: {doc: can}, rows: "pictures[*]", map: {stream: {at: number, as: {main: 1, light: 2}}, codecs: {at: "codecs[*]", as: {h264: avc, h265: hevc}}, sizes: "sizes[*]", fps_max: fps}}

settings:
  name.device:  [{doc: about, keys: {text: name}}]
  name.channel: [{doc: lenses, base: "lens[{index}]", keys: {text: name}}]
  time.zone:    [{doc: clock, keys: {offset_min: zone}}]
  time.source:
    - {doc: clock, keys: {kind: {at: sync, as: {ntp: server, manual: none}}, server: server, every_min: {at: every_s, scale: 60}}, then: {answer_may_be_lost: true}}
  video.main:
    - doc: pictures
      base: "lens[{index}].big"
      keys: {codec: {at: codec, as: {h264: avc, h265: hevc}}, width: w, height: h, fps: fps, kbps: rate}
      limits: video_limits
      then: {breaks_streams: true}
  picture.look: [{doc: look, base: "lens[{index}]", keys: {brightness: {at: light, scale: [0, 255]}, contrast: {at: contrast, scale: [0, 255]}}}]
  picture.turn: [{doc: look, base: "lens[{index}]", keys: {turn: {at: [mirror, flip], as: {none: [0, 0], mirror: [1, 0], flip: [0, 1], half: [1, 1]}}}}]

operations:
  restart:  {ways: [{request: restart}], back_within_s: 90, assumed: true, way_back: none_needed}
  password: {ways: [{request: password}], way_back: old_password, then_try: [web, rtsp]}

streams:
  main:  [{rtsp: "/live/1"}]
  light: [{rtsp: "/live/2"}]
  still: [{request: picture}]

use:
  move: [{request: turn, codes: {left: 1, right: 2, up: 3, down: 4}, range: [1, 9], stops_itself: false}]
  stop: [{request: turn, with: {pan: 0}, codes: {move: 9}}]

limits: {streams: 4, films: 1, assumed: true}
```

One line of it, from both sides. The camera says of its look

```json answer acme_cube.ask.look
{"ok": true, "lens": [{"light": 128, "contrast": 102, "mirror": 1, "flip": 1, "fog": 7}]}
```

which is, in our words,

```json gives acme_cube.picture.look
{"brightness": 50, "contrast": 40}
```

```json gives acme_cube.picture.turn
{"turn": "half"}
```

And what it offers for its first picture, which is what may be chosen for
`video.main`:

```json answer acme_cube.ask.can
{"ok": true, "pictures": [{"number": 1, "codecs": ["avc", "hevc"], "sizes": ["1920x1080", "3840x2160"], "fps": 25}]}
```

```json gives acme_cube.video_limits
[{"stream": "main", "codecs": ["h264", "h265"], "sizes": ["1920x1080", "3840x2160"], "fps_max": 25}]
```

When somebody sets the brightness to 60, Nocturne reads the document again,
sends `lens[0].light=153` and nothing else, and reads it a third time to see
whether it holds. With `store.whole: true` (Uniview, Hikvision) the whole
document goes back with that one field changed and `fog` as it was. **A field
that was not in the answer is never written**, so a camera without `contrast`
is not sent one.

* **A table must work backwards.** `as` is read from right to left and written
  from left to right. Two words of ours for one of theirs is refused: nobody
  could say which was set.
* **`then` is what the person is told before.** `breaks_streams`: the picture
  goes away for a moment. `cuts_off`: the camera is afterwards at another
  address. `needs_restart`: written now, works after a restart, and the restart
  becomes a step of the same plan.
* **Every operation says its way back**, also if that is `none`.
* **A movement that does not end by itself** (`stops_itself: false`) needs a
  `stop`. It is sent when the button is let go, and nobody is asked anything
  then: what the order needs, the file says (`with: {pan: 0}`). Without one
  that goes the same way, by the maker's own requests or by the standard, the
  file does not load.

### Step 4 — a recorder

A recorder is a file of its own. Most of it is the camera's, so it extends
that; what differs stands before what the parent has.

```yaml
# profile
id: acme_keeper
name: Acme Keeper
vendor: Acme
kind: recorder
description: The recorder of the make that does not exist.
maturity: experimental

detect: {identity: {speaks: onvif, kind: [recorder]}}

values:
  doc:    {is: '^[a-z]{1,20}$', like: about}
  code:   {is: '^[0-9]$', like: "1", number: true}
  num:    {is: '^-?[0-9]{1,6}$', like: "5", number: true}
  path:   {is: '^[A-Za-z0-9/_.-]{1,200}$', like: disk1/0001.mp4}
  time:   {is: '^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$', like: "2026-12-25 08:00:00"}

policy:
  read_only:
    - '^GET /v1/settings\?of=[a-z]+$'
    - '^GET /v1/film\?lens=[0-9]{1,4}&after=[0-9A-F%-]+&before=[0-9A-F%-]+&skip=[0-9]{1,6}$'
    - '^GET /v1/reports$'
  use:
    - '^GET /v1/film/[A-Za-z0-9/_.-]+$'

api:
  schemes: [https]
  ports: {https: 443, rtsp: 554}
  login: {ways: [digest], refused: [401], lock: {tries: 5, minutes: 10, locks: [account], assumed: true}}
  channel: {asks_from: 1, tells_from: 0}
  dialect: {answers: json, done: {ok: true}, absent: {status: [404]}}
  requests:
    ask:     {get: "/v1/settings?of={doc}", class: read, from: doc}
    film:    {get: "/v1/film?lens={channel}&after={time:from}&before={time:to}&skip={num:offset}", class: read, from: doc}
    fetch:   {get: "/v1/film/{path}", class: use, answer: file, from: doc}
    reports: {get: /v1/reports, class: read, from: seen}

reads:
  facts:
    - {request: ask, with: {doc: about}, map: {model: type, serial: serial, os_version: software}}

channels:
  steps:
    - {request: ask, with: {doc: cameras}, rows: "cameras[*]", map: {index: number, name: name, address: host, state: status, why: error}}
  states:  {here: [online], gone: [offline], nothing: [unused]}
  reasons: {wrong_login: [bad_password], unreachable: [timeout, no_route]}
  own_network: {addresses: 10.1.1.0/24, says_port: false}

events:
  - request: reports
    read: multipart_xml
    map: {what: kind, state: {at: phase, as: {start: begin, stop: end}}, channel: lens, at: time}
    beat: {alive: begin}
    beat_s: 10
    names: {MotionSeen: motion, CableGone: link_lost}

recordings:
  - {find: film, rows: "films[*]", clock: device_local, read_until: found_none, map: {from: begins, to: ends, path: file, bytes: size}, fetch: fetch, container: mp4}

streams:
  main:     [{rtsp: "/lens{channel}/big"}]
  light:    [{rtsp: "/lens{channel}/small"}]
  playback: [{rtsp: "/lens{channel}/film?at={from}", clock: device_local, format: "%Y%m%dT%H%M%S", speed: scale}]

limits: {streams: 8, films: 2, assumed: true}
```

The policy is held against the finished line, where a space is `%20` and a colon
`%3A`: hence `[0-9A-F%-]+` for a time.

`asks_from` and `tells_from` are where cameras go wrong most often: this one
wants the first camera as 1 and calls it 0 in its answers. Ours always begin at
1:

```json answer acme_keeper.ask.cameras
{"ok": true, "cameras": [{"number": 0, "name": "Gate", "host": "10.1.1.2", "status": "online"}, {"number": 1, "name": "Yard", "host": "10.1.1.3", "status": "offline", "error": "bad_password"}]}
```

```json gives acme_keeper.channels
[{"index": 1, "name": "Gate", "address": "10.1.1.2", "state": "here"}, {"index": 2, "name": "Yard", "address": "10.1.1.3", "state": "gone", "why": "wrong_login"}]
```

### Every key

A key that is not here does not load. `<path>` is a place in the answer:
`Network.eth0.Address`, `list[*]` for each of a list, `list[0]` for one, `{*}`
for the number of the row itself. `{index}`, `{channel}`, `{set}` and `{slot}`
may stand in it. Of XML only the local names count, and the name of the
outermost element stands before no path.

**At the top**: `id`, `name`, `vendor`, `kind`, `extends`, `maturity`,
`description` as above and as in every profile, and

| Key | Meaning |
|---|---|
| `detect.identity` | `builder` (a maker of the identification packs) or `speaks` (`onvif`, `rtsp`), and `kind`, a list |
| `proven` | The recordings of real devices that prove lines of this file. Empty in a file of your own. |
| `new` | `address` and `dhcp` from the works; `first_login` (`none`, `printed`); `password`: `min`, `max`, `kinds` (how many kinds of signs at least), `of` (`letters`, `digits`, `signs`), `never` (signs it does not take); `first_password`: `way` (`page`, `request`), `watch` (`finder` of the packs, its `field`, the value it `becomes` once a password is set), `by_itself` |
| `forgot` | The maker's own way after a forgotten password, one step a line. `{clock}` is what the device's clock says. |
| `page` | The `path` of its own page, and what it `needs`. |
| `says` | For a word of ours the maker's: for the search box and the hints. |
| `values` | What may stand in a request. `is`: a pattern over the whole text, from `^` to `$`. `like`: an example, tried when the file is loaded. `number: true`: written into JSON as a number. |
| `policy` | `read_only` and `use`: patterns over the finished line, `GET /path?query`. A `use` may be `{line, field, is}`: the line, a field of the body, and the values it may have. |
| `limits` | `streams`, `films`, `users` at once; `assumed` |

**`api`**

| Key | Meaning |
|---|---|
| `schemes`, `ports` | `https` and `http` in the order they are tried; `http`, `https`, `rtsp` and `maker` (the port of the maker's own protocol) |
| `login` | `ways`: `digest`, `token`. `basic: ask`: also in clear, after a person agreed. `onvif_accounts`: `same` list for page and standard, or `own`: then nothing of the standard is asked until a login was chosen for it. `refused`, `refused_in_answer`, `not_allowed`, `not_allowed_in_answer`: statuses, or places with values, that mean "wrong login" and "not for this account". `lock`: `tries`, `minutes`, what it `locks` (`account`, `address`), `ask: login.lock` where the device can be asked, `assumed`. `tells_tries_left`: `request`, and in its answer `tries`, `unlock_s`, `locked` (`at`, `as`) |
| `pace` | `at_once` requests, `gap_ms` between them, `answer_s` to wait, `answer_kib` at most |
| `channel` | `asks_from`, `tells_from`: 0 or 1, the number of the first camera in a request and in an answer |
| `dialect` | `answers`: `json`, `xml` or `keys` (`name=value` lines; such a make may answer in the other two as well). `strip`: what stands before every name (`table.`). `inside`: the place under which everything lies. `done`, `refused`: a pattern over the text, or places with values. `absent`: `status`, `codes`, `empty`, `broken`. `restart_needed`: places that say "after a restart". `plain`: signs the maker wants unescaped. `empty_body_needs_length`. `encrypt`: `key` (the request that gives the device's key), `scheme: rsa_pkcs1`, `encoding: base64`, `send_key_as` |
| `secrets` | Patterns over the **names** of fields. What fits is taken out of everything that is shown, kept or recorded. |
| `store` | How settings are kept: the requests that `read` and `write` one document, and whether the `whole` one goes back. |
| `read_only_docs` | Documents known by name only: may be recorded, never written. |
| `requests` | By name. One of `get`, `post`, `put`, `delete` with the line; one of `json`, `xml`, `file` (the name of the part, or `body`); `class`: `read`, `use`, `change`, `disruptive`, `dangerous`; `from`; `login: none`; `answer`: `jpeg`, `file`; its own `done`; `hide`: placeholders that no log may show; `may_hold_secrets` |

**`reads`** and `channels.steps`, by topic:

| Key | Meaning |
|---|---|
| `request` or `onvif` | What is asked; `with` fills its placeholders. A list for `doc` is one request each. |
| `open`, `next`, `close` | A series, with the `token` of the first answer: read until nothing comes, 1,000 rows at most, always closed. |
| `rows`, `map` | Where the rows are, and field by field where ours stands in one. |
| `merge_on` | The field that tells which rows of two reads are the same thing. |
| `set` | Fields that are the same in every row. |
| `clock` | `utc` or `device_local`, for the times in it |
| `login: none` | asked without signing in |
| `optional: true` | not every model has it: nothing is reported as missing |

A field of `map` is a path, or `{at, form, as, scale, upto, after, nothing_when,
from}`. `upto` and `after` cut a text (only here, because it is not written
back); `nothing_when` lists what this maker writes for "nothing".

**`settings`**, by property a list of ways, and `ways` of an operation:

| Key | Meaning |
|---|---|
| `doc`, `base` | A document of `api.store`, and the place in it under which the keys lie. |
| `request`, `read` | Or a request that writes, and the one that reads it back. |
| `onvif` | Or an operation of the standard. |
| `steps` | Or several ways, one after the other. |
| `open`, `task`, `request` | For a firmware: ask for a number, then send the file with it. |
| `keys` | Our field: theirs. |
| `with` | Fields of theirs that go along whenever this is written. |
| `pick` | Which entry of a list: `list`, `inside`, `where`, `where_any`, `nth` |
| `together` | `all`, or the fields that only work if sent in one request |
| `limits` | `video_limits`: a size this device does not offer cannot be chosen |
| `then` | `cuts_off` (`true`, `rtsp`), `needs_restart`, `may_restart`, `breaks_streams`, `answer_may_be_lost` |
| `check` | `within_s`: how long to wait before it is read back |
| `clashes` | In words: what cannot be had at the same time. |
| `when` | `onvif_accounts`, `joins`: this way only for such a device |
| `only: true` | the parent's ways are dropped |

A field of `keys` is a path, or `{at, as, by, which, scale, grid, form,
line_break, only, min, max, from}`:

| Key | Meaning |
|---|---|
| `at` | A path; several paths, all filled from one row of `as`; or words with a path each, of which `by` (another field of ours) or `which` (`at`, `as`: a field of theirs) chooses one. |
| `scale: 60` | theirs is ours times 60 |
| `scale: [0, 255]` | our 0 to 100 laid upon theirs |
| `grid: 8192` | our 0 to 1 laid upon 0 to that number |
| `line_break` | the sign this maker writes for a new line |
| `only: address` | it takes no name there, only an address |
| `min`, `max` | what the maker allows |

`form` is one of `mask` (`255.255.252.0`), `bit` (0 and 1), `mac`, `epoch`,
`iso`, `device_local`, `gmt_text` (`GMT+05:45`), `posix_zone` and `posix_summer`
(one half of one text, there our field is called `all`), `rows_18x22`,
`packbits_22x18`, `hex_18x22` (where motion is looked for), `week_lines` with
`line`, `days`, `kinds`, and `week_objects` with `day`, `days`, `slots`, `from`,
`to`, `count`, `kinds`. In a read also `list`, `sizes` and `range`.

**`operations`**: `ways`, `only`, `by_hand` (what a person does where no request
is known), `keeps` (`address`, `accounts`), `way_back` (another operation,
`old_password`, `old_position`, `settings_copy`, `none_needed`, `none`),
`evidence` (what is not known, in words), `back_within_s`, `takes_min`,
`assumed`, `becomes: new`, `then_try` (`web`, `rtsp`, `onvif`), and `watch`:
`request`, `pick`, `state`, `percent`, the states that are `good`, `has_it`,
`ask_again`, `bad`, and what one of them `says`.

**`streams`**: `main`, `light`, `third`, `still`, `together`, `playback`, each a
list of ways: `rtsp` with a path; `ask` with the request that gives the address
`at` a place; `onvif`; or `request` for a picture, which may `needs` a setting.
`playback` has a `clock`, a `format` (`epoch`, or a pattern like
`%Y%m%dT%H%M%S`) and a `speed` (`scale`, `reopen`).

**`use`**: `request`, `onvif` or `rtsp_back`; `code`, or `codes` by word; `args`,
what goes into `{num:1}` to `{num:4}`; `range`, the speeds it knows; `grid`;
`stops_itself`; `always_send_both`; what is added to `start` and `stop`; `state`
and `can`, each a `request` and where in its answer (`at`); `ask_each_time`;
`rows` and `map` for a list; `codec` and `rate` of the sound.

**`events`**: `onvif: PullPoint`, beside it only `names` for topics that this
maker adds to the standard's (`{RuleEngine/MyRuleDetector/PeopleDetect: person}`,
with or without prefixes); or a `request` whose answer never ends:
`read` (`multipart_lines`, `multipart_xml`), `map` (`what`, `state`, `channel`,
`at`), `names` (theirs: ours), `beat` (what only means "still here") and
`beat_s`.

**`recordings`**: `find`, or `open`, `start`, `next`, `close` with a `token`;
`rows`, `map`, `clock`, `sorted`; `read_until` (`found_none`, `first_row_again`,
or `at` a place while it is `not` a value); `days` (`request`, `at`, `as`);
`fetch`, `fetch_span`, `container`; `onvif: FindRecordings`; or `search`: `by`
(`words`, `plate`, `colour`, `text`), `request`, `with`, `rows`, `map`, `clock`.

**`channels`**: `steps`, `states`, `reasons`, `power`, `says_state`, and
`own_network` (`addresses`, `says_port`) for the cameras on a recorder's own
ports.

### What the program fills in

| Placeholder | Is |
|---|---|
| `{channel}`, `{index}` | the lens, from `asks_from`; the same from 0 |
| `{set}`, `{slot}` | 0 day, 1 night, 2 normal; which of several texts or masks, from 0 |
| `{doc}` | the document |
| `{pairs}` | `name=value` for every field that changes |
| `{thing}` | the whole document as just read, with the change in it |
| `{secret:new}`, `{secret:old}`, `{secret:manager}`, `{secret:camera}` | out of the vault, while it is being sent |
| `{user}`, `{user:manager}`, `{group}`, `{level}` | the account |
| `{code}`, `{num:1}` … `{num:4}` | from `code`, `codes` and `args` |
| `{token}`, `{task}`, `{path}` | what an earlier answer said, never what somebody typed |
| `{uuid}` | a new number for every search |
| `{host}`, `{port:http}`, `{port:rtsp}`, `{port:maker}` | the camera that joins a recorder |
| `{typed:main}`, `{typed:light}` | an address a person typed, in `streams` |
| `{from}`, `{to}` | the span, in `streams.playback`, by its `clock` and `format` |
| `{<value>:<argument>}` | any other: written as `values.<value>` allows, filled by the caller or by `with`: `{num:pan}`, `{time:from}`, `{num:offset}` (where the next page begins) |

You write each sign as it is. Nocturne encodes it for where it stands, in a
line, in JSON or in XML: a camera called `Gate & yard` arrives with that name.
`12345678` stays a text unless the value says `number: true`.

### The common words

A word that is not here does not load either. Numbers are 0 to 100 and places
on the picture 0 to 1 from the upper left, in every make.

**Settings**, with their fields. A `*`: one for each lens. In brackets the words
it may be. `DAY` is `sun` to `sat`, `WEEK` is `first`, `second`, `third`,
`fourth` or `last` of the month.

```
name.device              text
name.channel*            text
text.name*               enabled left top
text.clock*              enabled left top week_day
text.own*                enabled text left top
network.ipv4             dhcp address prefix gateway dns1 dns2
network.behind*          dhcp address prefix gateway
network.ports            http https rtsp
network.https            enabled
network.ssh              enabled
network.telnet           enabled
network.upnp             enabled
network.cloud            enabled
network.phone_app        enabled
network.lldp             enabled
network.search           enabled
network.safe_login       enabled
network.onvif            enabled login
network.snmp             enabled version(v1|v2c|v3)
network.allow            enabled kind(only|never) only never
login.lock               enabled tries minutes forgets_s
time.source              kind(ntp|manual) server port every_min
time.zone                offset_min
time.now                 now
time.summer              enabled shift_min from_month from_week(WEEK) from_day(DAY) from_hour
                         to_month to_week(WEEK) to_day(DAY) to_hour
video.main*              enabled codec(h264|h265|mjpeg|mpeg4) width height fps kbps rate(cbr|vbr)
                         quality key_every sound
video.light*             enabled codec(h264|h265|mjpeg|mpeg4) width height fps kbps rate(cbr|vbr)
                         quality key_every sound
video.third*             enabled codec(h264|h265|mjpeg|mpeg4) width height fps kbps rate(cbr|vbr)
                         quality key_every sound
video.smart*             main light
video.hz                 hz
still.allowed*           enabled
picture.look*            brightness contrast saturation hue gamma
picture.sharp*           sharpness noise
picture.white*           mode(auto|indoor|outdoor|natural|street|manual) red blue
picture.exposure*        mode(auto|manual) shortest_ms longest_ms gain_max
picture.backlight*       mode(none|blc|wdr|hlc|auto) level
picture.hz*              hz
picture.daynight*        mode(auto|colour|bw|by_input) delay_s
picture.lamps*           enabled kind(white|infrared|laser) mode(auto|none|manual|soft|always) level
picture.set*             mode(fixed|by_clock|by_light) set(day|night|normal)
picture.hours*           week
picture.turn*            turn(none|mirror|flip|half|right|left)
picture.masks*           enabled left top right bottom
motion*                  enabled sensitivity area
motion.week*             enabled week
motion.smart*            enabled people vehicles sensitivity
covered*                 enabled sensitivity
record.week*             week enabled before_s after_s
record.mode*             mode(by_plan|always|never)
record.fill_in*          enabled send_later
record.keep              overwrite days
upkeep.weekly_restart    day(never|sun|mon|tue|wed|thu|fri|sat|daily) hour minute
```

An address is an address, `enabled`, `dhcp`, `login`, `sound`, `people`, `vehicles`,
`send_later` and `overwrite` are yes or no; a zone is minutes from UTC, a rate
kbit/s. A `week` is a list of pieces, `{day, from, to, kinds}` with `kinds` of
`always`, `motion`, `alarm`, `motion_and_alarm`, `motion_or_alarm`. An `area` is
18 rows of 22 signs, `1` where motion is looked for. `text.name`, `text.clock`
and `text.own` are what is written into the picture.

**Readings**, one row for `facts`, `clock`, `network` and `lens`, else one for
each thing. A reading names only what is not a setting: those are read by their
own ways.

```
facts                    hostname model serial os_version maker mac hardware built type_number
clock                    now
network                  mbps up
video_limits             stream(main|light|third) codecs sizes kbps fps_max
lens                     motor_focus masks focus zoom
storage                  name state(good|bad|unformatted|asleep|starting) total_mb used_mb free_mb
                         maker failed
accounts                 name group
sessions                 name from with since
recording                index recording
log                      at what who text
channels                 index name address serial mac model firmware maker by enabled own_port
                         power state why
recordings               from to kinds path bytes
```

**The rest**

```
operations               restart defaults factory picture_normal format film_lock firmware
                         camera_firmware password onvif_password account_add account_remove
                         preset_save preset_remove channel_add channel_remove channel_password
use                      move stop goto presets centre focus focus_auto iris patrol lamp heater
                         siren wiper relay talk key_picture
streams                  main light third still together playback
events                   motion person vehicle line zone covered turned no_signal input sound
                         no_disk disk_failed disk_full login_refused link_lost address_twice
channels.states          here gone trying nothing asleep
channels.reasons         fine trying wrong_login refused_unknown unreachable new_camera no_stream
                         no_power too_much weak_password address_twice
channels.power           good too_little overloaded needs_none
```

What the caller tells with a use, for `{num:…}` and `args`: `move` `pan`, `tilt`,
`zoom` (−1 to 1, laid upon `range`) and `seconds`; `goto` `preset`; `centre` `x1`,
`y1`, `x2`, `y2`; `focus` `focus` and `zoom`; `patrol` `patrol`; `relay` `output`.
The words of `codes`: for `move` `left`, `right`, `up`, `down`, `up_left`,
`up_right`, `down_left`, `down_right`, `nearer`, `wider`; for `focus` `near`, `far`;
for `iris` `open`, `close`, each also with `_stop`; for what is switched `start` and
`stop`; for `stop` `move`, `nearer`, `wider`; for `key_picture` `main`, `light`, `third`.

Of the standard a file may name these, and the loader says what each one sets:
`GetServices`, `GetDeviceInformation`, `GetSystemDateAndTime`, `GetHostname`,
`GetNetworkInterfaces`, `GetNetworkDefaultGateway`, `GetNetworkProtocols`,
`GetDNS`, `GetNTP`, `GetDiscoveryMode`, `GetIPAddressFilter`, `GetUsers`,
`GetProfiles`, `GetVideoSources`, `GetVideoSourceConfigurations`,
`GetVideoEncoderConfigurations`, `GetVideoEncoderConfigurationOptions`,
`GetOSDs`, `GetMasks`, `GetImagingSettings`, `GetPresets`, `GetStreamUri`,
`GetSnapshotUri`, `GetReplayUri`, `PullPoint`, `FindRecordings`,
`ContinuousMove`, `Stop`, `GotoPreset`, `Move`, `SetRelayOutputState`,
`SetSynchronizationPoint`, `SetHostname`, `SetOSD`, `SetDNS`,
`SetNetworkDefaultGateway`, `SetNetworkInterfaces`, `SetNetworkProtocols`,
`SetIPAddressFilter`, `SetDiscoveryMode`, `SetNTP`, `SetSystemDateAndTime`,
`SetVideoEncoderConfiguration`, `SetImagingSettings`,
`SetVideoSourceConfiguration`, `SetMask`, `SetUser`, `CreateUsers`,
`DeleteUsers`, `SetPreset`, `RemovePreset`, `SystemReboot`,
`SetSystemFactoryDefault`, `StartFirmwareUpgrade`.

### What does not load, and why

Each of these would harm somebody later, so it is refused at once, with the
place in the file. All of a file's mistakes are told together.

1. A key that is not in this chapter, or one that YAML readers turn into yes or
   no (`on`, `off`, `y`).
2. A request that is named and not written, or written and named nowhere; one of
   the wrong class for its place; a `done` with nothing in it, which would take
   every answer for success; a `move` that nothing stops.
3. A `read` or `use` that the policy does not know as one, and a `change` that
   it would let through.
4. A placeholder without a pattern or without a source; an example that does not
   fit its pattern.
5. A setting that cannot be read back; an operation that does not say its way
   back.
6. A table that cannot be read backwards.
7. A setting on a document known by name only, also where a request that changes
   something names it in its line or its body, or a field of a setting begins
   with its name.
8. A secret that is not on the `hide` list of its request; answers that may hold
   secrets, in a file without patterns that take them out; a login in an
   address; a `page` that is not on the device itself.
9. The standard's calls for accounts without `when: {onvif_accounts: same}` or
   `own`: with two lists of accounts they change the wrong password and report
   success.
10. `limits` that nothing reads; a maker or finder nobody knows.
11. `proven` without the recording.
12. A pattern that does not hold the whole text; a `read` or a `use` that does
    something like `set`, `reboot`, `delete`, `modify`, `clear` or `shutdown`,
    whether the word stands in the path, behind `action`, `code`, `method`,
    `cmd`, `command`, `op`, `operation` or `function`, or in the body; a `read`
    that goes out with `put` or `delete`; the question that makes a
    recorder answer the password of each of its cameras, in any class, in the
    line or in the body; a line
    with a blank, a control sign, `@`, `#` or a backslash in it, and `;` among
    the signs left `plain`.

The third and the last are there because two makes write with `GET`: the verb
proves nothing. The last is looked at again when a request is about to go out,
with everything filled in: a value cannot turn a question into an order, add a
second argument, or lead to another path with `..`. A text somebody typed goes
out as it was typed, blanks included, or it does not go out.

### One file over another

For files with a `kind` the rules of `extends` hold, with four differences:
`detect`, `proven` and `description` are not inherited, like `maturity`; the ways
of a child (in `settings`, `streams`, `use`, `operations`, `events`,
`recordings`) stand **before** the parent's and do not replace them, unless one
says `only: true`; the patterns of `policy` are added to the parent's; and
`login.lock` replaces the parent's whole. A camera does not inherit from a
command line, nor the other way round.

To change one thing of a make for your network, extend the file that ships:

```yaml
# profile
id: uniview_hall
name: Uniview camera, hall 3
kind: camera
extends: uniview_camera
maturity: experimental
description: These have their picture at another path.
detect: {identity: {builder: uniview, kind: [camera]}}
streams:
  main: [{rtsp: "/hall3/video1", only: true}]
```

### Trying it

A file of your own shows every line it can send, by class, before it is used
the first time; read that list. Then begin with a camera nobody needs, and with
the reads.

A file that ships stands in `crates/nocturne-drivers/profiles/` and has one
**documented answer** for each of its requests under
`crates/nocturne-drivers/tests/web/<id>/`: `<request>.txt`, and for the request
of `api.store` one file a document, `<request>/<document>.txt` with `/` written
as `.` and `{channel}` as `channel`. Above an empty line stands where it comes
from, below it the answer:

```
source: LightAPI 3.00, DeviceBasicInfo
mark: doc
status: 200
type: application/json

{"Response": {"ResponseCode": 0, "Data": {}}}
```

`mark` is `doc`, `std` or `seen`, as in the file; `body: hex` if the answer is no
text. The tests read each of them, compare what comes out with
`tests/web/<id>.json`, change every field of every setting on a camera that
keeps what it is told, and read it back:

```
cargo test -p nocturne-drivers web::
```

`NOCTURNE_WRITE_EXPECTED=1` writes `<id>.json` anew. Compare it by eye with the
answers before you hand it in: otherwise it only proves that the code does what
it does. Tables of numbers are written down a second time from the document, in
`src/web/tests/tables.rs`.

### How far to trust a make

| Level | Means | A person reads |
|---|---|---|
| nothing | written after a document or a project | "Not checked against a real camera" |
| worked here | sent, read back and seen to hold on this model with this firmware, in this network | "Worked here", with how many and since when |
| `proven` | a recording of a real device is among the tests, and one of them reads it | no remark |

`maturity` of such a file is `community` or `experimental`. `verified` needs
`proven`, and `proven` needs the recording.

### Checklist for a new make

- [ ] Every request has its source, and every guess says `assumed: true`.
- [ ] The number of wrong logins after which it locks is from a document, or
      guessed low.
- [ ] `dialect.done` was held against an answer that is an error with status
      200.
- [ ] `asks_from` and `tells_from` were checked on a device with more than one
      camera.
- [ ] No class is milder than what the request does, whatever its verb.
- [ ] Passwords travel in a body where the maker lets you, and stand on `hide`.
- [ ] Every settings way names what the person has to know before (`then`).
- [ ] A documented answer for each request; expected values compared by eye.
- [ ] Nothing says it works with a camera that nobody tried.
