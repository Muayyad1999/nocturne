//! RouterOS as items, on what real routers printed.
//!
//! `routeros/exports` was recorded on 1 January 2027 from RouterOS 7.16.2 and
//! 6.49.17 in a virtual machine, filled by hand with an item or two in every
//! menu that takes one: each router's configuration four times, as `/export`,
//! `/export terse`, `/export terse show-sensitive` and `/export verbose
//! show-sensitive` print it.

use nocturne_drivers::profile::Registry;
use nocturne_drivers::routeros::state::What;
use nocturne_drivers::routeros::{Config, Mode, differences, read, work_out};
use pretty_assertions::assert_eq;

#[path = "routeros/generator.rs"]
mod generator;

const PLAIN_7: &str = include_str!("routeros/exports/7.16.2-plain.txt");
const TERSE_7: &str = include_str!("routeros/exports/7.16.2-terse.txt");
const SHOWN_7: &str = include_str!("routeros/exports/7.16.2-terse-show-sensitive.txt");
const VERBOSE_7: &str = include_str!("routeros/exports/7.16.2-verbose-show-sensitive.txt");
const PLAIN_6: &str = include_str!("routeros/exports/6.49.17-plain.txt");
const TERSE_6: &str = include_str!("routeros/exports/6.49.17-terse.txt");
const SHOWN_6: &str = include_str!("routeros/exports/6.49.17-terse-show-sensitive.txt");
const VERBOSE_6: &str = include_str!("routeros/exports/6.49.17-verbose-show-sensitive.txt");

/// What differs between two configurations, as text to read in a failure.
fn differ(expected: &str, actual: &str) -> String {
    let found = differences(&Config::read(expected), &Config::read(actual));
    let list = |sign: char, lines: &[String]| -> String {
        lines
            .iter()
            .map(|line| format!("{sign} {line}\n"))
            .collect()
    };
    format!(
        "{}{}",
        list('-', &found.missing),
        list('+', &found.unexpected)
    )
}

/// Play commands on a configuration and give the result.
fn played(running: &str, commands: &[String]) -> String {
    let mut config = Config::read(running);
    for command in commands {
        for line in read::read(command) {
            config
                .apply(&line)
                .unwrap_or_else(|why| panic!("{command}: {why}"));
        }
    }
    config.lines().join("\n")
}

#[test]
fn every_line_of_a_real_export_is_read_and_none_is_left_over() {
    for (text, version) in [
        (PLAIN_7, 7),
        (TERSE_7, 7),
        (SHOWN_7, 7),
        (VERBOSE_7, 7),
        (PLAIN_6, 6),
        (TERSE_6, 6),
        (SHOWN_6, 6),
        (VERBOSE_6, 6),
    ] {
        let config = Config::read(text);
        let unread: Vec<String> = config
            .entries
            .iter()
            .filter(|entry| !matches!(entry.what, What::Item(_)))
            .map(|entry| entry.render())
            .collect();
        assert_eq!(unread, Vec::<String>::new(), "RouterOS {version}");
        // As many items as the router printed lines that begin one.
        let printed = text
            .lines()
            .filter(|line| {
                let line = line.trim_start_matches('/');
                line.starts_with("add ")
                    || line.starts_with("set ")
                    || line == "add"
                    || line.contains(" add ") && text_starts_a_line(line)
                    || line.contains(" set ") && text_starts_a_line(line)
                    || line.ends_with(" add")
            })
            .count();
        assert_eq!(config.entries.len(), printed, "RouterOS {version}");
    }
}

/// A line of a terse export begins with its menu; one that goes on begins with
/// blanks.
fn text_starts_a_line(line: &str) -> bool {
    !line.starts_with(' ') && !line.contains("source=\":foreach")
        || line.starts_with("system script")
}

#[test]
fn an_export_says_the_same_in_lines_that_wrap_and_in_lines_that_do_not() {
    assert_eq!(differ(PLAIN_7, TERSE_7), "");
    assert_eq!(differ(PLAIN_6, TERSE_6), "");
}

#[test]
fn what_an_export_leaves_out_because_it_is_the_default_is_no_difference() {
    assert_eq!(differ(SHOWN_7, VERBOSE_7), "");
    // Version 6 says the port a second time there, and the two are the same.
    let verbose = VERBOSE_6.replace("connect-to=192.0.2.9:443", "connect-to=192.0.2.9");
    assert_eq!(differ(SHOWN_6, &verbose), "");
}

