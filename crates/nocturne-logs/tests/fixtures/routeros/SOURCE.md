# Where these lines come from

Real RouterOS, recorded on 1 January 2027 from MikroTik's own images of the
Cloud Hosted Router (CHR) in throw-away virtual machines: 7.16.2 (`v7-…`) and
6.49.17 (`v6-…`). Nothing here was written by hand, and nothing else of
MikroTik's is in this repository. Every address, name, community and password
was made up for the recording; the routers no longer exist.

| File | What it is |
|---|---|
| `v?-log-print.txt` | `/log print without-paging` over SSH, byte for byte (the line ends are CR LF, version 7 puts a blank in front of every line, version 6 one behind it), with lines of another year, of another day and of today, an entry of three lines, one with nothing in it, and the same entry twice in one second |
| `v?-log-console.txt` | The last entries of the same command as this application's own session shows them (`devices.exec`): a console the router takes to be 80 columns wide, where it breaks an entry into rows |
| `v?-log-console-unbroken.txt` | The same entries, printed a moment before without a console |
| `v?-clock-print.txt` | `/system clock print`, typed right after it |
| `v?-syslog.txt` | What the same routers sent to a syslog target with the default settings, one datagram a line, each kind of line once. Most follow a command typed for the purpose: one of every kind of change, interfaces whose names hold blanks, quotes, Arabic and the words `link up`, failed logins, and the router's own `/tool fetch` signing in at itself |
| `v?-syslog-bsd.txt` | The same with `bsd-syslog=yes`: priority, time and the router's own name, and **no topics**. The names were `Core Router`, `مر x`, `edge-r6` and `edge-r7`. RouterOS writes a `?` here for each byte of the message that is not ASCII |
| `v?-snmp-traps.hex` | SNMPv2c traps as received on UDP 162, one a line, in hexadecimal: version 7 writes its own address (snmpTrapAddress) as sixteen bytes, and both send `linkUp` with `ifOperStatus=down(2)` when a port is switched on |
