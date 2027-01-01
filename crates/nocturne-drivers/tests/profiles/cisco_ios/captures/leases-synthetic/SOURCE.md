# leases-synthetic

**`show_ip_dhcp_binding.txt` is `origin: synthetic`: written by hand**, in the layout Cisco's
command reference describes for `show ip dhcp binding` of IOS XE: the columns, an identifier that
goes on in the lines below it, a date of four words. No device printed it, and every address is
invented. That is why `leases` is listed under `unverified` in the profile.

The expected values in `expect.yml` were written by reading the file.