#[test]
fn a_configuration_written_out_again_is_the_same_one() {
    for text in [PLAIN_7, SHOWN_7, VERBOSE_7, PLAIN_6, SHOWN_6, VERBOSE_6] {
        let config = Config::read(text);
        let again = Config::read(&config.lines().join("\n"));
        assert_eq!(config, again);
    }
}

#[test]
fn a_configuration_needs_nothing_to_become_itself() {
    for text in [PLAIN_7, TERSE_7, SHOWN_7, PLAIN_6, TERSE_6] {
        for mode in [Mode::Exact, Mode::Present] {
            let way = work_out(text, text, mode);
            assert_eq!(way.commands, Vec::<String>::new());
            assert_eq!(way.left, Vec::<String>::new());
        }
    }
}

#[test]
fn a_router_emptied_by_hand_gets_everything_back_but_what_nobody_knows() {
    for (text, shown) in [(TERSE_7, false), (SHOWN_7, true), (SHOWN_6, true)] {
        let empty: String = text
            .lines()
            .filter(|line| {
                line.contains("interface=ether1") && line.starts_with("/ip address")
                    // Every fresh router of version 6 says this.
                    || line.starts_with("/interface wireless security-profiles set")
            })
            .map(|line| format!("{line}\n"))
            .collect();
        let way = work_out(&empty, text, Mode::Exact);
        let after = played(&empty, &way.commands);
        if shown {
            assert_eq!(way.left, Vec::<String>::new());
            assert_eq!(differ(text, &after), "");
        } else {
            // Version 7 does not say its secrets, and nothing is made without.
            assert!(
                way.left.iter().all(|left| left.contains("is not known")),
                "{:#?}",
                way.left
            );
            assert!(
                !way.commands
                    .iter()
                    .any(|line| line.contains("password=\"\""))
            );
            assert!(
                way.left
                    .iter()
                    .any(|left| left.contains("/ppp secret name=u1"))
            );
        }
        let back = work_out(&after, &empty, Mode::Exact);
        assert_eq!(differ(&empty, &played(&after, &back.commands)), "");
    }
}

// ------------------------------------------------------------ single cases

/// The same four lines in front of everything below: what an export has.
const BASE: &str = "\
/interface bridge add name=bridge1
/interface vlan add interface=bridge1 name=vlan10 vlan-id=10
/ip pool add name=pool10 ranges=10.20.10.10-10.20.10.200
/ip dhcp-server add address-pool=pool10 interface=vlan10 name=dhcp10
/ip address add address=10.20.10.1/24 interface=vlan10 network=10.20.10.0
/ip address add address=10.255.0.1 interface=bridge1 network=10.255.0.1
/ip firewall filter add action=accept chain=forward comment=\"users to servers\" dst-address=10.20.20.0/24 src-address=10.20.10.0/24
/ip firewall filter add action=drop chain=forward comment=\"users isolated\" src-address=10.20.10.0/24
/ip firewall filter add action=drop chain=forward
/queue simple add max-limit=10M/20M name=q1 target=10.20.10.0/24
/system logging add action=remote topics=info
/system script add name=two source=\":log info \\\"one\\\"\\r\\n:log info two\"
";

/// The commands that take one configuration to another, which are then played:
/// they have to arrive, and the way back as well.
#[track_caller]
fn way(from: &str, to: &str) -> Vec<String> {
    let out = work_out(from, to, Mode::Exact);
    assert_eq!(out.left, Vec::<String>::new());
    let there = played(from, &out.commands);
    assert_eq!(differ(to, &there), "", "{:#?}", out.commands);
    let back = work_out(&there, from, Mode::Exact);
    assert_eq!(back.left, Vec::<String>::new());
    assert_eq!(differ(from, &played(&there, &back.commands)), "");
    out.commands
}

