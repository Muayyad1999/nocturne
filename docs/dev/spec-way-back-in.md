# Spec: the way back in — a locked vault, and an unknown host key

*What this is: section 11.1 of the completion specification (`spec-completion.md`,
"What using the application showed"), taken out of it on 25 December 2026 when it
was built, and kept true to what was built. It crosses the core (`nocturne-app`:
`vault/`, `connect/hostkeys.rs`), everything that waits for the vault (the
monitor, the log forwarders, configuration backups, schedules and triggers), the
server's command line, the desktop shell and the interface's shell. So the
contract is here, and each part's own document points at it.*

## The two dead ends

**A locked vault.** Set a master password, restart Nocturne, and the vault was
locked for good. Nothing in the interface unlocked it. Settings → Security said
"Locked", offered *Change master password*, and the engine refused that too: "the
credential vault is locked; unlock it before changing the master password". *Lock
now* did the same without a restart. Until somebody called `vault.unlock` by hand
no device could be logged in to, SNMP stopped, and notification channels whose
address is in the vault sent nothing.

**A changed host key.** Replace a switch, or make its keys again, and Nocturne
refuses it, rightly. But `hostkeys.trust` was called by nothing, and the refusal
pointed at a control that did not exist. Under the policy `strict` no new device
could ever be reached.

Both are walked through in a browser by `ui/tests/way-back-in.spec.ts`, which
failed on the code before.

## 1. The vault over RPC

| Method | Params → result |
|---|---|
| `vault.state` | `{}` → `VaultStatus` |
| `vault.unlock` | `{password}` → `VaultStatus` |
| `vault.lock` | `{}` → `VaultStatus`. Without a master password there is nothing to lock: `invalid`. Locked already, it answers with the state and does nothing. |
| `vault.set_password` | `{new}` sets the first one; `{current, new}` changes it; `{current, remove: true}` takes it away → `VaultStatus` |

```
VaultStatus { state: "open" | "unlocked" | "locked", problem?: "foreign_key", since: ms }
```

`open` has no master password, `unlocked` has one and is usable. `since` is when it
became what it is. It tells one locking from the next, which is what "carry on
without it" is remembered by. `app.info.vault` stays the plain state.
`problem` is there when no master password would open the vault as things are (below).

**`vault.changed`** `VaultStatus` is published after every change of it. An
interface follows the event. Nothing in the engine may depend on it alone, because
a reader of events that has fallen behind misses some: unattended work waits with
`app.vault().opened().await`, or looks at `is_locked()` each time round.

**What a call says goes nowhere else.** The parameters of `vault.unlock` and
`vault.set_password` are read by hand, not derived: what serde says about a value it
cannot use quotes it, and these are passwords. A name that is not known is refused
(`invalid`) without repeating it, because what stands where a name belongs may be
the password itself. No error, log line, event or audit entry holds anything that
was typed, right or wrong. A wrong password is very often the right one for
something else.

**Taking the password away has to be said.** Any call without `new` used to remove
the master password and answer "ok"; a misspelled name was enough. Now `remove:
true` is the only way, `new` and `remove` together are refused, and so is an empty
`new`, with the sentence that says how. Refusals name their field in
`details.field`: `password`, `current`, `new`, `remove`. The shortest password is 8
characters.

**`vault.set_password` works on a locked vault** for whoever knows the current
password, and leaves it unlocked. That it was opened this way is audited as an
unlocking of its own, also when somebody locked it while the password was being
checked.

**A forgotten password cannot be recovered**, and there is no back door to ask for.
What can be done instead:

* *There is a copy of `vault.key` from before the password was set* (a backup of the
  data folder). Put back in its place, it opens the vault: at the next start, or at
  the next [Unlock], whatever is typed. The key that encrypts the secrets is made
  once and stays the same when a password is set, changed or removed. The other side
  of that: **an old copy of `vault.key` goes on opening every later copy of the
  database**, so whoever sets a master password has to get rid of it.
* *There is none*. Stop Nocturne, move `vault.key` away and start it: it makes a new
  key and starts with an open vault and no master password. Everything that is not a
  secret is still there. Each stored secret answers that it "cannot be decrypted with
  this vault key" until it is entered again.

