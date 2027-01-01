# arp-v7

`/ip arp print terse without-paging` as Nocturne's own session read it from a Cloud Hosted Router
(CHR) of version **7.16.2 (stable)**, run in a virtual machine for this project on 1 January 2027.
Nothing in the file was changed; all addresses and names belong to that virtual machine. The echo
and the prompt are already off. The router had been given three entries: one with a comment, one
disabled, one published.

Why this case is here: RouterOS 7 marks a disabled entry with `X` alone, where RouterOS 6 writes
`XI` (`../chr-v6/`), and has `status=` behind `published=`.

The expected values in `expect.yml` were written by reading this file.

The command typed was `/ip arp print terse without-paging`; the profile asks the same menu
with `detail`. Both print the same properties, and the reader takes both.