fn without(line: &str) -> String {
    assert!(BASE.contains(line), "{line}");
    BASE.lines()
        .filter(|other| !other.contains(line))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn a_rule_whose_properties_others_share_is_told_from_them() {
    let wanted = BASE.replace("/ip firewall filter add action=drop chain=forward\n", "");
    let commands = way(BASE, &wanted);
    // Two rules are `action=drop chain=forward`. The one that goes has neither
    // a comment nor an address, and the router counts before it removes.
    assert_eq!(
        commands,
        vec![
            "/ip firewall filter remove [:if ([:len [find where action=\"drop\" chain=\"forward\" !comment !src-address !dynamic]]!=1) do={:error \"failure: this is not the one item it was when the change was planned\"}; find where action=\"drop\" chain=\"forward\" !comment !src-address !dynamic]"
        ]
    );
}

#[test]
fn a_removal_that_would_find_another_number_of_items_is_refused() {
    let wanted = without("name=q1");
    let commands = way(BASE, &wanted);
    let mut router = Config::read(&wanted);
    for line in read::read(&commands.join("\n")) {
        assert!(router.apply(&line).is_err(), "it is gone already");
    }
    assert_eq!(router, Config::read(&wanted), "and nothing else is touched");

    // Somebody made a second one like it since the plan: which of the two is
    // meant, nobody knows.
    let rule = "/ip firewall filter add action=drop chain=forward\n";
    let commands = way(BASE, &BASE.replace(rule, ""));
    let twice = BASE.replace(rule, &format!("{rule}{rule}"));
    let mut router = Config::read(&twice);
    for line in read::read(&commands.join("\n")) {
        assert!(router.apply(&line).is_err(), "there are two now");
    }
    assert_eq!(router, Config::read(&twice), "and both are still there");
}

#[test]
fn every_value_a_router_is_asked_for_stands_in_quotes() {
    for line in [
        "10.20.10.1/24",
        "address=10.255.0.1",
        "topics=info",
        "name=q1",
    ] {
        let commands = way(BASE, &without(line)).join("\n");
        assert!(
            commands.contains("address=\"10.20.10.1/24\"")
                || commands.contains("address=\"10.255.0.1/32\"")
                || commands.contains("topics=\"info\"")
                || commands.contains("name=\"q1\""),
            "{commands}"
        );
    }
}

#[test]
fn a_rule_is_added_where_it_belongs_and_not_at_the_end() {
    let rule = "/ip firewall filter add action=accept chain=forward dst-address=10.20.30.0/24\n";
    let isolated = "/ip firewall filter add action=drop chain=forward comment=\"users isolated\"";
    let wanted = BASE.replace(isolated, &format!("{rule}{isolated}"));
    let commands = way(BASE, &wanted);
    assert_eq!(commands.len(), 1);
    assert!(
        commands[0].starts_with("/ip firewall filter add action=accept chain=forward dst-address=10.20.30.0/24 place-before=[")
            && commands[0].contains("comment=\"users isolated\""),
        "{commands:#?}"
    );
}

#[test]
fn rules_that_changed_places_are_moved_and_not_made_again() {
    let mut lines: Vec<&str> = BASE.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.contains("to servers"))
        .unwrap();
    lines.swap(first, first + 1);
    let wanted = lines.join("\n");
    assert!(
        differ(BASE, &wanted).contains("in its place"),
        "{}",
        differ(BASE, &wanted)
    );
    let commands = way(BASE, &wanted);
    assert_eq!(commands.len(), 1);
    assert!(
        commands[0].starts_with("/ip firewall filter move ["),
        "{commands:#?}"
    );
}

#[test]
fn what_is_other_is_set_and_everything_else_stays_as_it_is() {
    for (from, to, menu) in [
        ("max-limit=10M/20M", "max-limit=5M/5M", "/queue simple"),
        ("\"users isolated\"", "management", "/ip firewall filter"),
        ("vlan-id=10", "vlan-id=10 disabled=yes", "/interface vlan"),
        ("log info two", "log info three", "/system script"),
        (
            "network=10.20.10.0",
            "network=10.20.10.0 comment=x",
            "/ip address",
        ),
    ] {
        let commands = way(BASE, &BASE.replace(from, to));
        assert_eq!(commands.len(), 1, "{commands:#?}");
        assert!(
            commands[0].starts_with(&format!("{menu} set [")),
            "{commands:#?}"
        );
    }
}

#[test]
fn a_rule_that_is_there_twice_is_a_difference_and_one_of_the_two_goes() {
    let rule = "/ip firewall filter add action=log chain=input\n";
    let (once, twice) = (format!("{BASE}{rule}"), format!("{BASE}{rule}{rule}"));
    assert_eq!(differ(&once, &twice), format!("+ {rule}"));
    let commands = way(&twice, &once);
    assert_eq!(commands.len(), 1);
    assert!(
        commands[0].contains("]]!=2)"),
        "both are counted: {commands:#?}"
    );
}