**The `vault.key` of another vault is refused**: a copy from another installation, or
from before the vault was made anew and its secrets entered again. Taken, it would
open nothing, and what was saved from then on could not be read once the right file
was back. The proof is one stored secret that the key opens, whichever: one that it
does not open proves nothing, because that may be damaged, or left from before the
vault was made anew. A vault with nothing in it takes any key. It is asked of a file
without a master password at the start and at [Unlock], and of one with a master
password after the right one was entered, by `vault.unlock` and `vault.set_password`
alike. The refusal says what to do, changes nothing and is not counted as a wrong
password. At the start the vault stays locked, with an error in the log and
`problem: "foreign_key"`, and the question on the screen says that the file is the
wrong one; the file is never overwritten. With the right file back in its place,
[Unlock] opens the vault without a restart. A key that is made because there is no
file, for a database that holds secrets, leaves a secret of the vault's own
(`vault:made_anew`), by which the next start knows it.

**A power cut while the password is changed** leaves the old key file or the new one,
never half of one: it is written beside the old one, synced, and then renamed. What
such a write left lying (`vault.key.tmp`, which holds the key in the clear when the
password was being taken away) is removed at the next start.

**Errors.** A locked vault and a wrong password both have the code `unauthorized`,
which a device's own "wrong password" has too. What it is, is in `details`:

| `details` | Meaning |
|---|---|
| `{"reason": "vault_locked"}` | Something needed a secret and the vault is locked. Nothing was tried, and it goes on when the vault is open. Every method that needs a credential can answer with it. In Rust: `AppError::vault_locked()`, `is_vault_locked()`. |
| `{"reason": "wrong_password", "retry_in_ms"?}` | A password was tried and is not the master password. `retry_in_ms` says how long the next try will have to wait. |
| `{"reason": "foreign_key"}`, code `conflict` | The `vault.key` that is there belongs to another vault. Nothing was changed. |
| `{"reason": "busy"}`, code `unavailable` | Several passwords are being tried at this moment. |

**Tries are slowed down.** Checking a password costs an Argon2id derivation. That is
slow on purpose, but only as slow as one processor: thirty-two requests at once
would have tried thirty-two passwords in the time of one. So one password is checked
at a time, whichever of the two methods it came through. Three more may wait for
their turn, and any beyond that are turned away (`busy`). After the third wrong one
in a row the *next* check waits 1 s, then 2, 4, 8 and from then on 10 s. The answer
to a wrong one is not held back: somebody who mistyped is told at once, and somebody
who guesses gains nothing by hanging up. The right one, or five minutes without a
wrong one, wipes the slate. The count is the process's: a restart starts it again,
and whoever can restart Nocturne can read `vault.key` and try without it.

**Audit**: `vault.unlock {method}`, `vault.lock`, `vault.wrong_password {method}`,
`vault.set_password {change: "set" | "changed" | "removed" | "unchanged"}`, and
`vault.password_file {file}` for a server that was given it at start. A check runs
to its end and is recorded even when the caller has gone.

## 2. What waits, and goes on by itself

After a start with a master password nothing that needs a stored secret can work
until somebody has typed it, which may be hours. None of it has failed: nothing was
tried. So nothing counts it as a failure, gives up, or needs a restart.

| | While the vault is locked | When it is opened |
|---|---|---|
| **Polling** (monitor) | A device whose SNMP or login is behind the lock is *not known*, not down: no `up` sample, no failure counted, no alert, `reachable: null`. One that answered echoes when it was last seen is still up or down by those. | Every device that was left unasked has a turn within a minute (within seconds when they are few), whatever its interval |
| **Service checks** (monitor) | An SNMP check cannot run, with the code `vault_locked`; the built-in "cannot run" rule leaves it alone | As above |
| **Notices** (monitor) | A notice for a channel whose URL or password is in the vault is kept, one for each alert and channel, also across a restart | Sent, the oldest first, if it is still true: not one that somebody took on or that is over. The end of an outage whose beginning the channel was never told is not announced |
| **The lock itself** (monitor) | After ten minutes one alert, "The vault is locked" (medium), says how many devices and channels stand still. It reaches the channels that need no secret. `monitor.status` says it from the first moment (`vault_locked`) | The alert ends |
| **Log forwarders** (logs) | One that sends over HTTPS holds its batch and says so (`waiting`). Its queue fills up behind it, as with a collector that is away | Goes on where it was |
| **Traps** (logs) | The community of a trap cannot be compared, so none is kept: each is counted as rejected, with this reason, as one from a stranger would be. Syslog is not affected | Kept again, from the next one on |
| **Backup after a change** (config) | A device that reported a change is remembered | Backed up |
| **Schedules and triggers** (automation) | One that would log in to a device behind the lock stays due (`waits_for_vault: true` on its row); one that would not, runs | Runs once, for as long as a missed run is caught up on (`catch_up_within_s`) |
| **The assistant** | Takes no message (`vault_locked`, before anything is written into the chat). It hides the passwords Nocturne knows from the model by their value, and could not | Takes messages again |

