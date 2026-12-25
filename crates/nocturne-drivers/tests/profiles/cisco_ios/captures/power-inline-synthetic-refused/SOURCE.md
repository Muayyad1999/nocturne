# power-inline-synthetic-refused

A switch that has nothing left to give: the camera on its second port asked for more than the
supply has, and the port says `power-deny`.

**`show_power_inline.txt` is `origin: synthetic`: written by hand.** No device printed it. The
lines are those of the recorded listing beside this one (`power-inline-c9300`), and
`power-deny` is the word Cisco's command reference gives for the state; the ports and every
number are invented.

It exists because none of the recorded listings has a port in that state, and "no watts left"
and "switched off" are two different errands for whoever has to go there.

The expected values in `expect.yml` were written by reading the file.