#[test]
fn things_are_made_before_what_names_them_and_go_after_it() {
    let empty = "/interface bridge add name=bridge1\n";
    let commands = way(empty, BASE);
    let place = |what: &str| {
        commands
            .iter()
            .position(|line| line.contains(what))
            .unwrap()
    };
    assert!(place("/interface vlan add") < place("/ip address add address=10.20.10.1"));
    assert!(place("/ip pool add") < place("/ip dhcp-server add"));
    let back = way(BASE, empty);
    let place = |what: &str| back.iter().position(|line| line.contains(what)).unwrap();
    assert!(place("/ip dhcp-server remove") < place("/ip pool remove"));
    assert!(place("/ip address remove") < place("/interface vlan remove"));
}

#[test]
fn what_must_be_present_takes_nothing_away_whatever_is_missing() {
    let wanted = "/interface vlan\nadd interface=bridge1 name=vlan60 vlan-id=60\n/ip address\nadd address=10.20.60.1/24 interface=vlan60 \\\n    network=10.20.60.0\n/queue simple add name=q1 target=10.20.10.0/24 max-limit=1M/1M\n";
    let out = work_out(BASE, wanted, Mode::Present);
    assert_eq!(out.left, Vec::<String>::new());
    assert_eq!(out.gone, Vec::<String>::new());
    assert_eq!(out.commands.len(), 3, "{:#?}", out.commands);
    let after = played(BASE, &out.commands);
    let expected = BASE.replace("max-limit=10M/20M", "max-limit=1M/1M")
        + "/interface vlan add interface=bridge1 name=vlan60 vlan-id=60\n/ip address add address=10.20.60.1/24 interface=vlan60 network=10.20.60.0\n";
    assert_eq!(differ(&expected, &after), "");
    assert_eq!(
        work_out(&after, wanted, Mode::Present).commands,
        Vec::<String>::new(),
        "and the second time there is nothing to do"
    );

    // What an item has beyond what is asked for stays on it.
    let more = "/interface bridge add name=b7 comment=core priority=0x4000\n";
    let out = work_out(
        more,
        "/interface bridge add name=b7 vlan-filtering=yes\n",
        Mode::Present,
    );
    assert_eq!(out.commands.len(), 1, "{:#?}", out.commands);
    assert_eq!(
        differ(
            "/interface bridge add name=b7 comment=core priority=0x4000 vlan-filtering=yes",
            &played(more, &out.commands)
        ),
        ""
    );
}

#[test]
fn a_secret_nobody_knows_is_never_written_as_an_empty_one() {
    let account = "/ppp secret add name=site1 service=pppoe\n";
    let radius = "/radius add address=192.0.2.50 service=ppp\n";
    let wanted = format!("{BASE}{account}{radius}");
    let out = work_out(BASE, &wanted, Mode::Exact);
    assert_eq!(out.commands, Vec::<String>::new());
    assert_eq!(out.left.len(), 2, "{:#?}", out.left);
    assert!(out.left[0].contains("/ppp secret name=site1") && out.left[0].contains("password"));
    assert!(out.left[1].contains("/radius") && out.left[1].contains("secret"));
    // One that is there stays as it is, whatever else of it changes.
    let other = wanted.replace("name=site1", "name=site1 comment=x");
    let commands = way(&wanted, &other);
    assert!(
        commands.len() == 1 && !commands[0].contains("password"),
        "{commands:#?}"
    );
    // And whoever writes it gets what was written.
    let told = format!("{BASE}/ppp secret add name=site1 password=\"\" service=pppoe\n");
    let out = work_out(BASE, &told, Mode::Exact);
    assert_eq!(
        out.commands,
        vec!["/ppp secret add name=site1 password=\"\" service=pppoe"]
    );
}

#[test]
fn a_menu_nobody_wrote_down_is_compared_by_everything_and_that_is_said() {
    let from = "/iot new-thing add kind=a speed=1\n/iot new-thing add kind=b speed=2\n";
    let to = "/iot new-thing add kind=b speed=2\n/iot new-thing add kind=a speed=3\n";
    let out = work_out(from, to, Mode::Exact);
    assert!(
        out.notes
            .iter()
            .any(|note| note.contains("does not know the menu `/iot new-thing`")),
        "{:#?}",
        out.notes
    );
    assert_ne!(differ(from, to), "");
    assert_eq!(differ(to, &played(from, &out.commands)), "");
}