What a person starts by hand is not held: they are there to read why it did not
work, and to unlock. It answers with `vault_locked`: a terminal, *Test connection*,
*Send a test* to a channel or a forwarder. A job over many devices records the
sentence for each.

The details are in `docs/dev/features/{monitor,logs,config,automation,assistant}.md`.

**A change that is being applied** when somebody locks the vault works in the one
session it has opened, with the backup and the undo it has in hand: it is made,
checked and saved, or undone, as if nobody had. Not covered: should that session be
lost as well, the engine cannot log in again to undo it. The dead-man switch stays
armed and is what is left, and each try to reconnect says in the change's record that
the vault is locked. A device that had its turn still to come fails with that reason,
and nothing was sent to it.

## 3. The question, on every page (`ui/src/app/VaultGate`)

While `vault.state` is `locked`, a dialog lies over whatever page is open:

* **Unlock Nocturne**: "Its stored passwords are behind a master password. Until it
  is entered, *what stands still*." The clause is worked out from what is
  configured: "devices cannot be logged in to, SNMP is not read, 3 notification
  channels send nothing (5 notices wait), 1 log forwarder sends nothing, and the
  assistant takes no message". What is not configured is not claimed.
* The master password: `autocomplete="current-password"`, a button that shows it,
  and "Caps Lock is on" when it is. Wrong: "That is not the master password.", and
  the field stays, its text selected so that typing replaces it. After several:
  "After that many wrong tries the next one is looked at in 8 s."
* [Unlock], and *Carry on without it* (also Escape and the cross). A click beside
  the dialog does nothing: it comes by itself, and may meet a click that was meant
  to bring the window to the front.
* While a critical or high alert is firing, a line says which, with [Show]. The
  dialog is above everything, and must not be what hides an outage. [Show] carries
  on without the password and goes to the alerts. "Above everything" holds for a
  drawer or dialog that opens later too: one that an address opens (`?edit=…`) lies
  under it, cannot be typed into, and has the focus once the question is answered
  (`front` of `Dialog`, `ui/src/design/overlay/layers.ts`). Only the command palette,
  which a key opens from anywhere, comes over it.
* A button that leads here and is older than the vault's state (the result of a test
  that was made before) says "The vault is unlocked already" instead of doing nothing.

**Carried on without**, a band stands at the top of every page: "**The vault is
locked:** devices cannot be logged in to, SNMP is not read, and 3 notification
channels send nothing." [Unlock…]. It names the same things as the dialog. The command palette has *Unlock the vault…* for
as long. That answer is about this one locking and this window (`sessionStorage`, by
`since`): a reload does not ask again; a restart, somebody locking it again, or
another window does.

What is asked for meanwhile and needs the vault asks as well: a terminal opens the
question in place of an error, and a message to the assistant stays in its field,
with the reason above it.

**One answer lets everybody in.** Every window follows `vault.changed`, so the
password entered on one screen closes the question on all, and everything that is
shown is read again.

**Settings → Security** shows [Unlock…] in the place of *Change master password*
while the vault is locked, and says that the password is asked for after every start
(it used to say "once per session").

### On the desktop

