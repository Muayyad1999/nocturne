# power-inline-c9300

Power over Ethernet of a Catalyst with a table of supplies by module, a faulty port and a row
that ends after its watts.

Every `.txt` file here is a verbatim copy of a real device capture from the
[ntc-templates](https://github.com/networktocode/ntc-templates) test corpus
(Apache-2.0, commit `0e1bc61f52815b91c18d0a3ba2d34dd2658a6fdc`):

| file | copied from |
|---|---|
| `show_power_inline.txt` | `tests/cisco_ios/show_power_inline/cisco_ios_show_power_inline.raw` |

The expected values in `expect.yml` were written by reading these files.
