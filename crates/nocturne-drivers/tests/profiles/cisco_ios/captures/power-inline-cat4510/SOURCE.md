# power-inline-cat4510

Power over Ethernet of a Catalyst 4510, which prints what it takes from its supplies beside what it
gives to the device, and one budget for all of its slots.

Every `.txt` file here is a verbatim copy of a real device capture from the
[ntc-templates](https://github.com/networktocode/ntc-templates) test corpus
(Apache-2.0, commit `0e1bc61f52815b91c18d0a3ba2d34dd2658a6fdc`):

| file | copied from |
|---|---|
| `show_power_inline.txt` | `tests/cisco_ios/show_power_inline/cisco_ios_show_power_inline_cat4510sup7.raw` |

The expected values in `expect.yml` were written by reading these files.
