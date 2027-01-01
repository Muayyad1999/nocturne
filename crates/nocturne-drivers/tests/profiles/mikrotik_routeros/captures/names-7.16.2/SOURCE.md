# names-7.16.2

Names and comments that are hard to read back, from RouterOS 7.16.2 (stable) on a Cloud Hosted
Router in a virtual machine, recorded on 1 January 2027 over SSH with the terminal Nocturne asks for
(511 columns). It was configured by hand for this:

* interfaces called `v lan=5 x`, `v,lan=5 x` and `odd,name w, commas`, as ports of a bridge that
  filters VLANs, in its table, and under a VLAN and a route;
* two lists of interfaces as ports, one of them called `a list=of ports`;
* a port and an entry of the table whose interface was removed afterwards;
* comments typed with a carriage return in them (`\r`), which read like another item or like a
  property of their own.

Each file is what came between the command and the prompt, byte for byte but for the ends of the
lines: `\r\n` is `\n`, except in the files with a carriage return of a comment. There what came is kept
as it came. The commands are those of the file names.

The expected values in `expect.yml` were written by reading these files and from what was typed to
make them.

The routes also name the table their next hop is looked up in (`10.42.0.9@guests`).