#[test]
fn what_cannot_be_read_is_kept_and_named_and_its_menu_is_left_alone() {
    let odd = "/ip address add address=10.9.0.1/24 interface=\"never closed\n";
    let config = Config::read(&format!("{BASE}{odd}"));
    assert!(
        config
            .lines()
            .iter()
            .any(|line| line.contains("never closed")),
        "{:#?}",
        config.lines()
    );
    let out = work_out(&format!("{BASE}{odd}"), &without("10.255.0.1"), Mode::Exact);
    assert_eq!(out.commands, Vec::<String>::new());
    assert!(
        out.left.iter().any(|left| left.contains("/ip address")),
        "{:#?}",
        out.left
    );
}

#[test]
fn what_belongs_to_an_action_goes_and_comes_with_it() {
    // The router takes no `!new-mss`, and shows none beside another action.
    let clamps = "/ip firewall mangle add action=change-mss chain=forward comment=rule new-mss=1360 passthrough=yes protocol=tcp tcp-flags=syn\n";
    let marks = "/ip firewall mangle add action=mark-packet chain=forward comment=rule new-packet-mark=voice passthrough=no\n";
    let commands = way(clamps, marks);
    assert_eq!(commands.len(), 1, "{commands:#?}");
    assert!(
        commands[0].ends_with(
            "] action=mark-packet new-packet-mark=voice passthrough=no !protocol !tcp-flags"
        ),
        "{commands:#?}"
    );

    // What was said for a former time with this action, the router still has,
    // and nobody sees it. So the usual is said.
    let accepts = "/ip firewall filter add action=accept chain=forward comment=rule protocol=tcp\n";
    let rejects = accepts.replace("action=accept", "action=reject");
    let commands = way(accepts, &rejects);
    assert!(
        commands[0].ends_with("] action=reject reject-with=icmp-network-unreachable"),
        "{commands:#?}"
    );

    // With the same action, one that cannot be taken off stays and is named.
    let lists = "/ip firewall filter add action=add-src-to-address-list address-list=seen address-list-timeout=1h chain=input\n";
    let out = work_out(
        lists,
        &lists.replace(" address-list-timeout=1h", ""),
        Mode::Exact,
    );
    assert_eq!(out.commands, Vec::<String>::new());
    assert!(
        out.left
            .iter()
            .any(|left| left.contains("address-list-timeout")),
        "{:#?}",
        out.left
    );
}

#[test]
fn a_route_is_in_the_main_table_whether_it_says_so_or_not() {
    let plain = "/ip route add dst-address=10.50.0.0/16 gateway=10.20.9.2\n";
    let said = plain.replace("\n", " routing-table=main\n");
    assert_eq!(differ(plain, &said), "");
    assert_eq!(
        work_out(&said, plain, Mode::Exact).commands,
        Vec::<String>::new()
    );
    // Version 6 knows no such property, and would find nothing by it.
    let removed = way(plain, "").join("\n");
    assert!(!removed.contains("routing-table"), "{removed}");
    // Where another route names a table, the router is one that does.
    let other = format!("{plain}{}", plain.replace("\n", " routing-table=isp2\n"));
    let removed = way(&other, &other.replace(plain, "")).join("\n");
    assert!(removed.contains("routing-table=\"main\""), "{removed}");
}

#[test]
fn a_watched_host_is_not_looked_for_by_what_only_version_7_says_of_it() {
    // Seen on 6.49.17: it has no `type`, so a find by it matches nothing.
    let watched = "/tool netwatch add host=192.0.2.111\n";
    let removed = way(watched, "").join("\n");
    assert!(removed.contains("host=\"192.0.2.111\""), "{removed}");
    assert!(!removed.contains("type="), "{removed}");
}

#[test]
fn a_network_of_ospf_goes_to_another_area_and_is_not_made_twice() {
    // 6.49.17: "configuration for this network already exists".
    let areas = "/routing ospf area add area-id=0.0.0.2 name=far\n";
    let to =
        |area: &str| format!("{areas}/routing ospf network add area={area} network=10.20.1.0/24\n");
    let commands = way(&to("far"), &to("backbone"));
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].starts_with("/routing ospf network set "),
        "{commands:?}"
    );
    assert!(commands[0].ends_with(" area=backbone"), "{commands:?}");
}