The question is in the window. When none is on the screen (closed to the tray, or
minimised), the shell has the system show **one notification for each locking**:
"The vault of Nocturne is locked", "Nothing that needs a stored password runs until
the master password is entered. Open the window to enter it." It waits for three
looks two seconds apart, so that a window that is just opening, or away for a
moment, calls nobody. A click brings the window forward and has it ask, also when
"Carry on without it" was the answer before (`shell.ask_for_password`, a topic of the
shell's own: `docs/dev/spec-desktop.md`). A window that merely lies behind another
one has asked already, and no notification comes.

What the shell cannot do:

* **It cannot start in the tray or minimised by itself.** Nocturne has no such
  setting and always shows its window at start. The notification is for a window
  that was put away. A shortcut can have Windows start any program minimised
  ("Run: Minimized"), and then it is for that one too; nobody has tried that.
* **On Windows a click counts only while the notification is on the screen.** Once
  it has moved to the notification centre, the program is not told of a click there.
  The tray icon, starting Nocturne again and the band's [Unlock…] lead to the same
  question.

## 4. A server that restarts at night

`nocturne-server --vault-password-file <file>` unlocks the vault at start with the
one line in the file, before anything that waits for it. The command line names the
file and never the password. The log says that it was used and what was looked at to
find out who else can read it, never what it held; the audit trail has
`vault.password_file {file}`.

A file that somebody else can read is **refused, and the server does not start**. It
would give away every credential while looking as if they were protected.

| | What is checked | What is not |
|---|---|---|
| **Windows** | The file's access list, read with what Windows brings along (`icacls /save`; and `whoami` and `Get-Acl` when it names more than SYSTEM and the administrators). Nobody may be in it but SYSTEM, the administrators, the account the server runs as and the file's owner, with whatever permission. The refusal names who is, and the two commands that close the file. An answer that cannot be read is a refusal too, and so is a file without a list (FAT). | Who is an administrator; who may read files for a backup; who reaches the disk another way. The list is read by the file's path, a moment after the file was opened |
| **Linux, macOS** | The permission bits of the opened file: nobody but its owner may have any (`0600`, `0400`). The refusal says which mode it has, and `chmod 600`. A file in the service's own credentials directory (`$CREDENTIALS_DIRECTORY`, systemd's `LoadCredential=`) may read `0440`, which is how systemd's access list for the service's user shows there. | Access lists beyond what the bits show; root |
| **Anything else** | Nothing, and the log says so: "NOT CHECKED who else can read it" | |

There is no `unsafe` and no new dependency in it.

A password that does not fit, because somebody changed it in the interface, leaves
the vault locked and the server running, with an error in the log: the interface is
where the right one can be entered, and ending would take that away and the
monitoring of everything that needs no login with it. A vault without a master
password is a warning. How systemd hands one over, and what to do on Windows:
`docs/dev/spec-server.md`.

## 5. Host keys

| Method | Params → result |
|---|---|
| `hostkeys.refused` | `{}` → `[Refused]`, the newest first |
| `hostkeys.trust` | `{host, port = 22, algorithm, fingerprint, openssh?}` → `KnownHost`. Remembers exactly this key. If the host has shown another one since, that one is still refused and has to be judged as well. |
| `hostkeys.forget` | `{host, port = 22}` → `{removed}`. What was refused in comparison with the forgotten key goes too: the next connection is a first contact, and the policy says what becomes of it. |
| `hostkeys.list` | `{}` → `[KnownHost]`, by host and port |

The two that decide something refuse a parameter they do not know: with a misspelled
`port` the usual one would be taken, and the decision would be about another host.

A host is its address (or name) and port. An IPv6 address is one address however it
is written; under another spelling the next connection would be a first contact, and
any key would be taken. What is listed, announced and said in an error has the short
spelling in lower case, whatever the device's address looks like in the inventory, so
that a failure, the question about it and its answer find each other. Keys remembered before that was so are put under the one
spelling at start. A name and the address it stands for are two hosts, as for
OpenSSH. Two devices with the same address behind two different jump hosts are one
host here, and one of the two is refused (known limit).

```
Refused {
  host, port,
  known?: { algorithm, fingerprint, first_seen },  // absent: nothing to compare with (strict)
  presented: { algorithm, fingerprint, md5?, openssh },
  since, at,                                       // when this key was first and last refused
  devices: [{ id, name, command? }],               // whose address it is; none for a session to an address
}
```

* A refusal is kept until it is decided: the key is trusted, the host shows its old
  one again, or the old one is forgotten. It is not kept across a restart; the next
  attempt meets the same key.
* `presented` has the key in the forms devices print their own in: SHA-256, MD5 (some
  switches know no other) and the key itself (all that IOS prints). `command` is
  `operations.host_key` of the device's type: the command that prints it on the
  device (`show ip ssh`, `ssh-keygen -lf …`). It is text for a person to type there.
  Nocturne does not send it (`docs/profiles.md`).
* Events: `connect.host_key_changed` and `connect.host_key_unknown` `{host, port,
  known?, presented, accepted?}` each time such a key is met, and `hostkeys.changed
  {host, port, decided}` when it was decided about (`decided: true`: a key was trusted
  or forgotten) or the refusal is over because the host shows its old key again. `accepted: true`
  means that the connection went ahead because checking is switched off; such a key is
  announced and not kept as refused.
* The error of a refused connection (`host_key`) has the same mismatch in its
  `details`, and its sentence says where to go: "Settings → Security → Refused host
  keys".
