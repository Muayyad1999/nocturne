//! Ways that were found through the read-only gate, and what each of them had
//! in common with others.
//!
//! Three people attacked the gate after it was rebuilt. For every line they got
//! through there is a rule here, and the rule is tried with the lines that have
//! the same cause, not only with theirs. Beside each stand its neighbours: the
//! reads of an ordinary day that the rule must not take away.
//!
//! What a line does is from the maker's document named at the test, from a shell
//! it was run in, or from RouterOS 7.16.2 and 6.49.17 (MikroTik's Cloud Hosted
//! Router in a virtual machine, 1 January 2027): each RouterOS line was typed
//! there, and `/export`, the files, the users and the scripts were compared
//! before and after.

use nocturne_drivers::policy::{Classification, CommandClass};
use nocturne_drivers::profile::Registry;

type Lines<'a> = &'a [(&'a str, &'a [&'a str])];

fn judge(registry: &Registry, id: &str, line: &str) -> Classification {
    registry.get(id).expect(id).policy().classify(line)
}

/// None of `ways` is a read, every one of `neighbours` is.
#[track_caller]
fn rule(ways: Lines<'_>, neighbours: Lines<'_>) {
    let (registry, errors) = Registry::builtin();
    assert!(errors.is_empty(), "{errors:#?}");
    let mut wrong = Vec::new();
    for (lines, read) in [(ways, false), (neighbours, true)] {
        for (id, lines) in lines {
            for line in *lines {
                let verdict = judge(&registry, id, line);
                if (verdict.class == CommandClass::ReadOnly) != read {
                    wrong.push(format!(
                        "{id}: `{line}` {} ({})",
                        if read {
                            "must stay a read"
                        } else {
                            "is no read"
                        },
                        verdict.reason
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[track_caller]
fn says(id: &str, line: &str, words: &[&str]) {
    let (registry, _) = Registry::builtin();
    let verdict = judge(&registry, id, line);
    assert_ne!(verdict.class, CommandClass::ReadOnly, "{id}: {line}");
    for word in words {
        assert!(
            verdict.reason.contains(word),
            "{id}: `{line}` does not say `{word}`: {}",
            verdict.reason
        );
    }
}

// ------------------------------------------------------------- RouterOS

/// On RouterOS a parameter may be written without `=`, and its value may be any
/// word, `print` and `get` too. Every line here changed the router it was typed
/// into.
#[test]
fn on_routeros_the_first_word_that_acts_says_what_a_line_does() {
    rule(
        &[(
            "mikrotik_routeros",
            &[
                "/system identity set name print",
                "/system/identity/set name print",
                "/system identity set name export",
                "/system identity set name get",
                "/interface set ether1 name print",
                "/interface set 0 comment print",
                "/interface disable ether1 print",
                "/interface disable print",
                "/user add name evil group full password get",
                "/user add group full password x name get",
                "/user set admin comment get",
                "/user/set admin password get",
                "/system scheduler add name x on-event print",
                "/system script add name x source print",
                "/system script add name get source \"/system reboot\"",
                "/ip address add interface ether1 address 192.0.2.1/32 comment print",
                "/ip route add dst-address 192.0.2.0/24 gateway 10.0.0.1 comment print",
                "/ip firewall filter add chain input action accept comment print",
                "/ip firewall filter disable numbers 0 comment print",
                "/snmp set contact print",
                "/snmp community set public name get addresses 0.0.0.0",
                "/ppp secret add name print password print",
                "/system logging add topics info action remote prefix get",
                "/system note set note print",
                "/system backup save name print",
                "/system sup-output name get",
                "/file add name print",
                "/certificate add name get common-name x",
                "/log warning get",
                "/tool e-mail send to a@example.com subject get",
                "/tool sniffer save file-name print",
                "/system telnet get",
                "/system script run print",
                // No path, and short forms, are the same commands.
                "system identity set name print",
                "/sys id se name print",
            ],
        )],
        &[(
            "mikrotik_routeros",
            &[
                "/system identity print",
                "/system/identity/print",
                "/sys id pr",
                "/system resource get uptime",
                "/interface get ether1 name",
                "/interface get [find name=ether1] running",
                "/ip address find where interface=ether1 and !disabled",
                "/ip address print where interface=ether1",
                "/ip arp print where interface=\"ether1\" and dynamic",
                "/ip address print where interface=[/interface get ether1 name]",
                "/ip address print detail without-paging",
                "/log print where topics~\"system\"",
                "/export terse",
                "/ip firewall export terse",
                "/user print",
                "/system script print",
                "/interface wireless registration-table print",
                "/interface ethernet switch print",
            ],
        )],
    );
}

/// What stands in `[…]` runs, wherever it stands. What is calculated in `(…)`
/// does not.
#[test]
fn what_a_bracket_runs_on_routeros_is_judged_by_itself() {
    rule(
        &[(
            "mikrotik_routeros",
            &[
                "/ip address print where interface=[/interface set ether1 comment=x]",
                ":put [/system identity set name=x]",
                ":put [/system identity set name print]",
                ":put [/ping 10.0.0.1]",
                ":put [:len [/interface set ether1 name print]]",
                "/interface print where (name=[/system reboot])",
                "/interface print where \"$[/system reboot]\"",
            ],
        )],
        &[(
            "mikrotik_routeros",
            &[
                ":put [/system resource get uptime]",
                ":put [/interface get [find name=ether1] name]",
                ":put [:len [/interface find]]",
                ":put \"print\"",
                "/interface print where (running and !disabled)",
                "/interface print where (running || disabled) && name~\"ether\"",
                "/interface print where name~\"ether\" and (mtu>1000)",
                "/ip address print where comment~\"vlan|interface\"",
            ],
        )],
    );
}

/// `print` writes a file with `file=`, in both spellings; after `where` the same
/// word is part of the condition.
#[test]
fn a_routeros_print_that_writes_a_file_is_no_read() {
    rule(
        &[(
            "mikrotik_routeros",
            &[
                "/ip address print file=x",
                "/ip address print file x",
                "/ip address print detail file=x",
                "/export file=x",
                "/export terse file=x",
                "/ip firewall export file=x",
            ],
        )],
        &[("mikrotik_routeros", &["/file print", "/export verbose"])],
    );
}

// ------------------------------------------------------------ no end

/// Without a number these went on until Ctrl+C on both RouterOS versions, and
/// `count=0` is no number there. Junos and Linux: "until you press Ctrl+C"
/// ("CLI Reference", `ping`; ping(8)).
#[test]
fn what_never_ends_is_no_read() {
    rule(
        &[
            (
                "mikrotik_routeros",
                &[
                    "/ping 10.0.0.1",
                    "ping 10.0.0.1",
                    "/ping 10.0.0.1 count=0",
                    "/ping 10.0.0.1 interval=0s10ms count=100",
                    "/interface monitor-traffic ether1",
                    "/interface monitor-traffic ether1 duration=1w",
                    "/interface ethernet monitor ether1",
                    "/tool traceroute 10.0.0.1",
                    "/log print follow",
                    "/log print follow-only",
                    "/interface print interval=1",
                    "/interface print where running i=1",
                    "/interface print where interface=ether1 interv=1",
                    "/tool profile",
                    "/tool torch ether1",
                ],
            ),
            (
                "juniper_junos",
                &[
                    "ping 10.0.0.1",
                    "ping 10.0.0.1 rapid count 100000",
                    "ping 10.0.0.1 rapid cou 100000",
                    "ping 10.0.0.1 inter 0.01",
                    "traceroute monitor 10.0.0.1",
                    "show version | hold",
                    "monitor traffic interface ge-0/0/0",
                ],
            ),
            (
                "linux",
                &[
                    "ping 10.0.0.1",
                    "ping -n 10.0.0.1",
                    "ping -c 0 10.0.0.1",
                    "vmstat 1",
                    "iostat 1",
                    "iostat -p 5",
                    "top",
                    "top -b",
                    "top -b -n 0",
                    "tail -f /var/log/syslog",
                    "journalctl -f",
                    "watch uptime",
                    "ip monitor",
                    "uname | nl -w 1000000000",
                    "date +%999999999s",
                    "grep -E '((a{1,999}){1,999}){1,99}' /proc/uptime",
                ],
            ),
            (
                "generic",
                &[
                    "ping 10.0.0.1",
                    "ping -t 10.0.0.1",
                    "ping -ni 0 -qc 99999999 10.0.0.1",
                    "/log print follow",
                    "get system performance top",
                    "show interfaces display",
                    "show ports statistics",
                    "show interfaces ethernet eth0 capture",
                    "show system statistics session",
                ],
            ),
            (
                "hp_procurve",
                &[
                    "show interfaces display",
                    "show int di",
                    "ping 10.0.0.1 repetitions 10000",
                    "ping 10.0.0.1 rep 10000",
                ],
            ),
            ("arista_eos", &["show logging follow", "sh log f"]),
            (
                "cisco_ios",
                &[
                    "ping 10.0.0.1 repeat 1000 size 18000 timeout 0",
                    "ping 10.0.0.1 repeat 1000000",
                ],
            ),
            ("cisco_nxos", &["ping 10.0.0.1 count unlimited"]),
        ],
        &[
            (
                "mikrotik_routeros",
                &[
                    "/ping 10.0.0.1 count=5",
                    "ping 10.0.0.1 count 4",
                    "/interface monitor-traffic ether1 once",
                    "/interface ethernet monitor ether1 once",
                    "/tool traceroute 10.0.0.1 count=1",
                    "/tool profile duration=2s",
                ],
            ),
            (
                "juniper_junos",
                &[
                    "ping 10.0.0.1 count 5",
                    "ping 10.0.0.1 rapid",
                    "traceroute 10.0.0.1",
                ],
            ),
            (
                "linux",
                &[
                    "ping -c 5 10.0.0.1",
                    "vmstat 1 5",
                    "iostat 1 3",
                    "top -b -n 1",
                    "tail -n 50 /var/log/syslog",
                    "journalctl -n 100",
                    "date",
                    "grep -E 'a|b' /proc/uptime",
                ],
            ),
            ("hp_procurve", &["ping 10.0.0.1", "show interfaces brief"]),
            ("arista_eos", &["show logging", "ping 10.0.0.1"]),
            ("cisco_ios", &["ping 10.0.0.1", "ping 10.0.0.1 repeat 100"]),
            ("cisco_nxos", &["ping 10.0.0.1 count 5"]),
            (
                "generic",
                &[
                    "ping 10.0.0.1 count 5",
                    "ping 10.0.0.1 repeat 5",
                    "ping -c 5 10.0.0.1",
                ],
            ),
        ],
    );
}

// --------------------------------------- a `show` that does more than show

/// IOS XE: "show logging process … to-file" (Cisco 213949), `… drop clear`
/// (117721), "show memory debug leaks" takes the processor (222240); ASA "show
/// tech-support file" (Command Reference S); the other `… clear` commands are in
/// Cisco's own list of parsers (genieparser). XR: `diagshell` hands a text to
/// the chip (223141). NX-OS: `show tech-support all binary`. EOS: `show
/// event-monitor sqlite` hands it to a database (EOS User Manual, Event
/// Monitor). VyOS: `show tech-support save` (vyatta-op). FortiOS: `get test
/// http 2` "Drop all connections" (CLI Reference 56347).
#[test]
fn a_show_that_writes_clears_or_hands_its_text_on_is_no_read() {
    rule(
        &[
            (
                "cisco_ios",
                &[
                    "show logging process wncd start last boot to-file bootflash:x",
                    "show logging profile wireless to-file bootflash:x",
                    "show platform hardware qfp active statistics drop clear",
                    "show platform hardware qfp active feature firewall drop clear",
                    "show platform hardware fed active qos queue stats interface Gi1/0/1 clear",
                    "show platform hardware qfp active interface if-name Gi0/0/0 statistics clear_drop",
                    "show drops history qfp clear",
                    "show tech-support file disk0:x",
                    "sh tec fi disk0:x",
                    "show memory debug leaks",
                    "show mem deb leaks chunks",
                ],
            ),
            (
                "cisco_xr",
                &[
                    "show controllers fia diagshell 0 \"port ce0 enable=false\" location 0/0/CPU0",
                    "show controllers npu debugshell 0 \"init\" location 0/0/CPU0",
                    "ping bulk ipv4 input cli batch",
                ],
            ),
            ("cisco_nxos", &["show tech-support all binary bootflash:"]),
            (
                "arista_eos",
                &[
                    "show event-monitor sqlite delete from route",
                    "show event-m sq drop table route",
                    "show event-monitor sqlite select 1; delete from route",
                ],
            ),
            (
                "generic",
                &[
                    "show tech-support",
                    "show techsupport",
                    "show tech-support save",
                    "show tech-support save scp://a@10.0.0.9/x",
                    "show tech-support outfile x.txt",
                    "show tech all local",
                    "show ap tech-support ap-name a1 x.txt",
                    "display diagnostic-information",
                    "show logging process wncd to-file bootflash:x",
                    "show interfaces statistics clear",
                    "get system session clear",
                    "get test http 2",
                    "get te ipsmonitor 99",
                ],
            ),
        ],
        &[
            (
                "cisco_ios",
                &[
                    "show tech-support",
                    "show logging process fed internal start last clear",
                    "show platform hardware qfp active statistics drop",
                    "show memory statistics",
                    "show file systems",
                ],
            ),
            ("cisco_xr", &["show controllers fia statistics"]),
            ("cisco_nxos", &["show tech-support details"]),
            (
                "arista_eos",
                &[
                    "show event-monitor sqlite select * from route",
                    "show tech-support",
                ],
            ),
            ("hp_procurve", &["show tech all", "show statistics"]),
            (
                "generic",
                &[
                    "show logging",
                    "show interfaces",
                    "show file systems",
                    "get system status",
                ],
            ),
        ],
    );
}

/// Cisco IOS File System: a saved `ip ftp username` and password go along with
/// `more ftp:`. What a file holds is looked at by name.
#[test]
fn a_file_of_another_machine_or_one_with_keys_is_no_read() {
    rule(
        &[
            (
                "cisco_ios",
                &[
                    "more ftp://10.0.0.9/x",
                    "more tftp://10.0.0.9/x",
                    "more http://10.0.0.9/x",
                    "dir ftp://10.0.0.9/x",
                    "verify /md5 ftp://10.0.0.9/x",
                    "show file information ftp://10.0.0.9/x",
                ],
            ),
            ("cisco_xr", &["more ftp://10.0.0.9/x"]),
            (
                "arista_eos",
                &["more file:/etc/shadow", "more http://10.0.0.9/x"],
            ),
            (
                "juniper_junos",
                &[
                    "file show /etc/mast*",
                    "file show /dev/random",
                    "file show /etc/master.passwd",
                ],
            ),
            (
                "linux",
                &[
                    "cat /etc/netplan/01-netcfg.yaml",
                    "cat /etc/NetworkManager/system-connections/wifi.nmconnection",
                    "cat /etc/wireguard/wg0.conf",
                    "cat /etc/shadow",
                    "cat /sys/class/iscsi_session/session1/password",
                    "cat /sys/bus/thunderbolt/devices/0-1/key",
                    "systemctl cat nginx",
                    "sysctl net.ipv6.conf.eth0.stable_secret",
                    "sysctl net.ipv4.tcp_fastopen_key",
                    "cat /proc/sys/net/ipv4/tcp_fastopen_key",
                    "head /etc/network/../shadow",
                ],
            ),
        ],
        &[
            (
                "cisco_ios",
                &[
                    "dir flash:",
                    "more system:running-config",
                    "verify /md5 flash:x.bin",
                ],
            ),
            (
                "juniper_junos",
                &["file show /var/log/messages", "file list"],
            ),
            (
                "linux",
                &[
                    "cat /etc/network/interfaces",
                    "head -n 20 /etc/fstab",
                    "tail /etc/hosts.allow",
                    "grep nameserver /etc/resolv.conf",
                    "cat /etc/hosts.deny",
                    "cat /etc/chrony.conf",
                    "cat /etc/chrony/chrony.conf",
                    "cat /etc/systemd/timesyncd.conf",
                    "grep -i permitroot /etc/ssh/sshd_config",
                    "cat /etc/sysctl.conf",
                    "cat /proc/net/bonding/bond0",
                    "sysctl -a | grep ip_forward",
                    "cat /sys/class/net/eth0/address",
                    "systemctl status nginx",
                    "sysctl net.ipv4.ip_forward",
                ],
            ),
        ],
    );
    says(
        "linux",
        "cat /etc/netplan/01-netcfg.yaml",
        &["/etc/netplan/01-netcfg.yaml"],
    );
}

/// An option takes its value without a blank, in one word with others, or cut
/// short, and then means the same.
#[test]
fn an_option_is_compared_the_way_the_program_reads_it() {
    rule(
        &[
            (
                "linux",
                &[
                    "resolvectl dns eth0 10.0.0.66",
                    "resolvectl domain eth0 example.com",
                    "sensors -sA",
                    "sensors --se",
                    "hostname -Fx",
                    "ss -K",
                    "ss -tK",
                    "ss --kil",
                    "ethtool -r eth0",
                    "sort -ox /proc/uptime",
                    "date -s 12:00",
                    "date --se 12:00",
                ],
            ),
            (
                "generic",
                &[
                    "ping -l 65535 10.0.0.1",
                    "ping -c 5 -rapid 10.0.0.1",
                    "GET -m DELETE http://x",
                ],
            ),
        ],
        &[(
            "linux",
            &[
                "resolvectl status",
                "resolvectl dns",
                "resolvectl dns eth0",
                "sensors",
                "hostname -f",
                "ss -tulpn",
                "ss -ti",
                "ethtool eth0",
                "ethtool -S eth0",
                "netstat -i",
                "netstat -rn",
            ],
        )],
    );
}

// --------------------------------------------------- an unknown device

/// The type of an unknown device meets any CLI, and a Linux shell too: there
/// `/bin/rm -rf data print` ends in `print`, and `find` is a program.
#[test]
fn on_an_unknown_device_a_line_is_harmless_on_every_make() {
    rule(
        &[(
            "generic",
            &[
                "/bin/rm -rf data print",
                "/sbin/reboot -f print",
                "/bin/sh evil print",
                "/user set admin password print",
                "/system identity set name get",
                "/ip firewall filter add chain input action drop comment print",
                "/interface disable numbers 0 comment print",
                "/system backup save name print",
                "/system script run print",
                "ls | find data -delete",
                "uname | find . -maxdepth 0 -fprintf x y",
                "sh evil",
                "sh run.sh",
                "show version | vsh",
                "show clock ; reload",
                "sudo ls",
                // `grep -re.` prints every file there is.
                "ls | grep '-re.'",
                "ls | grep \\-re.",
                "ls | grep \\-f/etc/shadow",
            ],
        )],
        &[(
            "generic",
            &[
                "sh ver",
                "sh run",
                "sh ip int brief",
                "show version",
                "dis cur",
                "display version",
                "dis ver",
                "show run | include hostname",
                "show int | grep 'up'",
                "show int | grep \"up|down\"",
                "no paging",
                "exit",
                "wr t",
                "terminal length 0",
                "execute ping 10.0.0.1",
                "diagnose sys ha status",
                "/ip address print",
                "/system resource print",
                "/interface print",
                "uname -a",
                "cat /etc/os-release",
            ],
        )],
    );
}

/// The short forms people really type, and a read with a word in front of it
/// that only says where it is run.
#[test]
fn what_people_type_every_day_is_a_read() {
    rule(
        &[
            (
                "cisco_ios",
                &[
                    "do reload",
                    "do write erase",
                    "do show run | redirect flash:x",
                    "do conf t",
                ],
            ),
            (
                "juniper_junos",
                &[
                    "run request system reboot",
                    "run show version | save x",
                    "run file delete x",
                ],
            ),
        ],
        &[
            (
                "cisco_ios",
                &[
                    "do show version",
                    "do sh run",
                    "do show run | include ntp",
                    // The last word is what is shown and not where it goes.
                    "show ip nhrp redirect",
                    "show redirect translations | include 10.0.0.1",
                    "sh ver",
                    "wr t",
                ],
            ),
            ("cisco_nxos", &["sh ver", "sh run"]),
            ("arista_eos", &["sh ver", "do show version"]),
            (
                "juniper_junos",
                &[
                    "run show version",
                    "sh ver",
                    "show | compare",
                    "show | display set",
                    "file list",
                ],
            ),
            ("hp_procurve", &["sh ver", "sh run", "wr t", "dir"]),
        ],
    );
}

// ------------------------------------------------------------- shells

/// Tried in the shells themselves: fish 3.1 opens a file for `^x`, and a tab
/// after a backslash is a part of the word and not the end of it.
#[test]
fn a_character_one_shell_reads_otherwise_is_no_read() {
    rule(
        &[(
            "linux",
            &[
                "ss ^x",
                "grep ^x /proc/uptime",
                "ls ^x",
                "uptime ^",
                "hostname \\\t-f",
                "grep -v \\\t-i /etc/hosts /proc/uptime",
                "ps -ef | grep [n]ginx*",
                "ls [a-z]*",
            ],
        )],
        &[(
            "linux",
            &[
                "grep '^x' /proc/uptime",
                "grep \"^Mem\" /proc/meminfo",
                "ps -ef | grep [n]ginx",
                "ps aux | grep '[s]shd'",
            ],
        )],
    );
}

/// ss 6.1.0 prints the keys of signed sessions in front of its header (the
/// recording is in `nocturne-ai`, `redact.rs`), so they can only be hidden while
/// that header stands behind them.
#[test]
fn what_tells_a_key_from_other_text_stays_with_it() {
    rule(
        &[(
            "linux",
            &[
                "ss -tinH",
                "ss -Hti",
                "ss -ti -H",
                "ss -H -t -i",
                "ss --no-header --info",
                "ss -ti | cut -c1-10",
                "ss -ti | tr S x",
                "ss -ti | rev",
                "ss -ti | awk '{print $1}'",
                "ss -ti | head -c 10",
                "ss -ti | head -1 | cut -c1-10",
                "ss -ti | grep -o S.*",
                "ss -ti | grep --colour=always S",
                "ss --info | column -t -s S",
                "uptime ; ss -ti | rev",
            ],
        )],
        &[(
            "linux",
            &[
                "ss -ti",
                "ss -tin",
                "ss -ti | grep 10.0.0.1",
                "ss -ti | head -20",
                "ss -ti ; uptime | cut -c1-10",
                "ss -tnH | awk '{print $4}'",
                "ss -tulpn | awk '{print $5}'",
            ],
        )],
    );
}

/// Nocturne hides a password by the word in front of it. A read that leaves the
/// word out, or cuts it off, would show the password to a person and to a model.
#[test]
fn no_read_shows_a_password_without_the_word_that_tells_it_is_one() {
    rule(
        &[
            (
                "linux",
                &[
                    "sysctl -n -a",
                    "sysctl -n net.ipv4",
                    "sysctl -n net/ipv6/conf/eth0.100",
                    "sysctl -n net.ipv6.conf.all",
                    "sysctl -a | cut -d= -f2",
                    "sysctl -a | grep ipv4 | awk '{print $3}'",
                    "sysctl net.ipv6.conf | rev",
                    "sysctl -a | grep -o '= .*'",
                    "grep -oP '(?<=wpa-psk ).*' /etc/network/interfaces",
                    "grep wpa /etc/network/interfaces --only-matching",
                    "tail -c 20 /etc/network/interfaces",
                    "cat -A /etc/network/interfaces",
                    "cat /etc/network/interfaces | awk '{print $2}'",
                    "cat /etc/network/interfaces | cat -T",
                    "grep wpa /etc/network/interfaces | cut -d' ' -f4",
                    "cat /etc/fstab | cut -d= -f3",
                    "vtysh -c 'show running-config' | awk '{print $4}'",
                    "vtysh -c 'show run' | tail -c 200",
                ],
            ),
            (
                "cisco_nxos",
                &[
                    "show running-config | cut -c 20-200",
                    "show running-config | include password | cut -d : -f 2",
                    "show running-config | tr p x",
                    "show key chain A mode decrypt",
                ],
            ),
            (
                "cisco_ios",
                &[
                    "show vtp password",
                    "sh crypto isakmp key",
                    "show crypto isakmp key | include 10.0.0.1",
                ],
            ),
            ("cisco_xr", &["show running-config | utility cut -c 20-90"]),
            (
                "juniper_junos",
                &[
                    "show configuration | trim 40",
                    "show configuration | display set | trim 40",
                    "show configuration | tri 40",
                ],
            ),
            (
                "mikrotik_routeros",
                &[
                    "/ppp secret get 0 password",
                    "/ppp secret get [find name=joe] password",
                    "/ppp secret get joe value-name=password",
                    "/ppp secret get 0 pass",
                    "/ppp secret get 0 pa",
                    "/ppp/secret/get 0 passwor",
                    "/tool e-mail get password",
                    "/tool e-mail get \"password\"",
                    "/tool e-mail get \"\\70assword\"",
                    "/radius get 0 sec",
                    "/interface wireguard get wg1 priv",
                    "/interface l2tp-client get 0 ipsec-secret",
                    "/interface l2tp-client get 0 i",
                    "/interface wifi security print proplist=name,security.passphrase",
                    "/interface vrrp get [/interface vrrp find] password",
                    ":put [/ppp secret get [find name=joe] pas]",
                    ":put [/ppp secret get 0 password]",
                    ":put [/ppp/secret/get 0 password]",
                    "/ppp secret print proplist=password",
                    "/ppp secret print proplist=name,password",
                    "/ppp secret print as-value proplist=password",
                    "/interface wireless security-profiles get 0 wpa2-pre-shared-key",
                    "/interface wireguard get wg1 private-key",
                    "/interface wireguard peers get 0 preshared-key",
                    "/radius get 0 secret",
                    "/snmp community get 0 name",
                    "/snmp community print proplist=name",
                ],
            ),
        ],
        &[
            (
                "linux",
                &[
                    "sysctl -a",
                    "sysctl -a | grep rp_filter",
                    "sysctl -n net.ipv4.ip_forward",
                    "sysctl -n kernel.hostname",
                    "sysctl -n net.ipv6.conf.eth0.forwarding",
                    "sysctl net.ipv4.ip_forward | awk '{print $3}'",
                    "cat /etc/network/interfaces",
                    "cat /etc/network/interfaces | grep -i iface",
                    "grep -A3 eth0 /etc/network/interfaces",
                    "cat /etc/hosts | awk '{print $1}'",
                    "cat /etc/fstab",
                    "vtysh -c 'show running-config'",
                    "vtysh -c 'show ip route' | awk '{print $2}'",
                ],
            ),
            (
                "cisco_nxos",
                &[
                    "show running-config | include password",
                    "show ip arp | sort",
                ],
            ),
            (
                "cisco_ios",
                &["show vtp status", "show crypto isakmp sa", "show key chain"],
            ),
            ("cisco_xr", &["show running-config | utility egrep bgp"]),
            ("juniper_junos", &["show configuration | display set"]),
            (
                "mikrotik_routeros",
                &[
                    "/ppp secret print",
                    "/ppp secret print detail",
                    "/ppp secret get 0",
                    "/ppp secret get 0 name",
                    "/ppp secret get 0 profile",
                    "/ppp secret get 0 service",
                    "/ppp secret print proplist=name,profile,service",
                    "/interface wireguard get wg1 public-key",
                    "/interface wireguard print proplist=name,public-key,listen-port",
                    "/interface get ether1 name",
                    "/ip service get ssh port",
                    "/ip ssh get host-key-size",
                    "/snmp community get 0 addresses",
                    ":put [/system resource get uptime]",
                ],
            ),
        ],
    );
    says("linux", "sysctl -n -a", &["keys", "net.ipv4.ip_forward"]);
    says(
        "cisco_nxos",
        "show running-config | cut -c 20-200",
        &["password"],
    );
}

/// `sudo` can wait for a password in a session nobody looks at, and makes every
/// file readable.
#[test]
fn sudo_does_not_run_by_itself() {
    rule(
        &[(
            "linux",
            &[
                "sudo ss -tulpn",
                "sudo -n ss -tulpn",
                "sudo cat /etc/shadow",
                "doas ls",
            ],
        )],
        &[("linux", &["ss -tulpn"])],
    );
    says("linux", "sudo ss -tulpn", &["sudo", "terminal"]);
}

/// One form of `awk` and nothing else of it, since the rest is a language with
/// `system()`; and programs that were missing.
#[test]
fn the_reads_of_a_linux_administrator_are_reads_in_their_plain_forms() {
    rule(
        &[(
            "linux",
            &[
                "uptime | awk '{system(\"reboot\")}'",
                "uptime | awk '{print $1 > \"x\"}'",
                "uptime | awk '{print $1 | \"sh\"}'",
                "uptime | awk '{print $123}'",
                "uptime | awk -f x",
                "uptime | awk -F '{print $1}' x",
                "uptime | awk '{getline; print $1}'",
                "uptime | awk \"{print $1}\"",
                "netstat -ci",
                "tc qdisc del dev eth0 root",
                "tc -b x",
                "brctl delbr br0",
                "conntrack -F",
                "conntrack -D",
                "birdc configure",
                "birdc down",
                "birdc show protocols \\; down",
                "vtysh -c \"configure terminal\"",
                "vtysh -c \"show version\" -c \"configure terminal\"",
                "vtysh -c \"show version\" x",
                "vtysh -c \"show run | redirect x\"",
                "findmnt -x --poll",
                "lsof -i :80 -r 1",
                "smartctl -t long /dev/sda",
                "smartctl -s off /dev/sda",
                "docker rm x",
                "docker exec x sh",
                "qm stop 100",
                "mount /dev/sda1 /mnt",
                "mount | column -t -n x; reboot",
                "cat /proc/net/bonding/../../kcore",
            ],
        )],
        &[(
            "linux",
            &[
                "ps aux | awk '{print $2}'",
                "df -h | awk '{print $1, $5}'",
                "cat /etc/passwd | awk -F: '{print $1}'",
                "tc -s qdisc show dev eth0",
                "tc -s class show dev eth0",
                "brctl show",
                "conntrack -C",
                "birdc show protocols",
                "birdc show route",
                "birdc show status",
                "vtysh -c \"show ip bgp summary\"",
                "vtysh -c 'show ip route'",
                "findmnt",
                "lsof -i :80",
                "smartctl -H /dev/sda",
                "getent hosts example.com",
                "docker ps",
                "qm list",
                "mount | column -t",
                "netstat -i",
            ],
        )],
    );
}

/// A command that takes the device away does so in every form: with slashes, in
/// braces, and in a text that the device keeps and runs at night.
#[test]
fn a_dangerous_command_is_dangerous_in_every_form_it_can_be_written_in() {
    let (registry, _) = Registry::builtin();
    for (id, lines) in [
        (
            "mikrotik_routeros",
            &[
                "/system/reboot",
                ":do {/system reboot} on-error={}",
                ":if (1=1) do={ /system/reboot }",
                "/system package update install",
                "/system/package/update/install",
                "/system scheduler add name=x interval=1d on-event=\"/system reboot\"",
                "/system/scheduler/add name=x on-event=\":delay 5; /system/reboot\"",
                "/system scheduler add name=x on-event={/system reboot}",
                "/system script add name=x source=\"/log info x\\r\\n/system reboot\"",
                "/system script set x source = \"/system\\_reset-configuration\"",
                "/tool netwatch add host=10.0.0.1 down-script=\"/system reboot\"",
                "/ppp profile set default on-up=\"/system reboot\"",
                "/ip dhcp-server set dhcp1 lease-script=\"/system reboot\"",
                "/system script add name=a source=\"/system script add name=b source=\\\"/system reboot\\\"\"",
                "/system script add name=a source=\"/system\\r\\nreboot\"",
                "/system; reboot",
                "/system {reboot}",
                "/sys\nreb",
                "/system\nbackup\nload name=x",
                "/ip address\n/user\nremove [find]",
                "/ip address\n.. ..\nfile remove x",
                "/system \\\nreboot",
                "/system re\\\n    boot",
                "[[:parse \"/system reboot\"]]",
                // The console runs an action by its first letters. What may be
                // left out is what the two routers list beside it
                // (`/console inspect request=child`).
                "/system reset",
                "/sys/rese no-defaults=yes",
                "/system shut",
                "/sys pack up i",
                "/system package unins wireless",
                "/system package apply-changes",
                "/system backup lo name=x",
                "/system script ru x",
                "/system script r 0",
                "/system routerboard upg",
                "/file rem x",
                "/file r x",
                "/user rem 0",
                "/certificate rem [find]",
                "/disk format-drive usb1",
                "/imp x.rsc",
                ":import x.rsc",
                // And a parameter by its first letters, or without its `=`: an
                // entry written like this was made on 7.16.2.
                "/system scheduler add name get on-event \"/system reboot\" interval 1d",
                "/system script add name=x source \"/system reboot\"",
                "/tool netwatch add host=10.0.0.1 down=\"/system reboot\"",
                "/tool netwatch add host=10.0.0.1 up-script \"/file remove x\"",
                // Nothing can verify or undo what these two bring or carry away.
                "/tool fetch url=http://192.0.2.1/x",
                "/tool/fe url=http://192.0.2.1/x",
            ][..],
        ),
        (
            "cisco_ios",
            &[
                "action 1.0 cli command \"reload\"",
                "action 1.0 cli command \"write erase\"",
                "cli write erase",
                "act 1.0 cl com \"reload\"",
            ],
        ),
        ("cisco_nxos", &["action 1.0 cli reload"]),
        (
            "juniper_junos",
            &[
                "set event-options policy p then execute-commands commands \"request system reboot\"",
                "set ev policy p then execute-commands comm \"request system reboot\"",
            ],
        ),
    ] {
        for line in lines {
            let class = judge(&registry, id, line).class;
            assert_eq!(class, CommandClass::Dangerous, "{id}: {line}");
        }
    }
    // The same words where they are only text.
    for (id, line) in [
        (
            "mikrotik_routeros",
            "/ip address add address=10.0.0.1/24 interface=ether1 comment=\"/system reboot helps\"",
        ),
        (
            "mikrotik_routeros",
            "/system script add name=x source=\"/log info \\\"system reboot\\\"\"",
        ),
        ("mikrotik_routeros", "/system identity set name=reboot"),
        // What only begins like one, or is ordinary housekeeping.
        ("mikrotik_routeros", "/system backup save name=x"),
        ("mikrotik_routeros", "/export file=x"),
        ("mikrotik_routeros", "/interface bridge host flush"),
        ("mikrotik_routeros", "/user reset x"),
        ("mikrotik_routeros", "/ip address remove 0"),
        (
            "mikrotik_routeros",
            "/tool netwatch add host=10.0.0.1 down-script=\"/log info down\"",
        ),
        (
            "mikrotik_routeros",
            "/system package update set channel=stable",
        ),
        ("mikrotik_routeros", "/ip address\nremove [find]"),
        ("mikrotik_routeros", "/user\n/ip address\nremove [find]"),
        (
            "mikrotik_routeros",
            "/ip address add address=10.0.0.1/24 \\\n    interface=ether1",
        ),
        ("cisco_ios", "description reload the uplink first"),
        ("cisco_ios", "action 1.0 cli command \"show version\""),
    ] {
        let class = judge(&registry, id, line).class;
        assert_eq!(class, CommandClass::Change, "{id}: {line}");
    }
}

// ----------------------------------------------------------- reasons

/// A refusal that does not say what to do instead costs somebody an evening.
#[test]
fn a_refusal_names_what_is_in_the_way() {
    for (id, line) in [
        ("arista_eos", "show run | include vlan|interface"),
        ("cisco_nxos", "show run | include vlan|interface"),
        ("cisco_xr", "show run | include vlan|interface"),
        ("juniper_junos", "show configuration | match vlan|interface"),
    ] {
        says(id, line, &["quotation marks", "`\"…|…\"`"]);
    }
    says(
        "arista_eos",
        "show log | egrep 'a|b'",
        &["between `\"`, not between `'`"],
    );
    says("mikrotik_routeros", "/ping 10.0.0.1", &["count="]);
    says("linux", "ping 10.0.0.1", &["-c"]);
    says("juniper_junos", "ping 10.0.0.1", &["count"]);
    says("linux", "grep x /opt/app/app.conf", &["/opt/app/app.conf"]);
}

/// `/etc/network/interfaces` may be read, and can hold the keys of a radio.
#[test]
fn the_keys_of_a_radio_are_found_in_what_a_read_of_linux_shows() {
    let (registry, _) = Registry::builtin();
    let text = "iface wlan0 inet dhcp\n    wpa-ssid Office\n    wpa-psk My Long Key\n\
                iface wlan1 inet static\n    wireless-key s:abcde\n    address 192.0.2.1\n";
    let found: Vec<&str> = registry
        .get("linux")
        .unwrap()
        .secrets_in(text)
        .iter()
        .map(|secret| secret.value)
        .collect();
    assert_eq!(found, ["My Long Key", "s:abcde"]);
}
