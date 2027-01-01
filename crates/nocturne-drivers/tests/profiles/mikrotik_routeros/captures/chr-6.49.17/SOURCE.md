# chr-6.49.17

Every list the profile reads, from one router: RouterOS 6.49.17 (stable) on a Cloud Hosted Router
in a virtual machine, recorded on 1 January 2027 over SSH, with the terminal Nocturne asks for
(511 columns). The package `ipv6` is not enabled, as a router comes.

The router was configured by hand to hold what a listing can go wrong on: names outside ASCII,
with blanks, quotes, commas and backslashes; comments of several lines, of more than one line of
the console, and that read like an item; routes switched off, standing by, of several next hops
and leading nowhere; addresses and ARP entries switched off; a bridge that filters VLANs; DHCP
clients and LLDP neighbours with the same kind of names, sent by a program. Nothing in it is
from anybody's network, so nothing was changed.

Each file is what came between the command and the prompt, byte for byte but for the ends of the
lines: `\r\n` is `\n`, except in `interface_print_detail.txt` and
`interface_bridge_print_detail.txt`. There the console cut a letter of two bytes at its edge, and
what came is kept as it came. The commands are those of the file names.

`system_routerboard_print.txt` and the IPv6 files of 6.49.17 hold the refusals the router
answers with.

`interface_list_print_detail.txt` was recorded later that day from another router of this version, on
which nobody had made a list, as on this one: it holds the four every router has.

The expected values in `expect.yml` were written by reading these files. For the comments of the
bridges `c-…` and `d-…` they are what was typed to make them.