* `since` and the audit entry survive the right key being shown in between: two
  devices that were given one address answer in turns, and somebody who steps in now
  and then does too. A key that has not turned up for a day is a new finding, and so
  is one that comes back after somebody has decided about the host, or that differs
  from another key than before.
* Audited: `connect.host_key_changed` once for each key, not for each poll that meets
  it; `hostkeys.trust {host, port, algorithm, fingerprint, replaced}`, filed under the
  device when it can only be the one; `hostkeys.forget`.
* The key refused on the way to a device may be its jump host's. The refusal is the
  jump host's then, with its address and its name.

### The question (`ui/src/app/HostKeyDialog`)

A changed key is the one moment somebody could be between the person and the device,
and the dialog comes by itself, to somebody who was doing something else. So what
tells the two cases apart is said before either is offered, and a reflex press of
Enter changes nothing.

* On **`connect.host_key_changed`**: "SW-7 shows another key than before". Both keys,
  their fingerprints in blocks of four (a copy of one is still the fingerprint), when
  the old one was first seen, and since when the new one is shown. "**Trust it** right
  after the device was replaced or its keys were made again." "**Keep refusing** if
  nobody knows of such a thing: then somebody may be between you and it."
* **To be sure**, the device can be asked itself, on its console: the command, where
  its type names one, and a box to paste what it prints, which Nocturne compares with
  the key in every form it knows. Only a whole key or a whole fingerprint counts; one
  that begins the same proves nothing.
* **Keep refusing** has the focus, and is what Escape and the cross do. **Trust the
  new key** needs the device's name to be typed (the address, when no device has it or
  more than one), and trusts the key that is on the screen, whatever the host shows by
  then.