#[test]
fn accounts_whose_passwords_neither_side_shows_are_not_called_the_same_without_a_word() {
    let hidden = "/ppp secret add name=u1 service=pppoe\n/ppp secret add name=u2\n";
    let shown = hidden.replace("name=u1", "name=u1 password=old");
    for (running, wanted, said) in [
        (hidden, hidden, true),
        // An account that is only on one side is spoken of by itself.
        (hidden, "", false),
        // This one shows what there is: nothing shown is nothing there.
        (&shown, &shown, false),
        (
            "/ip dns set servers=1.1.1.1\n",
            "/ip dns set servers=1.1.1.1\n",
            false,
        ),
    ] {
        let way = work_out(running, wanted, Mode::Exact);
        let notes = way.notes.join("\n");
        assert_eq!(notes.contains("is not known"), said, "{running}{notes}");
        if said {
            assert!(way.commands.is_empty(), "{:?}", way.commands);
            assert!(
                notes.contains("u1") && notes.contains("1 other entry"),
                "{notes}"
            );
        }
    }
}

#[test]
fn what_version_6_says_of_a_lease_by_itself_is_no_difference_and_is_not_taken_off() {
    // 6.49.17 says `first` as soon as there is a rate limit, and takes
    // `!insert-queue-before` without doing anything; 7 has nothing there.
    let plain = "/ip dhcp-server lease add address=10.20.1.5 mac-address=02:00:00:00:00:05 rate-limit=1M/1M\n";
    let with = |place: &str| plain.replace("\n", &format!(" insert-queue-before={place}\n"));
    assert_eq!(differ(&with("first"), plain), "");
    let quiet = work_out(&with("first"), plain, Mode::Exact);
    assert!(
        quiet.commands.is_empty() && quiet.left.is_empty(),
        "{quiet:?}"
    );
    // Somebody set this one, and what it was before nobody can tell.
    let bottom = work_out(&with("bottom"), plain, Mode::Exact);
    assert!(bottom.commands.is_empty(), "{:?}", bottom.commands);
    assert!(
        bottom.left.join(" ").contains("insert-queue-before"),
        "{:?}",
        bottom.left
    );
}

#[test]
fn what_the_router_does_not_take_off_is_left_and_named() {
    // `/routing rule set … !table`: "syntax error" (7.16.2).
    let rule = "/routing rule add action=lookup comment=isp2 src-address=10.20.1.0/24 table=isp2\n";
    let way = work_out(rule, &rule.replace(" table=isp2", ""), Mode::Exact);
    assert!(
        !way.commands.iter().any(|line| line.contains("!table")),
        "{:?}",
        way.commands
    );
    assert!(way.left.join(" ").contains("`table`"), "{:?}", way.left);

    // And what is never unset is not looked for as if it were, where another
    // rule has it.
    let bare = "/routing rule add action=drop src-address=10.20.1.0/24\n";
    let both = format!("{bare}{}", bare.replace("\n", " table=isp2\n"));
    let removed = work_out(&both, &both.replacen(bare, "", 1), Mode::Exact).commands;
    assert!(
        !removed.is_empty() && !removed.join(" ").contains("!table"),
        "{removed:?}"
    );
}

/// What the real routers are asked in `routeros_real.rs`, without one: more
/// pairs in less time, and only as good as what is known of the menus.
#[test]
fn from_any_configuration_to_any_other_the_commands_arrive_or_say_what_is_left() {
    let registry = Registry::builtin().0;
    let router = registry.get("mikrotik_routeros").expect("a device type");
    for seed in 1..=60 {
        for version in [6, 7] {
            let mut dice = generator::Dice::new(seed);
            let one = generator::make(&mut dice, version);
            let other = generator::make(&mut dice, version);
            let two = if seed % 3 == 0 {
                other
            } else {
                one.changed(&other, &mut dice)
            };
            let (one, two) = (one.text(), two.text());
            for (from, to) in [(&one, &two), (&two, &one)] {
                let way = work_out(from, to, Mode::Exact);
                // Every letter of a command is a letter on both consoles.
                for command in &way.commands {
                    assert_eq!(router.keys_for(command, true).as_ref(), Ok(command));
                }
                if way.left.is_empty() {
                    let arrived = played(from, &way.commands);
                    assert_eq!(differ(to, &arrived), "", "seed {seed}, version {version}");
                }
            }
        }
    }
}

