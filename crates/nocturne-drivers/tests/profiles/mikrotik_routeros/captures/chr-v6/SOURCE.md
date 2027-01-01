# chr-v6

A whole RouterOS 6: what Nocturne's own session read from a Cloud Hosted Router (CHR) of version
**6.49.17 (stable)**, run in a virtual machine for this project on 1 January 2027. The session had
signed in with the profile's `cli.login.username_suffix`. Nothing in the files was changed; all
addresses, names and MAC addresses belong to that virtual machine.

Each file holds what the driver handed to the reader for the command in its name, so the echo and
the prompt are already off. The router had been given a bridge, two VLAN interfaces (one disabled,
with a space in its name), addresses, a static and a blackhole route, and three ARP entries
(one disabled, one published). It is not a RouterBOARD, and no neighbour was on its network.

Why this case is here: RouterOS 6 prints `published=` behind `interface=` in an ARP entry. Without
the login options it also breaks every row at 80 columns, in the middle of a word, and the
interface of an entry came out as `ether1 published =no`. The session is therefore signed in again
with the options as soon as the device is identified (`nocturne-app`, `connect::cli`).

The expected values in `expect.yml` were written by reading these files.

The commands typed for the ARP entries and the bridge hosts ended in `terse without-paging`; the profile asks the same menu
with `detail`. Both print the same properties, and the reader takes both.
