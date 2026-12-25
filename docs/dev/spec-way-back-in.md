# Spec: the way back in — a locked vault, and an unknown host key

*What this is: section 11.1 of the completion specification (`spec-completion.md`,
"What using the application showed"), copied here on 25 December 2026 when it was
built, and kept true to what was built since. It crosses the core
(`nocturne-app`: `vault.rs`, `system.rs`, `connect.rs`), everything that waits for
the vault (the monitor, the log forwarders, configuration backups, schedules), the
server's command line, the desktop shell and the interface's shell, so the contract
is here and each part's own document points at it.*


**A dead end, seen.** Set a master password, restart Nocturne, and the vault
is locked. Nothing in the interface unlocks it. Settings → Security says
"Locked", offers *Change master password*, and the engine refuses that too:
"the credential vault is locked; unlock it before changing the master
password". *Lock now* does the same without a restart. Until somebody calls
`vault.unlock` by hand no device can be logged in to, SNMP stops, and
notification channels whose address is in the vault send nothing. This is the
first thing to repair.

* **`app/VaultGate`**: while `vault.state` is `locked`, a dialog over
  everything: "Unlock Nocturne" — the master password
  (`autocomplete="current-password"`, a sign when Caps Lock is on), [Unlock].
  Wrong: "That is not the master password", the field stays. *Carry on without
  it* closes it and leaves a band at the top of every page: "The vault is
  locked: devices cannot be logged in to, SNMP is not read, and 3 notification
  channels send nothing." [Unlock…]. It follows `vault.changed`, so unlocking
  on one screen unlocks all.
* Security shows [Unlock…] instead of *Change* while it is locked, and stops
  saying "once per session": the password is asked for after every start.
* `vault.set_password` with the right `current` works on a locked vault. Its
  parameters are strict (`deny_unknown_fields`), and taking the password away
  has to be said: `remove: true`. Today any call without `new` — a misspelled
  name is enough — removes the master password and answers "ok" (tried).
* **A server that restarts at night** must not wait for a person:
  `nocturne-server --vault-password-file <file>` unlocks at start from a file
  only its owner can read (refused otherwise, saying which mode it has;
  systemd's `LoadCredential` fits). The log says that it was used, never what
  it held.

**An unknown or changed host key** has no control either (read).
`hostkeys.trust` is called by nothing, and the engine's refusals point to one:
"trust it under Settings → Security → Known hosts". Under the policy `strict`
no new device can ever be reached.

* `hostkeys.refused {}` → `[{host, port, known?, presented: {algorithm,
  fingerprint, openssh}, at, devices: [{id, name}]}]`: what the engine already
  remembers of its refusals (`ConnectState::refusals`).
* **`app/HostKeyDialog`** on `connect.host_key_changed`: which device, both
  fingerprints in blocks of four, when the old one was first seen, "Right
  after the device was replaced or its keys were made again; wrong if nobody
  knows of such a thing: then somebody may be between you and it." *Keep
  refusing* has the focus; *Trust the new key* asks for the device's name to
  be typed. One dialog a host, also when a poll meets it every minute; a
  dismissed one stays in the bell and under Security → *Refused*.
* On `connect.host_key_unknown` (strict): a toast, "SW-7 showed a key nobody
  has confirmed" [Look at it…], and the same dialog with one fingerprint and
  the command that prints it on the device (`show ip ssh`, `ssh-keygen -lf …`)
  where the device type names one (`operations.host_key`, text only).

Tests: `a_locked_vault_is_unlocked_from_any_page`,
`a_wrong_password_says_so_and_stays`,
`a_misspelled_parameter_does_not_take_the_password_away`,
`the_password_can_be_changed_on_a_locked_vault_by_who_knows_it`,
`a_password_file_others_can_read_is_refused`,
`a_changed_key_is_refused_until_it_is_trusted_by_name`,
`under_strict_a_new_device_can_be_accepted`. End to end: the dead end above,
walked through.