/// A router with some thousand leases or addresses is an ordinary one, and
/// somebody waits for the plan. Comparing everything with everything once for
/// each thing to do took hours for these.
#[test]
fn a_router_with_thousands_of_entries_is_worked_out_while_somebody_waits() {
    let leases = |many: std::ops::Range<usize>| -> String {
        many.map(|at| {
            let (high, low) = (at / 256, at % 256);
            format!(
                "/ip dhcp-server lease add address=10.9.{high}.{low} mac-address=02:00:00:00:{high:02X}:{low:02X} server=s1\n"
            )
        })
        .collect()
    };
    let rules = |port: usize| -> String {
        (0..600)
            .map(|at| {
                let port = port + at;
                format!("/ip firewall filter add action=accept chain=forward dst-port={port} protocol=tcp\n")
            })
            .collect()
    };
    let from = format!("{}{}", leases(0..1000), rules(1));
    let to = format!("{}{}", leases(500..2500), rules(201));
    let begun = std::time::Instant::now();
    let way = work_out(&from, &to, Mode::Exact);
    let took = begun.elapsed();
    assert_eq!(way.gone.len(), 500, "{:?}", way.left);
    assert_eq!(way.left, Vec::<String>::new());
    assert!(took < std::time::Duration::from_secs(120), "{took:?}");
    println!("{} commands in {took:?}", way.commands.len());
}

#[test]
fn a_time_no_clock_has_is_only_text() {
    let odd =
        "/ip dhcp-server add interface=ether2 lease-time=99999999999999999d00:00:00 name=s1\n";
    assert_eq!(differ(odd, odd), "");
    assert_eq!(
        way(odd, &odd.replace("99999999999999999d00:00:00", "10m")).len(),
        1
    );
}

#[test]
fn an_export_that_is_broken_off_or_damaged_anywhere_is_still_read_and_kept() {
    for text in [PLAIN_7, TERSE_6] {
        for (at, letter) in text.char_indices().step_by(397) {
            let mut damaged = text.to_string();
            damaged.replace_range(at..at + letter.len_utf8(), "\"");
            for odd in [&text[at..], damaged.as_str()] {
                let words = odd.split_whitespace().count();
                let config = Config::read(odd);
                assert!(
                    (words == 0) == config.lines().is_empty() || odd.starts_with('#'),
                    "at {at}: {odd}"
                );
                work_out(text, odd, Mode::Exact);
            }
            // What was broken off says what it says as far as it goes.
            let once = Config::read(&text[..at]).lines();
            let again = Config::read(&once.join("\n")).lines();
            assert_eq!(once, again, "at {at}");
        }
    }
}

#[test]
fn text_reaches_both_versions_as_it_was_written() {
    // Version 6 takes a `?` for a question even in quotes and throws away
    // letters that are not ASCII; `$` and `[` are code on both.
    let wanted = format!(
        "{BASE}/ip firewall filter add action=log chain=x comment=\"why\\? \\$5 [x] \u{645}\u{631} \\\\\"\n"
    );
    let commands = way(BASE, &wanted);
    assert_eq!(
        commands,
        vec![
            "/ip firewall filter add action=log chain=x comment=\"why\\3F \\$5 [x] \\D9\\85\\D8\\B1 \\\\\""
        ]
    );
}

#[test]
fn the_number_of_a_built_in_queue_type_is_a_place_and_its_name_is_what_counts() {
    // Recorded on 7.16.2: one item was added, and the numbers behind it moved.
    let before = "/queue type set 5 pcq-rate=5M\n";
    let after = "/queue type add kind=pfifo name=aaa\n/queue type set 6 pcq-rate=5M\n";
    let commands = way(before, after);
    assert_eq!(commands, vec!["/queue type add kind=pfifo name=aaa"]);
    let commands = way(after, "/queue type add kind=pfifo name=aaa\n");
    assert_eq!(
        commands,
        vec!["/queue type set pcq-upload-default pcq-rate=0"]
    );
}

#[test]
fn a_state_comment_between_a_menu_and_its_item_changes_nothing() {
    // Recorded: outside its hours a rule with `time=` is printed on three lines.
    let plain =
        format!("{BASE}/ip firewall filter add action=drop chain=forward time=8h-17h,mon\n");
    let inactive = format!(
        "{BASE}/ip firewall filter\n# inactive time\nadd action=drop chain=forward time=8h-17h,mon\n"
    );
    assert_eq!(differ(&plain, &inactive), "");
}

#[test]
fn items_in_braces_belong_to_the_menu_in_front_of_them() {
    let braces = "/ip firewall filter {\n  add action=log chain=x\n  add action=drop chain=x\n}\n/ip dns set servers=9.9.9.9\n";
    let plain = "/ip firewall filter add action=log chain=x\n/ip firewall filter add action=drop chain=x\n/ip dns set servers=9.9.9.9\n";
    assert_eq!(Config::read(braces).lines(), Config::read(plain).lines());
}

