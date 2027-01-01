# What real routers exported

Recorded on 1 January 2027 from MikroTik's own images of the Cloud Hosted
Router (CHR) in throw-away virtual machines: RouterOS 7.16.2 (`v7-…`) and
6.49.17 (`v6-…`). One UDP payload a line, in hexadecimal, in the order they
arrived. Nothing else of MikroTik's is in this repository; every address in
them is one of the recording's own.

| File | What it is |
|---|---|
| `v?-netflow-v1.hex` | `/ip traffic-flow target … version=1`. A record has 48 bytes; Cisco's had 52 |
| `v6-netflow-v9-sampled.hex` | `packet-sampling=yes sampling-interval=10 sampling-space=10` switched on along the way: RouterOS 6 writes the rate 2 as `02 00 00 00` |
| `v7-versions-at-once.hex` | The version changed five times, 5, 9, ipfix, 5, 9, 1, about 25 seconds apart, and traffic-flow switched off and on at the end. Every change leaves the stream before it running |
| `v7-versions-interleaved.hex` | After 5, 9, 5 and 9 again beside version 1, 150 flows at once: the streams are sent interleaved, and what is left of one goes out with the next flush |