* One question for a host, also when a poll meets it every minute, one at a time ("2
  more hosts wait: see all"), and after the one about the vault. A key that was
  refused while no window was open, by the backup at night, is asked about when one
  opens. One that was left refused leaves a line in the bell and stays under Security
  → *Refused host keys*; this window does not ask about it again, a reload included,
  unless the host shows yet another, or the same one after another was trusted.
* Somebody who opens a **terminal** on the device, from the terminal or the map, is
  asked whatever they answered before, and by the question alone: an error that stays
  until it is dismissed would lie on its buttons.
* On **`connect.host_key_unknown`** (strict): every new device does this, so it is a
  toast, "SW-7 showed a key nobody has confirmed" [Look at it…], and one for all that
  come within a second and a half: "50 hosts showed keys nobody has confirmed" [Look
  at them…]. The dialog is the same, with one fingerprint and the command; the toast
  goes when it opens, whatever opened it.
* **Settings → Security → Refused host keys** lists what waits, each with [Look at
  it…]. *Test connection* offers [Look at the key…] where the refusal is shown; when
  that key has been decided about meanwhile, the button says so. An **alert** about a
  device whose key is refused offers the same, whatever the alert is about; the one
  about an address that several devices share offers it too.
* The alert "SW-7 presented a different SSH host key" ends when somebody trusts a key
  for the host or forgets the old one, and only then: a right key after a wrong one is
  how somebody looks who steps in now and then. It is one alert for an address and a
  key, whichever devices are there (`docs/dev/features/detect.md`).
  What a test came back with stays for as long as the form is open. A device is read
  again after every poll and every test, and the form used to be filled anew each
  time: what somebody had typed was gone, and the button with it.

## 6. A device that is only logged in to

Found while making "not asked" different from "did not answer", and repaired with it.
A device with neither echoes nor SNMP is logged in to every
`monitoring.cli_interval_s` (5 minutes) and polled every minute. The four polls in
between asked nobody and counted as failures, so a healthy switch was called down for
three minutes out of five, over and over.

**A poll in which no source was asked says nothing**: it changes neither `failures`
nor `down` nor `up_since` nor `last_seen`, writes no `up` sample and starts no rule
(`monitor.polled.ok` is `null`). A device that stops answering is still called down,
and no later than before: after a login that failed it is asked again at the very next
poll until `down_after` has its answer, so that every failure that counts is a real
try. Reports measure such a device against its logins, not against its polls
(`docs/dev/features/ops.md`).

The same holds for a device whose SNMP is switched on and silent (nobody enabled
the agent, or no credential is named) while the logins find it well. The agent's
silence is how it always is, so it says nothing in between either. Reports measure it
against its logins too.

## Tests

| Behaviour | Where |
|---|---|
| "a locked vault is unlocked from any page, and what waited goes on by itself" (the wrong password first, which says so and stays), "carrying on without it leaves a band on every page until the vault changes", "a changed key is refused until it is trusted by name", "under strict a new device can be accepted" | `ui/tests/way-back-in.spec.ts`: a real server and its restart, a real webhook receiver, a real SSH server that changes its key |
| The dialog, the band, what they claim; the question about a key | `ui/src/app/VaultGate/`, `ui/src/app/HostKeyDialog/` |
| `a_misspelled_parameter_does_not_take_the_password_away`, `the_password_can_be_changed_on_a_locked_vault_by_who_knows_it`, `a_password_is_not_repeated_even_to_say_that_it_cannot_be_one`, `wrong_passwords_slow_the_next_one_down_whichever_method_they_came_through`, `a_key_file_from_before_the_master_password_opens_the_locked_vault`, `a_vault_locked_while_its_password_is_changed_is_not_opened_unrecorded` | `crates/nocturne-app/src/vault/{rpc,attempts}.rs` |
| `a_change_of_the_password_that_was_cut_short_leaves_no_key_lying_about`, `a_locked_vault_is_not_opened_with_the_key_file_of_another`, `a_start_with_the_key_file_of_another_vault_leaves_it_locked_and_the_file_alone`, `the_right_password_of_another_vaults_key_file_opens_and_changes_nothing`, `a_vault_with_nothing_in_it_takes_any_key_and_a_damaged_secret_proves_nothing`, `a_vault_that_was_made_anew_still_opens_at_the_start_after` | `crates/nocturne-app/src/vault.rs` |
| `a_changed_key_is_refused_until_it_is_trusted`, `under_strict_a_new_device_can_be_accepted`, `trusting_one_key_does_not_trust_another_shown_since_it_was_judged`, `a_wrong_key_that_comes_and_goes_is_one_finding_and_keeps_its_first_hour`, `a_key_is_known_however_its_ipv6_address_is_written` | `crates/nocturne-app/src/connect/hostkeys.rs` |
| `a_change_is_finished_in_the_session_it_has_when_the_vault_is_locked_meanwhile`, `a_change_that_fails_its_checks_is_undone_although_the_vault_was_locked_meanwhile`, `a_session_lost_behind_a_locked_vault_leaves_the_guard_armed_and_the_record_says_why`, `a_device_whose_turn_comes_behind_the_lock_is_left_alone_and_the_record_says_why` | `crates/nocturne-changes/tests/locked.rs`, over a real SSH server |
| What waits goes on | `crates/nocturne-monitor/src/tests/locked.rs`, `crates/nocturne-logs/tests/forwarding.rs`, `crates/nocturne-config/tests/backups.rs`, `crates/nocturne-automation/tests/{schedules,triggers}.rs`, `crates/nocturne-assistant/tests/secrets.rs` |
| What a screen says of a channel, a forwarder, a schedule or a login that waits, and its way to the password | `ui/src/pages/{monitoring,logs,automation,devices}/*.test.ts(x)`; a channel in the browser test too |
| "keeps what was typed and what the test came back with when the device is read again" | `ui/src/pages/devices/rereadDevice.test.tsx` |
| `the_alert_ends_when_somebody_trusts_the_key_and_the_next_refusal_is_news`, `forgetting_the_old_key_ends_the_alert_as_well`, `a_second_device_at_the_address_is_no_second_alert` | `crates/nocturne-detect/src/tests/host_key.rs` |
| "leads from an alert about … to its refused host key, whatever the alert is about" | `ui/src/pages/monitoring/AlertDrawer.test.tsx` |
| `a_password_file_others_can_read_is_refused` | `crates/nocturne-server/tests/it/binary.rs`: the program itself, with access lists on Windows and modes on Linux. How an answer of `icacls` is read: `src/vault_password/access.rs` |
| `a_locked_vault_is_said_by_the_system_once_when_no_window_is_on_the_screen` | `apps/desktop/src-tauri/src/locked.rs`; the notification and its click by hand, on Linux (`docs/dev/spec-desktop.md`, "Validation") |
| `a_poll_that_asked_nobody_is_no_verdict`, `a_device_read_only_over_the_cli_every_five_minutes_stays_up_in_between`, `a_device_read_only_over_the_cli_that_stops_answering_is_called_down` | `crates/nocturne-monitor/src/tests/only_cli.rs` |