#[test]
fn every_menu_of_the_data_makes_sense() {
    let known = nocturne_drivers::routeros::menus::known();
    let mut seen = std::collections::BTreeSet::new();
    for menu in known.menus() {
        assert!(
            seen.insert(menu.menu.clone()),
            "{} is there twice",
            menu.menu
        );
        assert!(menu.menu.starts_with('/'), "{}", menu.menu);
        assert!(!(menu.only && !menu.key.is_empty()), "{}", menu.menu);
    }
    for name in ["filter", "nat", "mangle", "raw"] {
        assert!(
            known.menu(&format!("/ip firewall {name}")).ordered,
            "{name}"
        );
    }
    assert!(known.menu("/queue simple").ordered);
    assert!(known.menu("/nobody knows").unknown);
}

#[test]
fn a_service_is_told_from_the_others_by_the_word_an_export_calls_it_by() {
    // Two services with something set on them: what is set on one is no
    // difference of the other.
    let from = "/ip service set telnet disabled=yes\n/ip service set www address=10.0.0.0/8\n";
    let to = "/ip service set www address=10.0.0.0/8 disabled=yes\n/ip service set api address=10.0.0.0/8\n";
    let commands = way(from, to);
    let sorted = |mut lines: Vec<String>| {
        lines.sort();
        lines
    };
    assert_eq!(
        sorted(commands),
        vec![
            "/ip service set [:if ([:len [find where name=\"api\" !dynamic]]!=1) do={:error \"failure: this is not the one item it was when the change was planned\"}; find where name=\"api\" !dynamic] address=10.0.0.0/8",
            "/ip service set telnet disabled=no",
            "/ip service set www disabled=yes",
        ]
    );
}

#[test]
fn a_vlan_that_gets_another_name_is_the_same_vlan() {
    // The router takes one VLAN 10 on a port. Made anew, everything that stands
    // on it would hang in the air in between.
    let to = BASE.replace("vlan10", "users");
    assert_eq!(
        way(BASE, &to),
        vec![
            "/interface vlan set [:if ([:len [find where name=\"vlan10\" !dynamic]]!=1) do={:error \"failure: this is not the one item it was when the change was planned\"}; find where name=\"vlan10\" !dynamic] name=users"
        ]
    );
}

#[test]
fn what_stands_on_something_goes_first_even_when_that_has_to_go_early() {
    // The new bridge wants the name of a VLAN that goes, and an address and a
    // list stand on that.
    let list =
        "/interface list add name=LAN\n/interface list member add interface=vlan10 list=LAN\n";
    let from = format!("{BASE}{list}");
    let to = "/interface bridge add name=bridge1\n/interface bridge add name=vlan10\n/interface list add name=LAN\n";
    let commands = way(&from, to);
    let place = |part: &str| {
        commands
            .iter()
            .position(|line| line.starts_with(part))
            .unwrap_or_else(|| panic!("{part} in {commands:#?}"))
    };
    let vlan = place("/interface vlan remove");
    assert!(place("/interface list member remove") < vlan);
    assert!(place("/ip address remove") < vlan);
    assert!(place("/ip dhcp-server remove") < vlan);
    assert!(vlan < place("/interface bridge add"));
}

#[test]
fn a_password_given_for_one_user_says_nothing_about_the_others() {
    // What version 7 exports, and one line written behind it by hand. That it
    // holds one password does not mean that the others have none.
    let export = "/ppp secret add name=u1 service=pppoe\n/ppp secret add name=u2 service=pppoe\n";
    let router = "/ppp secret add name=u1 password=pwAlpha service=pppoe\n/ppp secret add name=u2 password=pwBeta service=pppoe\n";
    let wanted = format!("{export}/ppp secret add name=u3 password=three service=pppoe\n");
    for running in [export, router] {
        let way = work_out(running, &wanted, Mode::Exact);
        assert_eq!(
            way.commands,
            vec!["/ppp secret add name=u3 password=three service=pppoe"]
        );
        assert!(
            way.notes
                .iter()
                .all(|note| !note.contains("pwAlpha") && !note.contains("pwBeta"))
        );
    }
    // And one that would have to be made without is not made.
    let way = work_out("", &wanted, Mode::Exact);
    assert_eq!(way.commands.len(), 1, "{:#?}", way.commands);
    assert!(way.left.iter().any(|left| left.contains("name=u1")));
    assert!(way.left.iter().any(|left| left.contains("name=u2")));
}
