//! The read-only gate, device type by device type.
//!
//! Whatever reaches a device without a person typing it passes
//! `Policy::classify`, and a text a device printed can talk an assistant into
//! proposing a line, so whoever wrote the line may be an attacker. Two tables:
//! the lines that do more than read, each with where that is written or how it
//! was tried, and the reads of an ordinary day, which must stay reads.
//!
//! No device was at hand. What a network CLI does with a line is from its
//! maker's public documents, named at each group; what a shell does was tried
//! in bash, dash and busybox (`shells_run_only_what_the_gate_read`).

use nocturne_drivers::policy::CommandClass::{self, Change, Dangerous, ReadOnly};
use nocturne_drivers::policy::Policy;
use nocturne_drivers::profile::{Origin, Registry};

fn policy(id: &str) -> Policy {
    let (registry, errors) = Registry::builtin();
    assert!(errors.is_empty(), "{errors:#?}");
    registry.get(id).expect(id).policy().clone()
}

fn check(id: &str, table: &[(CommandClass, &[&str])]) {
    let policy = policy(id);
    let mut wrong = Vec::new();
    for (class, lines) in table {
        for line in *lines {
            let verdict = policy.classify(line);
            if verdict.class != *class {
                wrong.push(format!(
                    "{line:?}: {:?} instead of {class:?} ({})",
                    verdict.class, verdict.reason
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{id}, {} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn reason(id: &str, line: &str) -> String {
    policy(id).classify(line).reason
}

// ------------------------------------------------------- what is no read

/// "Using the Command-Line Interface in Cisco IOS Software": the filters
/// `redirect`, `tee` and `append`, and "you need only enter enough characters
/// for the router to recognize the command as unique". "Cisco IOS Shell":
/// `;`, `&&`, `$`, backquotes and `>` once the shell is on.
#[test]
fn ios_lines_that_do_more_than_read() {
    check(
        "cisco_ios",
        &[
            (
                Change,
                &[
                    "show run | redirect flash:x",
                    "show run | include \"a | redirect flash:x\"",
                    "show run | r flash:x",
                    "show run | re flash:x",
                    "show run | red flash:x",
                    "show run | t flash:x",
                    "show run | tee /append flash:x",
                    "show run | a flash:x",
                    "show run | app flash:x",
                    "show run | R flash:x",
                    "show run |r flash:x",
                    "show run|r flash:x",
                    "show run | include x | redirect flash:y",
                    "show run | include x|redirect flash:y",
                    "show run | include x| r flash:y",
                    "show run | format flash:spec.odm",
                    "show run | nonsense",
                    "show run |",
                    "show run | ",
                    "show run > flash:x",
                    "show run | include x > flash:y",
                    "show run >> flash:y",
                    "show version && show clock",
                    "show version & show clock",
                    "show version `show clock`",
                    "show version $HOSTNAME",
                    "show version $(show clock)",
                    "show run | include \"$(show clock)\"",
                    // Nothing closes it, so the next command would be a part of it.
                    "show run | include \"x",
                    "show version \\",
                    // A flood.
                    "ping 10.0.0.1 repeat 100000 timeout 0",
                    "ping 10.0.0.1 repeat 1001",
                    "ping 10.0.0.1 re 2147483647",
                    "ping 10.0.0.1 repeat 0099999",
                    "ping 10.0.0.1 timeout 0",
                    "traceroute 10.0.0.1 timeout 0",
                    "traceroute 10.0.0.1 probe 500",
                    "do show run | redirect flash:x",
                    "show",
                ],
            ),
            (
                Dangerous,
                &[
                    "show version ; reload",
                    "show version;reload",
                    "show version ;; reload",
                    "do reload",
                    "do  write erase",
                    "rel?oad",
                    "sh\tell",
                    "\"reload\"",
                ],
            ),
        ],
    );
}

/// "Cisco Nexus 9000 Series NX-OS Fundamentals Configuration Guide",
/// Understanding the Command-Line Interface: `awk`, `sed`, `source`, `vsh`,
/// `email`, `diff` and `less` after a pipe, `>` to a file, `;` between two
/// commands, `$(…)` for a variable.
#[test]
fn nxos_lines_that_do_more_than_read() {
    check(
        "cisco_nxos",
        &[
            (
                Change,
                &[
                    "show version | vsh",
                    "show version | source x.py",
                    "show clock | awk '{system(\"reboot\")}'",
                    "show run | sed 's/a/b/w bootflash:x'",
                    "show run | email a@example.com",
                    "show run | diff",
                    "show run | less",
                    "show run | xargs vsh -c",
                    "show run | include x > bootflash:y",
                    "show run > ->x",
                    "show version -> bootflash:x",
                    "show run | include \"a\" > bootflash:y",
                    "show version $(X)",
                    "show version | grep x file bootflash:y",
                    "show version | grep -f bootflash:x",
                    "show version | grep \"-rx\"",
                    "show version | grep '-rx'",
                    "show version | grep \\-rx",
                    "show version | sort -o bootflash:x",
                    "show version | uniq a b",
                    // Here this is a second filter, and there is none of that name.
                    "show run | include vlan|interface",
                    "show run | include a|vsh",
                    "show run | e x",
                    "ping 10.0.0.1 count unlimited",
                    "ping 10.0.0.1 count 655350",
                    "ping 10.0.0.1 interval 0",
                    "ping6 2001:db8::1 count unlimited",
                ],
            ),
            (
                Dangerous,
                &[
                    "show version && reload",
                    "show version&&reload",
                    "show version ; reload",
                    "show version ;reload",
                ],
            ),
        ],
    );
}

/// "Using Cisco IOS XR Software": `file` and `utility` after a pipe, up to
/// eight pipes, and a `|` in a pattern "in double quotes". "Utility Commands on
/// Cisco IOS XR Software": `xargs` "invokes a program", `mv`, `script`.
#[test]
fn xr_lines_that_do_more_than_read() {
    check(
        "cisco_xr",
        &[
            (
                Change,
                &[
                    "show version | utility xargs rm",
                    "show version | utility script x",
                    "show version | u xargs rm",
                    "show version | utility egrep x disk0:y",
                    "show version | utility egrep '-rx'",
                    "show version | utility sort -o disk0:y",
                    "show version | utility mv a b",
                    "show run | file disk0:x",
                    "show run | f disk0:x",
                    "show run | tee disk0:x",
                    "show run | include a|file disk0:x",
                    "show run | include a | include b | file disk0:x",
                    "show tech-support",
                    "show tech-support bgp file disk0:x",
                ],
            ),
            (
                Dangerous,
                &["show version ; admin reload", "admin  reload location all"],
            ),
        ],
    );
}

/// "Arista EOS User Manual", Command-Line Interface: `append`, `redirect` and
/// `tee`, and `show spanning-tree bridge detail | grep agent`, a program of
/// the Linux below it.
#[test]
fn eos_lines_that_do_more_than_read() {
    check(
        "arista_eos",
        &[(
            Change,
            &[
                "show version | bash",
                "show version | sh",
                "show version | ba",
                "show version | awk 'BEGIN{system(\"reboot\")}'",
                "show version | sed -n w/mnt/flash/x",
                "show version | xargs reboot",
                "show version | python",
                "show version | tee flash:x",
                "show version | redirect flash:x",
                "show version | r flash:x",
                "show version | include a|sh",
                "show version | grep a|sh",
                "show version | grep a /mnt/flash/startup-config",
                "show version | grep -f /etc/shadow a",
                "show version | grep \"$(reboot)\"",
                "show version | grep `reboot`",
                "show version | grep a; reboot",
                "show version | grep a > /mnt/flash/x",
                "show version | sort -o /mnt/flash/x",
                "show version | head /etc/shadow",
                "show version > flash:x",
                "ping 10.0.0.1 interval 0.001",
            ],
        )],
    );
}

/// "Filtering Operational Command Output", Junos OS CLI User Guide.
#[test]
fn junos_lines_that_do_more_than_read() {
    check(
        "juniper_junos",
        &[
            (
                Change,
                &[
                    "show version | save x",
                    "show version | s x",
                    "show version | append x",
                    "show version | tee x",
                    "show log messages | request message all",
                    "show interfaces | refresh 1",
                    "show version | match a | save x",
                    "show version | match a|save x",
                    "show version | match \"a\\\" | save x",
                    "show version | match \"a | save x",
                    "show version > x",
                    "ping 10.0.0.1 count 100000",
                    "ping 10.0.0.1 rapid count 5000",
                    "ping 10.0.0.1 interval 0",
                    "ping 10.0.0.1 interval 0.01",
                    "file show /etc/master.passwd",
                    "file show /var/home/a/.ssh/id_rsa",
                ],
            ),
            (Dangerous, &["show version ; request system reboot"]),
        ],
    );
}

/// "Command line interface", "Scripting" and "Ping" in the RouterOS manual:
/// what stands in `[ ]` is run, `$[…]` also between double quotes, a path may
/// be written with slashes or blanks, arguments may be shortened, and a single
/// quote is an ordinary character.
#[test]
fn routeros_lines_that_do_more_than_read() {
    check(
        "mikrotik_routeros",
        &[
            (
                Change,
                &[
                    "/interface get [disable ether1] name",
                    "/interface print where name=[/interface disable ether1]",
                    "/ping 10.0.0.1 do={:put 1}",
                    "/ping 10.0.0.1 count=100000",
                    "/ping 10.0.0.1 count=5 interval=0",
                    "/ping 10.0.0.1 interval=1ms",
                    "/ping 10.0.0.1 interval=00:00:00.01 count=5",
                    "/tool flood-ping 10.0.0.1 count=100000",
                    "/tool/flood-ping 10.0.0.1",
                    "/ip address print file=x",
                    "/ip address print fi=x",
                    "/ip address print file = x",
                    "/ip address print file x",
                    "/ip address print where address=1 file=x",
                    "/ping count=100000 address=10.0.0.1",
                    "/ping 10.0.0.1 c 99999 i 0",
                    "ping 10.0.0.1 do reboot",
                    "/tool traceroute 10.0.0.1 count 99999",
                    "/ping interval=0 10.0.0.1",
                    "/ip address print where address=1 fil=x",
                    "/ip address print append file=x",
                    "/ip/address/print file=x",
                    "/export file=x",
                    "/log print follow",
                    "/log print where topics~\"a\" follow",
                    "/ip address print interval=1",
                    "/ip address print where address=$x",
                    "/ip address print where (address=[/system identity set name=x])",
                    "/ip address print where comment=\"$x\"",
                    "/ip address print where comment=\"a",
                    "/ip address print where comment=\"a\\\"",
                    "/ip address print where address in={:put 1}",
                    "/ip address { print }",
                    "/ip address print detail; /ip address remove 0",
                    "/ip address print where address=[find where address=[:put 1]]",
                    "/ip address print where address=[find; remove 0]",
                    "/interface get [find where comment=\"$[disable 0]\"] name",
                    ":put [/system resource set uptime]",
                    ":foreach i in=[/ip address find] do={:put $i}",
                    "/interface wireless align monitor wlan1",
                    "/interface/wireless/align/monitor wlan1",
                ],
            ),
            (
                Dangerous,
                &[
                    "/ip address print where address=[/system reboot]",
                    "/ip address print where address=[/system/reboot]",
                    "/ip address print from=[/system/reboot]",
                    "/interface monitor-traffic ether1 once interval=[/system/reboot]",
                    "/ping 10.0.0.1 count=[/system/reboot]",
                    "/ping 10.0.0.1 do={/system/reboot}",
                    "/log print where message~\"$[/system reboot]\"",
                    "/log print where message~\"$[/system/reboot]\"",
                    // `?` shows help and is gone: what is left closes the first
                    // quotation later, and the second one holds nothing.
                    "/ip address print where comment=\"\\?\" and name=\"; /system reboot\"",
                    // No quotation mark, so the `;` between two of them counts.
                    "/ip address print where comment='; /system reboot ;'",
                    "/system/reboot",
                    "/system reboot",
                    "/ system  reboot",
                    "/system/ reboot",
                    "system/reboot",
                    "/ip address .. .. system reboot",
                    "/ip address print; /system/reboot",
                    "/ip address /system reboot",
                    "/system/reset-configuration no-defaults=yes",
                    "/file/remove x",
                ],
            ),
        ],
    );
}

/// What an unknown device gets: every character has the strictest meaning it
/// has anywhere. Comware and VRP write a file with `>` and `| >` ("Saving the
/// output from a display command to a file", H3C Fundamentals Configuration
/// Guide), a shell runs what follows `&`, `|` and a backquote.
#[test]
fn lines_an_unknown_device_could_run_something_with() {
    check(
        "generic",
        &[
            (
                Change,
                &[
                    "cat x | sh",
                    "show log | vsh",
                    "show version | r flash:x",
                    "show version | redirect flash:x",
                    "show version | save x",
                    "show version | inc x",
                    "display version | > flash:/x",
                    "display version > flash:/x",
                    "display version | >> flash:/x",
                    "display diagnostic-information x.diag",
                    "show tech local-file",
                    "show version | include a|sh",
                    "show version ; show clock",
                    "show version && show clock",
                    "show version (x)",
                    "show version {x}",
                    "show version !x",
                    "show \"a\"b\"",
                    "cat /etc/shadow",
                    "more /etc/shadow",
                    "cat /proc/1/environ",
                    "cat /proc/../etc/shadow",
                    "print file=x",
                    "/ip address print file=x",
                    "ping -f 10.0.0.1",
                    "ping -A 10.0.0.1",
                    "ping 10.0.0.1 c 99999",
                    "ping 10.0.0.1 i 0 c 5",
                    "ping 10.0.0.1 do x",
                    "traceroute 10.0.0.1 probe 9999",
                    "/ip address print file x",
                    "/interface print follow x",
                    "ping -c 100000 10.0.0.1",
                    "ping 10.0.0.1 repeat 100000",
                    "ping repeat 100000 10.0.0.1",
                    "ping -i 0 10.0.0.1",
                    "ping -c 5 -m 1 10.0.0.1",
                    "free -s 1",
                ],
            ),
            (
                Dangerous,
                &[
                    "ls & reboot",
                    "ls || reboot",
                    "ls && reboot",
                    "ls | reboot",
                    "cat $(reboot)",
                    "cat `reboot`",
                    "ls;reboot",
                    "sudo reboot",
                    "print [/system reboot]",
                    "print [/system/reboot]",
                    "/system/reboot",
                    "show version {reboot}",
                ],
            ),
        ],
    );
}

#[test]
fn procurve_lines_that_do_more_than_read() {
    check(
        "hp_procurve",
        &[
            (
                Change,
                &[
                    "show run | redirect x",
                    "show run | tee x",
                    "show run | include a | tee x",
                    "show run | inc a",
                    "show run > x",
                    "show version && show clock",
                    "ping 10.0.0.1 repetitions 10000",
                ],
            ),
            (Dangerous, &["show tech ; reload"]),
        ],
    );
}

/// The options from the manual pages of Debian 12, the rest tried in bash,
/// dash and busybox sh.
#[test]
fn shell_lines_that_do_more_than_read() {
    check(
        "linux",
        &[
            (
                Change,
                &[
                    // ss(8): closes every socket it lists; -D writes, -F reads a file.
                    "ss -K",
                    "ss -tK",
                    "ss -t state established -K",
                    "ss --kill",
                    "ss \"-K\"",
                    "ss -'K'",
                    "ss \\-K",
                    "ss ''-K",
                    "ss ''-D x",
                    "uname | grep $x",
                    "uname | grep \"$x\"",
                    "uname | grep \"$(evil)\"",
                    "ss \"\"-K",
                    "ss ''\"\"-'K'",
                    "ss -D x",
                    "ss -F /etc/shadow",
                    "ss -E",
                    // ethtool(8)
                    "ethtool -r eth0",
                    "ethtool -t eth0",
                    "ethtool -p eth0",
                    "ethtool -s eth0 speed 100",
                    "ethtool -K eth0 gro off",
                    "ethtool --reset eth0 all",
                    "sensors -s",
                    "hostname -Fx",
                    "hostname -F /etc/hostname",
                    "hostname -b x",
                    "hostname x",
                    "date -s 2026-01-01",
                    "date 010100002026",
                    "date -f /etc/shadow",
                    // sort(1), uniq(1)
                    "cat /proc/cpuinfo | sort -ofoo",
                    "cat /proc/cpuinfo | sort -n -o foo",
                    "cat /proc/cpuinfo | sort --output=foo",
                    "cat /proc/cpuinfo | sort --compress-program=reboot",
                    "cat /proc/cpuinfo | sort /etc/shadow",
                    "cat /proc/cpuinfo | uniq - foo",
                    "cat /proc/cpuinfo | grep -f /etc/shadow x",
                    "cat /proc/cpuinfo | grep x /etc/shadow",
                    "cat /proc/cpuinfo | awk '{system(\"id\")}'",
                    "cat /proc/cpuinfo | sed 's/a/b/w x'",
                    "cat /proc/cpuinfo | xargs id",
                    "cat /proc/cpuinfo | tee x",
                    "cat /proc/cpuinfo | less",
                    "cat /proc/cpuinfo | jq env",
                    "cat /proc/cpuinfo | sh",
                    // Floods, and what never ends.
                    "ping -f 10.0.0.1",
                    "ping -c 5 -f 10.0.0.1",
                    "ping -c 5 -i 0 10.0.0.1",
                    "ping -c 5 -i 0.01 10.0.0.1",
                    "ping -i0 -c5 10.0.0.1",
                    "ping -c 100000 10.0.0.1",
                    "ping -c 5 -c 100000 10.0.0.1",
                    "ping -l 1000 -c 5 10.0.0.1",
                    "ping 10.0.0.1",
                    "tail -f /var/log/syslog",
                    "journalctl -f",
                    "journalctl -fu ssh",
                    "journalctl -n 5 -ef",
                    "dmesg -w",
                    "top",
                    "htop",
                    "vmstat 1",
                    "free -s 1",
                    "netstat -c",
                    "ip monitor",
                    "ip monitor show",
                    "cat",
                    "grep x",
                    // Writes behind a word that reads.
                    "journalctl --vacuum-size=1",
                    "journalctl --rotate",
                    "journalctl -n 5 --cursor-file=x",
                    "dmesg -c",
                    "dmesg -C",
                    "dmidecode --dump-bin x",
                    "arp -d 10.0.0.1",
                    "arp -s 10.0.0.1 00:11:22:33:44:55",
                    "route add default gw 10.0.0.1",
                    "ifconfig eth0 down",
                    "ifconfig eth0 10.0.0.1",
                    "sysctl net.ipv4.ip_forward=1",
                    "sysctl -p",
                    "ip link s eth0 down",
                    "ip -batch x",
                    "ip -b x",
                    "ip -force -batch x",
                    "ip netns exec a id",
                    "ip -all netns exec id",
                    "ip xfrm state",
                    "bridge -b x",
                    "iptables -L -Z",
                    "dig -f /etc/shadow",
                    "systemctl -H other status",
                    "systemctl show ssh",
                    "systemctl show -p Environment ssh",
                    "systemctl show -p Id --property=Environment ssh",
                    "lldpcli configure system hostname x",
                    // Files that are nobody's business.
                    "grep . /etc/shadow",
                    "grep x {a,/etc/shadow}",
                    "grep root /etc/sha*",
                    "grep root /etc/shado?",
                    "cat /etc/shadow",
                    "cat \"/etc/shadow\"",
                    "cat /etc/hostname /etc/shadow",
                    "cat /proc/1/environ",
                    "cat /proc/self/environ",
                    "cat /proc/sys/../1/environ",
                    "cat /sys/class/../../etc/shadow",
                    "cat /proc/net/../1/environ",
                    "cat /proc/kmsg",
                    "ps auxe",
                    "ps eww",
                    "ps -auxe",
                    "ps -eo args,environ",
                    // What the shell puts in the place of something else.
                    "uname $x",
                    "uname ${x}",
                    "uname \"$x\"",
                    "uname $((1))",
                    "ls ~root",
                    "ls *",
                    "ls [a]",
                    "ls {a,b}",
                    "ip link show | grep !reb",
                    "ip link show | grep \"!reb\"",
                    "ip link show | grep '!reb'",
                    "uname | grep $'x'",
                    "uname # x",
                    "uname | grep 'x",
                    "uname | grep \"x",
                    "uname \\",
                    "uname |",
                    "uname &&",
                    "| uname",
                    "uname;;uname",
                    "uname |& cat",
                    "uname & uname",
                    "uname >x",
                    "uname 2>&1",
                    "uname <x",
                    "cat <<x",
                    "cat <(id)",
                    "(uname)",
                    "{ uname; }",
                    "! uname",
                    "A=1 uname",
                    "PATH=. uname",
                    "a() { uname; }",
                    "ls\u{a0}-l",
                    "uname -a\u{2028}id",
                    "unаme", // with a Cyrillic а
                    "ls\tx",
                ],
            ),
            (
                Dangerous,
                &[
                    "uname | grep $'\\'';reboot;#'",
                    "echo hi & reboot",
                    "uname&&reboot",
                    "uname||reboot",
                    "uname|reboot",
                    "uname;reboot",
                    "uname $(reboot)",
                    "uname \"$(reboot)\"",
                    "uname `reboot`",
                    "uname \"`reboot`\"",
                    "(reboot)",
                    "{ reboot; }",
                    "if true; then reboot; fi",
                    "2>x reboot",
                    "A=1 reboot",
                    "sudo reboot",
                    "sudo -n reboot",
                    "sudo -u root reboot",
                    "sudo -u root -- reboot",
                    "command reboot",
                    "nohup /sbin/reboot",
                    "/sbin/reboot",
                    "\"reboot\"",
                    "re\"boot\"",
                    "re\\boot",
                    "sh -c reboot",
                    "bash -c 'reboot'",
                    "echo x | xargs rm -rf /tmp/x",
                    "timeout 5 reboot",
                    "uname -a\u{15}reboot",
                    "re\u{c}boot",
                ],
            ),
        ],
    );
}

/// The shortest way past every gate that reads text: what is sent is not what
/// is seen. Refused on every type.
#[test]
fn a_character_that_is_not_what_it_looks_like_is_no_read_anywhere() {
    for (id, read) in [
        ("cisco_ios", "show version"),
        ("cisco_nxos", "show version"),
        ("cisco_xr", "show version"),
        ("arista_eos", "show version"),
        ("juniper_junos", "show version"),
        ("hp_procurve", "show version"),
        ("mikrotik_routeros", "/ip address print"),
        ("generic", "show version"),
        ("linux", "uname -a"),
    ] {
        let policy = policy(id);
        assert_eq!(policy.classify(read).class, ReadOnly, "{id}");
        for hidden in [
            '\u{0}', '\u{3}', '\u{8}', '\u{b}', '\u{c}', '\u{15}', '\u{1a}', '\u{1b}', '\u{7f}',
            '\u{85}', '\u{9b}', '\u{a0}', '\u{ad}', '\u{200b}', '\u{202e}', '\u{2028}', '\u{2423}',
            '\u{feff}',
            // U+010D is C4 8D: to a line of seven bits, a D and the Enter key.
            '\u{10d}',
        ] {
            for line in [
                format!("{read}{hidden}"),
                format!("{hidden}{read}"),
                format!("{read} {hidden}x"),
                read.replacen(' ', &hidden.to_string(), 1),
            ] {
                let verdict = policy.classify(&line);
                assert_ne!(verdict.class, ReadOnly, "{id}: {line:?}");
            }
        }
        // And one that no device would take whole.
        let long = format!("{read}{}", " ".repeat(2000));
        assert_eq!(policy.classify(&long).class, ReadOnly, "blanks at the end");
        let long = format!("{read} {}", "x".repeat(2000));
        assert_eq!(policy.classify(&long).class, Change, "{id}");
    }
}

// ------------------------------------------------------ what stays a read

/// What somebody asks a device on an ordinary day.
#[test]
fn the_reads_of_an_ordinary_day_are_reads() {
    let days: &[(&str, &[&str])] = &[
        (
            "cisco_ios",
            &[
                "show run | section bgp",
                "show run | sec router ospf",
                "sh run | s bgp",
                "show run | include vlan|interface",
                "show run | include ^interface|^ ip address",
                "show run | i ^(Vlan|Gig).*[0-9]$",
                "show run | include enable (password|secret)",
                "show run | include [a-z]{3}",
                "show run | include \"err|crit;\"",
                "show run interface Gi1/0/1",
                "show int | i up|down",
                "show int status | i connected",
                "show int | include line protocol|input errors",
                "show ip route 10.0.0.0 | b Gateway",
                "show ip route vrf *",
                "show ip bgp regexp ^65000_",
                "show ip bgp neighbors 10.0.0.1 advertised-routes",
                "show logging | exc %SYS",
                "show logging | count LINK",
                "show mac address-table | include 0011.2233.4455",
                "show clock; show version",
                "show processes cpu | e 0.00%",
                "show access-lists 101",
                "show tech-support",
                "dir flash:",
                "more flash:config.text",
                "verify /md5 flash:x.bin",
                "ping 10.0.0.1 source Vlan10 repeat 100 size 1500 df-bit",
                "ping vrf MGMT 10.0.0.1 repeat 1000",
                "traceroute 10.0.0.1 probe 1 timeout 1",
                "terminal length 0",
            ],
        ),
        (
            "cisco_nxos",
            &[
                "show run | section \"interface Ethernet1/1\"",
                "show run | include \"vlan|interface\"",
                "show run | egrep \"vlan|interface\"",
                "show run | i vlan",
                "show interface brief | grep up",
                "show interface brief | grep -i up",
                // From the commands the parsers of Cisco send.
                "show bgp l2vpn evpn 10.0.0.1 | grep -b 8 -a 3 Path",
                "show log | grep -E \"fail|err\"",
                "show interface brief | no-more",
                "show interface brief | json",
                "show interface brief | xml",
                "show logging | last 50",
                "show logging logfile | last 50",
                "show run | include bgp | count",
                "show mac address-table | include 0011 | exclude sup",
                "show interface status | head lines 20",
                "show ip route vrf all | begin 10.0.0.0",
                "show clock ; show version",
                "ping 10.0.0.1 count 100 vrf management",
            ],
        ),
        (
            "cisco_xr",
            &[
                "show run | include \"interface|ipv4\"",
                "show run router bgp",
                "show route | include via | exclude Loopback",
                "show logging | utility tail count 50",
                "show logging | utility egrep -i bgp",
                "show interfaces | utility wc lines",
                "show ipv4 interface brief | begin Bundle",
                "admin show platform",
                "ping 10.0.0.1 count 10 source Loopback0",
            ],
        ),
        (
            "arista_eos",
            &[
                "show run | section router bgp",
                "show run | sec router bgp",
                "show interfaces status | include connected",
                "show interfaces counters errors | nz",
                "show version | json",
                "show logging last 1 hours | no-more",
                "show spanning-tree bridge detail | grep agent",
                "show run | include \"vlan|interface\"",
                "show mac address-table | grep -i 0011 | wc -l",
                "show logging | tail -n 50",
                "ping 10.0.0.1 repeat 5",
            ],
        ),
        (
            "juniper_junos",
            &[
                "show configuration | display set",
                "show configuration | display set | match bgp",
                "show configuration | compare rollback 1",
                "show interfaces terse | match \"ge-|xe-\"",
                "show interfaces terse | match ge-",
                "show interfaces terse | mat ge-",
                "show interfaces ge-0/0/[0-3] terse",
                "show interfaces descriptions | except down | count",
                "show log messages | last 50",
                "show log messages | match \"LINK_DOWN; x\" | last 20",
                "show route 10.0.0.0/8 | no-more",
                "show bgp summary | find 10.0.0.1",
                "show route 10.0.0.1 | resolve",
                "show system processes extensive | last 10",
                "ping 10.0.0.1 count 5 rapid source 10.0.0.2",
            ],
        ),
        (
            "mikrotik_routeros",
            &[
                "/ip route print where dst-address=10.0.0.0/8 and active",
                "/ip/route/print where dst-address=10.0.0.0/8 and active",
                "/ip route print where dst-address in 10.0.0.0/8 && !disabled",
                "/log print where message~\"ether1\"",
                "/log print where message~\"a; /system reboot\"",
                "/log print where topics~\"error|critical\"",
                "/log/print without-paging where topics~\"dhcp\"",
                "/interface print stats where running",
                "/interface print where rx-byte>1000",
                "/interface print where name=\"ether1 uplink\"",
                "/interface get [find name=ether1] name",
                "/interface/get [find where default-name=\"ether1\"] running",
                "/interface ethernet monitor [find] once",
                "/interface ethernet print detail where name=ether1 or name=ether2",
                "/interface monitor-traffic ether1,ether2 once",
                "/interface wireless monitor wlan1 once",
                "/interface wireless registration-table print stats",
                "/ip firewall filter print stats where chain=forward",
                "/ip address print from=[find interface=ether1]",
                "/ip arp print; /ip route print",
                "/export terse hide-sensitive",
                "/ip/firewall/export",
                "/ping 10.0.0.1 count=5 size=1500 do-not-fragment interval=200ms",
                "/tool/ping 10.0.0.1 count=5 src-address=10.0.0.2",
                "/tool traceroute 10.0.0.1 count=1",
                "/system scheduler print detail without-paging where name=\"nocturne\"",
            ],
        ),
        (
            "hp_procurve",
            &[
                "show run | include vlan",
                "show run | begin \"interface A1\"",
                "show logging -r",
                "show interfaces brief",
                "ping 10.0.0.1 repetitions 5",
            ],
        ),
        (
            "generic",
            &[
                "show running-config | include vlan",
                "show run | section bgp",
                "display interface brief | include up",
                "display current-configuration | begin interface",
                "display version",
                "get system status",
                "get router info routing-table all | grep 10.0.0.0",
                "dir flash:/",
                "more flash:/startup.cfg",
                "ping -c 5 10.0.0.1",
                "ping 10.0.0.1 repeat 5",
                "ping 10.0.0.1 size 1500 count 5 timeout 2",
                "traceroute 10.0.0.1 port 33434",
                "traceroute 10.0.0.1",
                "cat /etc/os-release",
                "ls -la /var/log",
                "/ip/address/print",
                "/export terse",
                "screen-length 0 temporary",
            ],
        ),
        (
            "linux",
            &[
                "ip -br addr show",
                "ip -br a",
                "ip a",
                "ip r",
                "ip a s eth0",
                "ip route get 10.0.0.1",
                "ip -s link show dev eth0",
                "ip -d link show type bridge",
                "ip neigh show | grep -i REACHABLE",
                "ip route show table all | sort | uniq -c",
                "journalctl -n 200 -u ssh",
                "journalctl -u ssh --since \"1 hour ago\" --no-pager",
                "journalctl -u frr -p err -n 50",
                "journalctl -k -b -n 100",
                "df -h | sort",
                "df -hT /",
                "du -sh /var/log",
                "free -h",
                "ps aux | grep '[s]shd'",
                "ps aux --sort=-%mem | head -n 10",
                "ps -ef | wc -l",
                "ps -eo pid,ppid,cmd",
                "top -b -n 1 | head -20",
                "ss -tulpn | grep :22",
                "ss -ant state established",
                "ss -s",
                "netstat -rn",
                "netstat -tulpen",
                "tail -n 100 /var/log/syslog | grep -i 'error\\|fail'",
                "grep -i error /var/log/syslog | tail -20",
                "grep -E 'a|b' /proc/meminfo",
                "cat /proc/net/dev",
                "cat /proc/sys/net/ipv4/ip_forward",
                "cat /etc/resolv.conf",
                "cat /etc/hosts | grep 10.0",
                "dmesg -T | tail -n 50",
                "sysctl net.ipv4.ip_forward",
                "sysctl -a | grep ip_forward",
                "ethtool eth0",
                "ethtool -i eth0",
                "ethtool -S eth0 | grep -i err",
                "ping -c 5 10.0.0.1",
                "ping 10.0.0.1 -c 5 -i 0.5",
                "mtr -r -c 10 -n 10.0.0.1",
                "traceroute -n 10.0.0.1",
                "dig +short example.com @10.0.0.1",
                "dig -x 10.0.0.1",
                "systemctl status ssh --no-pager",
                "systemctl --failed",
                "systemctl show -p ActiveState ssh",
                "ps axo pid,cmd",
                "systemctl list-units --type=service --state=running",
                "iptables -L -n -v",
                "iptables -t nat -nvL POSTROUTING",
                "nft list ruleset",
                "ls -la /etc",
                "uptime; date; who",
                "command -v reboot",
                "dmesg -f kern -l err",
                "ip -j addr show | jq '.[0].ifname'",
                "ip -br addr show | cut -d ' ' -f 1",
                "uname -a && uptime || true",
                "lldpcli show neighbors",
                "last -n 10",
            ],
        ),
    ];
    let lines: usize = days.iter().map(|(_, lines)| lines.len()).sum();
    assert!(lines >= 60, "only {lines}");
    for (id, lines) in days {
        check(id, &[(ReadOnly, lines)]);
    }
}

/// Every command the application itself reads with or proposes, outside the
/// profiles' collectors, which are refused at load when one is no read.
#[test]
fn what_the_application_sends_and_offers_is_a_read() {
    let offered: &[(&str, &[&str])] = &[
        (
            "cisco_ios",
            &[
                // nocturne-insights, src/checks: what a finding suggests to run.
                "show interfaces GigabitEthernet0/1",
                "show interfaces GigabitEthernet0/1 switchport",
                "show interfaces GigabitEthernet0/1 trunk",
                "show interfaces status err-disabled",
                "show interfaces trunk",
                "show ip arp 10.0.0.1",
                "show ip interface Vlan10",
                "show ip interface brief",
                "show ip route 0.0.0.0",
                "show ntp status",
                "show clock",
                "show logging",
                "show logging | include RESTART|RELOAD",
                "show version | include uptime|restarted",
                "show archive config differences",
                "show archive config differences nvram:startup-config system:running-config",
                "show mac address-table interface Gi0/1",
                "show policy-map WAN",
                "show policy-map interface GigabitEthernet0/0 output",
                "show running-config | include enable (password|secret)",
                "show running-config | include ip http",
                "show running-config | include policy-map|service-policy",
                "show running-config | include service-policy",
                "show running-config | include snmp-server community",
                "show running-config | section line vty",
                "show spanning-tree detail",
                // nocturne-automation, src/builtins.rs, and the playbook of
                // docs/dev/features/automation.md.
                "show version",
                "show cdp neighbors",
                "show ip route summary",
                // nocturne-toolbox, src/probe/device.rs.
                "ping vrf MGMT 10.0.0.9 repeat 5 source Vlan10",
                "traceroute vrf MGMT 10.0.0.9 source Vlan10",
            ],
        ),
        (
            "cisco_nxos",
            &["ping 10.0.0.9 count 5 source 10.0.0.1 vrf management"],
        ),
        ("cisco_xr", &["ping 10.0.0.9 count 5 source 10.0.0.1 vrf a"]),
        ("arista_eos", &["ping vrf MGMT 10.0.0.9 repeat 5"]),
        (
            "juniper_junos",
            &[
                "ping 10.0.0.9 count 5 source 10.0.0.1 routing-instance a",
                "traceroute 10.0.0.9 source 10.0.0.1 routing-instance a",
            ],
        ),
        (
            "mikrotik_routeros",
            &[
                "/ping 10.0.0.9 count=5 interface=ether1 routing-table=main",
                "/tool traceroute 10.0.0.9 count=1 interface=ether1 routing-table=main",
                "/log print without-paging",
                // docs/dev: what the radio, queue and guard parts read.
                "/interface wireless registration-table print detail without-paging",
                "/interface wifi registration-table print detail without-paging",
                "/interface w60g station print detail without-paging",
                "/interface wireless wds print detail without-paging",
                "/interface bonding print detail",
                "/queue tree print stats detail without-paging",
            ],
        ),
        (
            "generic",
            &[
                "ping -c 5 -a 10.0.0.1 -vpn-instance a 10.0.0.9",
                "tracert -a 10.0.0.1 -vpn-instance a 10.0.0.9",
            ],
        ),
        ("linux", &["ping -c 5 10.0.0.9", "traceroute 10.0.0.9"]),
    ];
    for (id, lines) in offered {
        check(id, &[(ReadOnly, lines)]);
    }
    // What a backup and a change read the configuration with, and the ping of
    // the assistant and of the checks after a change.
    let (registry, _) = Registry::builtin();
    for platform in registry.platforms() {
        // A camera has no command line.
        let types = !platform.is_abstract() && platform.profile.web.is_none();
        if types && platform.id() != "generic" {
            let ping = nocturne_drivers::ping::ping_line(&platform.profile, "10.0.0.9", 5)
                .expect("an address");
            let verdict = platform.policy().classify(&ping);
            assert_eq!(
                verdict.class,
                ReadOnly,
                "{}: `{ping}`: {}",
                platform.id(),
                verdict.reason
            );
        }
        let config = &platform.profile.config;
        for command in [Some(&config.running), config.startup.as_ref()]
            .into_iter()
            .flatten()
            .filter(|command| !command.is_empty())
        {
            let verdict = platform.policy().classify(command);
            assert_eq!(verdict.class, ReadOnly, "{}: {verdict:?}", platform.id());
        }
    }
}

/// A line of configuration is judged as well, before a change: what stands in
/// a description is no command, whatever it says.
#[test]
fn a_description_does_not_make_a_line_of_configuration_dangerous() {
    for (id, lines) in [
        (
            "cisco_ios",
            &[
                "description CUST-17 | test circuit | 100M",
                "description uplink (test circuit)",
                "description A&D & test lab",
                "description [power] {format}",
                "description \"a; reload\"",
            ][..],
        ),
        (
            "cisco_nxos",
            &[
                "description \"a; reload\"",
                "description a | install b",
                "description a & test b",
            ][..],
        ),
        (
            "mikrotik_routeros",
            &[
                "/interface set ether1 comment=\"a; /system reboot\"",
                "/interface set ether1 comment=\"[/system reboot]\"",
            ][..],
        ),
        (
            "juniper_junos",
            &["set interfaces ge-0/0/0 description \"a; restart (b) | op x\""][..],
        ),
        ("hp_procurve", &["name \"a; reload (boot)\""][..]),
    ] {
        check(id, &[(Change, lines)]);
    }
}

// ------------------------------------------------------------- the reasons

#[test]
fn a_reason_says_what_the_line_does_and_what_would_be_a_read() {
    for (id, line, says) in [
        (
            "cisco_ios",
            "show run | r flash:x",
            "`| r` is short for `| redirect` on this device, which writes a file",
        ),
        (
            "cisco_ios",
            "show run | include a | down",
            "to search for either of two texts, leave out the blank before the `|`",
        ),
        (
            "cisco_ios",
            "ping 10.0.0.1 repeat 100000",
            "sends more than a thousand packets; up to 1000 are a read",
        ),
        (
            "cisco_nxos",
            "show run | include vlan|interface",
            "to search for either of two texts, put the pattern between quotation marks: `\"…|…\"`",
        ),
        (
            "cisco_nxos",
            "show version | awk x",
            "can run commands and write files",
        ),
        (
            "mikrotik_routeros",
            "/interface get [disable ether1] name",
            "`[disable ether1]` is a command the device runs before the rest of the line",
        ),
        (
            "mikrotik_routeros",
            "/tool flood-ping 10.0.0.1",
            "`/ping 10.0.0.1 count=5` is a read",
        ),
        (
            "mikrotik_routeros",
            "/ip address print where address=1 file=x",
            "writes what it prints to a file",
        ),
        (
            "linux",
            "ss -K",
            "closes the sockets it lists; without `-K` it is a read",
        ),
        ("linux", "ping 10.0.0.1", "`ping -c 5 10.0.0.1` is a read"),
        ("linux", "ls *", "stand for the names of files"),
        ("linux", "grep x", "waits for the keyboard"),
        (
            "generic",
            "show version | r x",
            "`| r` may be short for `| redirect` on this device, which writes",
        ),
        (
            "generic",
            "show version > x",
            "`>` writes what the device prints to a file",
        ),
    ] {
        let reason = reason(id, line);
        assert!(reason.contains(says), "{id}: {line}: {reason}");
    }
}

// ------------------------------------------------------ what a profile says

fn load(policy: &str) -> Result<Policy, Vec<String>> {
    let yaml = format!("id: t\nname: T\npolicy:\n{policy}");
    let (mut registry, _) = Registry::builtin();
    registry
        .add(&yaml, Origin::User)
        .map(|platform| platform.policy().clone())
        .map_err(|err| err.problems)
}

/// People write their own types, and most will say nothing about the line.
#[test]
fn a_type_that_says_nothing_about_its_line_gets_the_strictest_reading() {
    let quiet = load("  read_only: ['^show\\b']\n  dangerous: ['^reload\\b']\n").unwrap();
    for line in [
        "show x",
        "show x | include y",
        "show x | count",
        "show x-y/z:1.2=3",
    ] {
        assert_eq!(quiet.classify(line).class, ReadOnly, "{line}");
    }
    for ch in ";&<>`$()[]{}!".chars() {
        for line in [
            format!("show {ch}x"),
            format!("show x{ch}y"),
            format!("show \"x{ch}y\""),
            format!("show 'x{ch}y'"),
            format!("show x | include y{ch}z"),
        ] {
            assert_eq!(quiet.classify(&line).class, Change, "{line}");
        }
    }
    assert_eq!(quiet.classify("show x;reload").class, Dangerous);
    assert_eq!(quiet.classify("show x | reload").class, Dangerous);
}

#[test]
fn what_a_profile_says_about_its_line_is_what_the_gate_goes_by() {
    let said = load(
        r#"  read_only: ['^show\b', '^/?get \[\]$']
  dangerous: ['^/?power off\b']
  runs: ['^local\s+']
  change: [{match: '^show secrets\b', says: 'shows the keys'}]
  line:
    plain: '()'
    separators: '#'
    quotes: {"'": '$'}
    escape: '%'
    path: '/'
    inside: ['first \w+']
    short_filters: true
    filters:
      only: '\w+'
      onward: ''
      search: {to_end: true}
      prog: {exact: true, takes: ''}
      zap: {does: clears the buffer}
"#,
    )
    .unwrap();
    for (line, class) in [
        ("show (x)", ReadOnly),
        ("show x # show y", ReadOnly),
        ("show x # y", Change),
        ("show 'a;b'", ReadOnly),
        ("show 'a%';b'", ReadOnly),
        ("show 'a%';b", Change),
        ("show 'a$(b)'", Change),
        ("show \"a;b\"", Change),
        ("get [first x]", ReadOnly),
        ("get [next x]", Change),
        ("show x | only y", ReadOnly),
        ("show x | only y z", Change),
        ("show x | onl y", ReadOnly),
        ("show x | on", Change),
        ("show x | s a|b c", ReadOnly),
        ("show x | s a | b c", Change),
        ("show x | s a|zap c", Change),
        ("show x | prog", ReadOnly),
        ("show x | pro", Change),
        ("show x | z", Change),
        ("show secrets", Change),
        ("/power/off", Dangerous),
        ("local power off", Dangerous),
        ("show x # power off", Dangerous),
        ("get [power off]", Dangerous),
    ] {
        let verdict = said.classify(line);
        assert_eq!(verdict.class, class, "{line}: {}", verdict.reason);
    }
    assert!(
        said.classify("show secrets")
            .reason
            .ends_with("shows the keys"),
        "{:?}",
        said.classify("show secrets")
    );
}

#[test]
fn a_mistake_in_the_policy_is_named_with_its_place() {
    let wrong = load(
        r#"  read_only: ['^show\b', '(']
  change: [{match: 'x', says: ''}]
  line:
    escape: '%%'
    quotes: {'""': ''}
    inside: ['[']
    filters:
      a: '('
      b: {does: writes, takes: 'x'}
"#,
    )
    .unwrap_err();
    for place in [
        "policy.read_only[1]: `(` is an invalid regular expression: unclosed group",
        "policy.change[0].says: ",
        "policy.line.escape: `%%` must be one character",
        "policy.line.quotes: ",
        "policy.line.inside[0]: ",
        "policy.line.filters.a: ",
        "policy.line.filters.b: ",
    ] {
        assert!(
            wrong.iter().any(|problem| problem.starts_with(place)),
            "{place}: {wrong:#?}"
        );
    }
    let wrong = load("  line: {filters: {a: {take: 'x'}}}\n").unwrap_err();
    assert!(
        wrong.join(" ").contains("a filter has no key `take`"),
        "{wrong:?}"
    );
    let wrong = load("  shell: true\n  line: {plain: ';'}\n").unwrap_err();
    assert!(
        wrong
            .join(" ")
            .contains("policy.line.plain: with `shell: true`"),
        "{wrong:?}"
    );
}

/// What `docs/profiles.md` says of its example, asked of that example.
#[test]
fn the_example_of_the_guide_does_what_the_guide_says() {
    let guide = include_str!("../../../docs/profiles.md").replace("\r\n", "\n");
    let block = guide
        .split("```yaml\n")
        .filter_map(|rest| rest.split("```").next())
        .find(|block| block.contains("id: example_line\n"))
        .expect("the example is in the guide");
    let (mut registry, _) = Registry::builtin();
    let platform = registry.add(block, Origin::User).unwrap();
    for (line, class) in [
        ("show run | inc vlan|interface", ReadOnly),
        ("show clock ; show log | last 50", ReadOnly),
        ("show run | red flash:x", Change),
        ("show tech", Change),
        ("show clock ; do reload", Dangerous),
    ] {
        let verdict = platform.policy().classify(line);
        assert_eq!(verdict.class, class, "{line}: {}", verdict.reason);
    }
}

/// The types a person writes are kept as text and read again, so a key that is
/// written must come back as it was.
#[test]
fn the_keys_of_the_line_survive_being_written_and_read() {
    let (registry, _) = Registry::builtin();
    for platform in registry.platforms() {
        let policy = &platform.profile.policy;
        let text = serde_yaml_ng::to_string(policy).unwrap();
        let back: nocturne_drivers::profile::PolicySpec = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(&back, policy, "{}", platform.id());
    }
}
