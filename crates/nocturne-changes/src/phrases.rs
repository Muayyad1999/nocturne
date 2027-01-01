//! The commands people type into an IOS-style configuration, as far as their
//! words go: what may stand after `switchport`, and what after `switchport
//! access`.
//!
//! A word cut short is the word it starts only where it stands: `acc` is
//! `access` after `switchport`, and one of five words anywhere. So the words
//! of a line are read along the commands the open section takes, as the
//! device reads them.
//!
//! What stands in front of a password, a key or a community is here in full:
//! the rules that hide a value know it by the keyword before it, and a
//! keyword cut short is none of theirs (`username ops privilege 15 sec …`).
//!
//! Other than that it does not have to be complete. A word that is not here is
//! read by the list in [`abbrev`](crate::abbrev), and nothing is refused for
//! being unknown. But a word that *is* a word, and is missing here beside a
//! longer one that starts with it, would be taken for that one cut short:
//! whoever adds `domain-name` adds `domain`.

use std::sync::LazyLock;

/// The section a line is typed into, as far as it decides which commands
/// there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Global,
    Interface,
    Vlan,
    Line,
    Router,
    AccessList,
    ClassMap,
    PolicyMap,
    Class,
    DhcpPool,
    RouteMap,
    Vrf,
}

impl Mode {
    /// The mode in which these sections leave a session, the outermost
    /// first. `None` for one whose commands are not known here.
    pub(crate) fn of(open: &[String]) -> Option<Mode> {
        let Some(section) = open.last() else {
            return Some(Mode::Global);
        };
        let mut words = section.split_whitespace();
        let (first, second) = (words.next()?, words.next().unwrap_or_default());
        Some(match (first, second) {
            ("interface", _) => Mode::Interface,
            ("vlan", list) if list.starts_with(|c: char| c.is_ascii_digit()) => Mode::Vlan,
            ("line", _) => Mode::Line,
            ("router", _) | ("address-family", _) if open[0].starts_with("router ") => Mode::Router,
            ("vrf", _) | ("ip", "vrf") => Mode::Vrf,
            ("address-family", _) if open[0].contains("vrf ") => Mode::Vrf,
            ("ip" | "ipv6" | "mac", "access-list") => Mode::AccessList,
            ("class-map", _) => Mode::ClassMap,
            ("policy-map", _) => Mode::PolicyMap,
            ("class", _) => Mode::Class,
            ("ip", "dhcp") => Mode::DhcpPool,
            ("route-map", _) => Mode::RouteMap,
            _ => return None,
        })
    }
}

/// One line for each way a command goes on. `a|b` is either word, `*` a word
/// somebody chose, `#` a number, an address or another value (never a word in
/// lower-case letters), `...` whatever follows.
const GLOBAL: &[&str] = &[
    "aaa accounting|authentication|authorization|local|new-model|session-id|server|user ...",
    "aaa group server radius|tacacs+ *",
    "access-list # permit|deny ...",
    "access-list # remark ...",
    "access-list compiled|dynamic-extended",
    "alias configure|exec|interface ...",
    "archive",
    "arp ...",
    "authentication ...",
    "banner exec|incoming|login|motd|prompt-timeout|slip-ppp ...",
    "boot ...",
    "bridge ...",
    "call-home",
    "cdp advertise-v2|holdtime|run|timer|tlv ...",
    "class-map match-all|match-any *",
    "class-map type ...",
    "class-map *",
    "clock calendar-valid|summer-time|timezone ...",
    "control-plane ...",
    "crypto ca|dynamic-map|engine|ikev2|ipsec|isakmp|key|keyring|map|pki ...",
    "define interface-range ...",
    "device-sensor ...",
    "diagnostic ...",
    "dot1x ...",
    "enable algorithm-type|last-resort|password|secret|use-tacacs ...",
    "end",
    "errdisable detect|flap-setting|recovery ...",
    "event manager ...",
    "exception ...",
    "exit",
    "feature ...",
    "file ...",
    "flow exporter|monitor|record ...",
    "hostname ...",
    "hw-module ...",
    "interface range ...",
    "interface ...",
    "ip access-list extended|standard|logging|log-update|match-local-traffic|persistent|resequence|role-based *",
    "ip access-list helper ...",
    "ip access-list *",
    "ip admission|arp|as-path|audit|auth-proxy|bgp-community|bootp|cef|classless|community-list|ddns|device|dhcp-client|dhcp-relay|dhcp-server ...",
    "ip default-gateway|default-network|dns|dvmrp|explicit-path|extcommunity-list|finger|flow|flow-cache|flow-export|flow-top-talkers|forward-protocol|ftp ...",
    "ip gdp|gratuitous-arps|gre|host|http|icmp|identd|igmp|inspect|ips|kerberos|load-sharing|local|local-proxy-arp|mfib|mobile|mroute|mrm|msdp|multicast|multicast-routing ...",
    "ip arp access-list|entry|gratuitous|incomplete|inspection|nat|poll|proxy|queue|redundancy|static|track ...",
    "ip audit attack|info|name|notify|po|signature|smtp ...",
    "ip http client cache|connection|password|proxy-server|response|secure-ciphersuite|secure-trustpoint|source-interface|username ...",
    "ip name-server|nat|nbar|nhrp|options|ospf|pim|policy|policy-list|port-map|prefix-list|radius|rcmd|reflexive-list|route|routing|rsvp|rtcp|rtp ...",
    "ip sap|scp|security|sla|slb|snmp|socks|source|source-route|spd|ssh|subnet-zero|tacacs|tcp|telnet|tftp|traffic-export|trigger-authentication|udp|urlfilter|verify|virtual-reassembly|vrf|wccp ...",
    "ip dhcp binding|bootp|class|compatibility|conflict|database|excluded-address|limit|limited-broadcast-address|ping|pool|relay|server|smart-relay|snooping|subscriber|support|update|use ...",
    "ip domain list|lookup|name|retry|round-robin|timeout|vrf ...",
    "ip domain-list|domain-name *",
    "ip domain-list|domain-name vrf * *",
    "ip domain-lookup source-interface|vrf ...",
    "ip domain-lookup|domain-round-robin",
    "ipv6 ...",
    "key chain|config-key *",
    "key config-key newpass|password-encrypt ...",
    "lacp ...",
    "lldp holdtime|management-address|receive|reinit|run|timer|tlv-select|transmit ...",
    "license ...",
    "line aux|con|console|tty|vty|# ...",
    "logging #",
    "logging alarm|buffered|buginf|cns-events|console|count|delimiter|discriminator|dmvpn|esm|event|exception|facility|filter|history|host|level|logfile|message-counter|module|monitor|on|origin-id|persistent|policy-firewall|queue-limit|rate-limit|reload|server|server-arp|snmp-authfail|snmp-trap|source-interface|synchronous|timestamp|trap|userinfo ...",
    "login block-for|delay|on-failure|on-success|quiet-mode ...",
    "mac access-list|address-table|authentication|limit|static ...",
    "mac-address ...",
    "mac-address-table ...",
    "memory ...",
    "mls ...",
    "monitor session # destination|filter|source|type|description|shut|no ...",
    "monitor event-trace|session|capture ...",
    "mpls ...",
    "network-policy ...",
    "ntp access-group|authenticate|authentication-key|broadcastdelay|clock-period|commit|distribute|logging|logfile|master|max-associations|maxdistance|multicast|passive|peer|server|source|source-interface|trusted-key|update-calendar ...",
    "ntp authentication-key # cmac-aes-128|hmac-sha1|hmac-sha2-256|md5|sha1|sha2 ...",
    // Of a `track … list`, which is no section here.
    "object # ...",
    "object-group ...",
    "parser ...",
    "password ...",
    "platform ...",
    "policy-map type ...",
    "policy-map *",
    "port-channel ...",
    "port-profile ...",
    "power ...",
    "privilege ...",
    "process ...",
    "qos ...",
    "radius server *",
    "radius-server ...",
    "radius-server host|key ...",
    "radius-server host * acct-port|alias|auth-port|backoff|key|non-standard|pac|retransmit|timeout ...",
    "radius-server host * acct-port|auth-port|retransmit|timeout # acct-port|auth-port|key|retransmit|timeout ...",
    "radius-server host * acct-port|auth-port|retransmit|timeout # acct-port|auth-port|retransmit|timeout # key|retransmit|timeout ...",
    "redundancy ...",
    "rmon ...",
    "route-map * permit|deny #",
    "route-map *",
    "router bgp|eigrp|isis|lisp|mobile|odr|ospf|ospfv3|pim|rip ...",
    "scheduler ...",
    "sdm ...",
    "service alignment|call-home|compress-config|config|counters|dhcp|disable-ip-fast-frag|exec-callback|exec-wait|finger|hide-telnet-addresses|internal|linenumber|nagle|old-slip-prompts|pad|password-encryption|password-recovery|prompt|pt-vty-logging|sequence-numbers|slave-log|tcp-keepalives-in|tcp-keepalives-out|tcp-small-servers|telnet-zeroidle|timestamps|udp-small-servers|unsupported-transceiver ...",
    "snmp ...",
    "snmp-server aaa|aaa-user|access-policy|cache|chassis-id|community|contact|context|counters|enable|engineID|file-transfer|globalEnforcePriv|group|host|if-index|ifindex|inform|informs|ip|location|manager|mib|name|packetsize|password-policy|protocol|queue-length|queue-limit|rmon|source-interface|sysname|system-shutdown|tcp-session|tftp-server-list|trap|trap-source|trap-timeout|traps|usm|user|view ...",
    "snmp-server host * * ...",
    "snmp-server host * informs|traps|use-vrf|vrf * ...",
    "snmp-server host * version 1|2c * ...",
    "snmp-server host * version 3 auth|noauth|priv * ...",
    "snmp-server host * informs|traps version 1|2c * ...",
    "snmp-server host * informs|traps version 3 auth|noauth|priv * ...",
    "snmp-server host * vrf * version 1|2c * ...",
    "snmp-server host * vrf * version 3 auth|noauth|priv * ...",
    "snmp-server host * vrf * informs|traps version 1|2c * ...",
    "snmp-server host * vrf * informs|traps version 3 auth|noauth|priv * ...",
    "snmp-server user * * v1|v2c|v3 ...",
    "snmp-server user * * v3 auth|encrypted|access ...",
    "snmp-server user * * v3 auth * * priv ...",
    "snmp-server user * * v3 auth * * ...",
    "snmp-server user * * v3 encrypted auth * * priv ...",
    "spanning-tree backbonefast|bridge|dispute|etherchannel|extend|guard|logging|loopguard|mode|mst|optimize|pathcost|port|portfast|sso|transmit|uplinkfast|vlan ...",
    "stackwise-virtual",
    "standby ...",
    "subscriber ...",
    "switch ...",
    "system ...",
    "table-map *",
    "tacacs server *",
    "tacacs-server ...",
    "tacacs-server host|key ...",
    "tacacs-server host * key|nat|port|single-connection|timeout ...",
    "tacacs-server host * port|timeout # key|port|single-connection|timeout ...",
    "tacacs-server host * port|timeout # port|timeout # key|single-connection ...",
    "template ...",
    "tftp-server ...",
    "time-range *",
    "track # application|interface|ip|ipv6|list|rtr|stub-object ...",
    "transceiver ...",
    "udld aggressive|enable|message|recovery|reset ...",
    "username * access-class|aaa|algorithm-type|autocommand|callback-dialstring|common-criteria-policy|dnis|formdata|group|mac|ma-uid|nocallback-verify|noescape|nohangup|nopassword|one-time|password|privilege|role|secret|sshkey|ssh-cert-dn|user-maxlinks|view|# ...",
    "username * privilege # access-class|algorithm-type|autocommand|common-criteria-policy|nohangup|noescape|nopassword|password|role|secret|view ...",
    "username * algorithm-type * secret ...",
    "version ...",
    "virtual-service ...",
    "vlan access-list|access-map|accounting|configuration|database|dot1q|filter|group|internal|long-name|policy ...",
    "vlan # ...",
    "vpc ...",
    "vrf context|definition|forwarding|instance *",
    "vtp client|domain|file|interface|mode|password|pruning|server|transparent|v2-mode|v3|version|primary ...",
    "wireless ...",
];

const INTERFACE: &[&str] = &[
    "access-session ...",
    "arp ...",
    "authentication ...",
    "auto ...",
    "bandwidth #",
    "bandwidth inherit|qos-reference|receive ...",
    "bfd ...",
    "cdp enable|tlv",
    "channel-group # mode active|auto|desirable|on|passive",
    "channel-group auto",
    "channel-protocol lacp|pagp",
    "carrier-delay ...",
    "clock ...",
    "crypto ...",
    "delay #",
    "description ...",
    "device-tracking ...",
    "dot1x ...",
    "duplex auto|full|half",
    "encapsulation dot1Q # native",
    "encapsulation dot1Q # second-dot1q ...",
    "encapsulation dot1Q vlan #",
    "encapsulation default|frame-relay|hdlc|isl|lapb|ppp|slip|untagged|vxlan ...",
    "end",
    "exit",
    "fair-queue ...",
    "flowcontrol receive|send desired|off|on",
    "frame-relay ...",
    "full-duplex",
    "glbp ...",
    "glbp # authentication|client-cache|forwarder|ip|ipv6|load-balancing|name|preempt|priority|timers|weighting ...",
    "glbp # authentication md5|text ...",
    "glbp # authentication md5 key-chain|key-string ...",
    "half-duplex",
    "hold-queue # in|out",
    "hsrp ...",
    "ip access-group * in|out",
    "ip accounting|admission|arp|authentication|bandwidth-percent|bgp|broadcast-address|cef|cgmp|dampening-change|dampening-interval|device|dhcp|directed-broadcast|dvmrp|eigrp|flow ...",
    "ip address # # secondary",
    "ip address # # route-preference|tag ...",
    "ip address # route-preference|secondary|tag ...",
    "ip address dhcp|negotiated|pool|virtual ...",
    "ip forward|header-compression|hello-interval|helper-address|hold-time|igmp|information-reply|inspect|irdp|load-sharing|local-proxy-arp|mask-reply|mobile|mroute-cache|mtu|multicast ...",
    "ip nat allow-static-host|create|enable|inside|outside ...",
    "ip nbar|next-hop-self|nhrp|ospf|pim|policy|port-unreachable|probe|proxy-arp|rarp-server|redirects|rgmp|rip|route-cache|router|rsvp|rtp ...",
    "ip nhrp attribute|authentication|connect|group|holdtime|interest|map|max-send|network-id|nhs|record|redirect|registration|responder|server-only|shortcut|summary-map|trigger-svc|use ...",
    "ip ospf # area ...",
    "ip ospf area|authentication|authentication-key|bfd|cost|database-filter|dead-interval|demand-circuit|fast-reroute|flood-reduction|hello-interval|lls|message-digest-key|mtu-ignore|multi-area|name|network|prefix-suppression|priority|resync-timeout|retransmit-interval|shutdown|transmit-delay|ttl-security ...",
    "ip ospf message-digest-key # md5 ...",
    "ip sap|scp|security|source|split-horizon|summary-address|tcp|tftp|traffic-export|unnumbered|unreachables|urd|verify|virtual-reassembly|virtual-router|vrf|wccp|wrr ...",
    "ipv6 ...",
    "isis ...",
    "keepalive ...",
    "l2protocol-tunnel ...",
    "lacp ...",
    "lldp med-tlv-select|receive|tlv-select|transmit ...",
    "load-interval #",
    "logging event ...",
    "loopback ...",
    "mab ...",
    "mac ...",
    "mac-address ...",
    "macro ...",
    "mdix auto",
    "media-type ...",
    "mlag ...",
    "mls ...",
    "mop ...",
    "mpls ...",
    "mtu #",
    "negotiation auto",
    "nmsp ...",
    // A network under an interface of an IOS XR routing process.
    "network broadcast|non-broadcast|point-to-multipoint|point-to-point",
    "ntp ...",
    "ospfv3 ...",
    "peer ...",
    "policy ...",
    "power inline auto|consumption|delay|never|police|port|static ...",
    "ppp ...",
    "ppp chap hostname|ignoreus|password|refuse|splitnames|wait ...",
    "ppp pap refuse|sent-username ...",
    "ppp pap sent-username * password ...",
    "pppoe ...",
    "pppoe-client ...",
    "priority-queue out",
    "private-vlan ...",
    "queue-set #",
    "rate-limit ...",
    "service instance # ...",
    "service-policy input|output|type *",
    "service-policy *",
    "shape ...",
    "shutdown",
    "snmp ifindex|trap ...",
    "source ...",
    "spanning-tree bpdufilter|bpduguard disable|enable",
    "spanning-tree bpdufilter|bpduguard",
    "spanning-tree cost|port-priority #",
    "spanning-tree guard loop|none|root",
    "spanning-tree link-type point-to-point|shared",
    "spanning-tree mst|vlan|stack-port|bridge ...",
    "spanning-tree port type edge|network|normal ...",
    "spanning-tree portfast disable|edge|network|normal|trunk ...",
    "spanning-tree portfast",
    "speed #",
    "speed auto|forced|nonegotiate|sfp-speed-negotiate ...",
    "srr-queue ...",
    "standby # authentication|bfd|description|follow|ip|ipv6|mac-address|mac-refresh|name|preempt|priority|timers|track ...",
    "standby authentication|bfd|delay|description|follow|ip|ipv6|mac-address|mac-refresh|name|preempt|priority|redirect|redirects|timers|track|use-bia|version ...",
    "standby # authentication *",
    "standby # authentication md5|text ...",
    "standby # authentication md5 key-chain|key-string ...",
    "standby authentication *",
    "standby authentication md5|text ...",
    "standby authentication md5 key-chain|key-string ...",
    "storm-control action shutdown|trap",
    "storm-control broadcast|multicast|unicast include|level ...",
    "switch virtual link #",
    "switchport access vlan #",
    "switchport access vlan dynamic",
    "switchport autostate|backup|block|capture|dot1q|host|monitor|nonegotiate|phone|private-vlan|protected|priority|tool|vlan|vepa ...",
    "switchport mode access|dot1q-tunnel|dynamic|fex-fabric|private-vlan|trunk ...",
    "switchport port-security aging|limit|mac-address|maximum|violation ...",
    "switchport port-security",
    "switchport priority default|extend|override ...",
    "switchport trunk allowed vlan add|all|except|none|remove ...",
    "switchport trunk allowed vlan #",
    "switchport trunk encapsulation dot1q|isl|negotiate",
    "switchport trunk group|pruning ...",
    "switchport trunk native vlan # ...",
    "switchport trunk native vlan tag",
    "switchport voice detect|vlan ...",
    "switchport",
    "trust ...",
    "tunnel bandwidth|checksum|destination|key|mode|mpls|path-mtu-discovery|protection|route-via|sequence-datagrams|source|tos|ttl|udlr|vrf ...",
    "tx-ring-limit #",
    "udld aggressive|disable|enable|port ...",
    "vpc ...",
    "vrf forwarding|member *",
    "vrrp ...",
    "vrrp # address-family|authentication|description|ip|ipv6|name|preempt|priority|shutdown|sso|timers|track ...",
    "vrrp # authentication *",
    "vrrp # authentication md5|text ...",
    "vrrp # authentication md5 key-chain|key-string ...",
    "wrr-queue ...",
    "xconnect ...",
];

const VLAN: &[&str] = &[
    "backupcrf ...",
    "end",
    "exit",
    "media ...",
    "mtu #",
    "name ...",
    "private-vlan association|community|isolated|primary ...",
    "remote-span",
    "shutdown",
    "state active|suspend",
    "tb-vlan1|tb-vlan2 ...",
    "trunk ...",
    "vn-segment #",
];

const LINE: &[&str] = &[
    "absolute-timeout #",
    "access-class * in|out ...",
    "activation-character ...",
    "authorization ...",
    "autocommand ...",
    "autohangup",
    "autoselect ...",
    "autobaud",
    "buffer-length ...",
    "databits #",
    "end",
    "escape-character ...",
    "exec",
    "exec-banner",
    "exec-character-bits #",
    "exec-timeout # #",
    "exit",
    "flowcontrol ...",
    "history size #",
    "history",
    "international",
    "ip ...",
    "ipv6 access-class * in|out",
    "length #",
    "location ...",
    "logging synchronous ...",
    "login authentication|local|tacacs *",
    "login",
    "logout-warning #",
    "modem ...",
    "monitor",
    "motd-banner",
    "notify",
    "parity ...",
    "password ...",
    "privilege level #",
    "refuse-message ...",
    "rotary #",
    "rxspeed #",
    "session-limit #",
    "session-timeout # ...",
    "speed #",
    "stopbits #",
    "telnet ...",
    "terminal-type ...",
    "timeout login response #",
    "transport input|output|preferred acercon|all|lapb-ta|lat|mop|nasi|none|pad|rlogin|ssh|telnet|udptn|v120 ssh|telnet",
    "transport input|output|preferred acercon|all|lapb-ta|lat|mop|nasi|none|pad|rlogin|ssh|telnet|udptn|v120",
    "txspeed #",
    "vacant-message ...",
    "vrf-also",
    "width #",
];

const ROUTER: &[&str] = &[
    "activate",
    "address-family ...",
    "aggregate-address ...",
    "area * authentication|default-cost|filter-list|nssa|range|sham-link|stub|virtual-link ...",
    "area * virtual-link * authentication|authentication-key|dead-interval|hello-interval|message-digest-key|retransmit-interval|transmit-delay|ttl-security ...",
    "area * virtual-link * message-digest-key # md5 ...",
    "auto-cost reference-bandwidth # ...",
    "auto-summary",
    "bfd ...",
    "bgp ...",
    "capability ...",
    "compatible ...",
    "default-information allowed|in|originate|out ...",
    "default-metric ...",
    "distance ...",
    "distribute-list ...",
    "domain-id|domain-tag ...",
    "eigrp default-route-tag|event-log-size|event-logging|log-neighbor-changes|log-neighbor-warnings|router-id|stub ...",
    "end",
    "exit",
    "exit-address-family",
    "exit-af-interface",
    "exit-af-topology",
    "exit-peer-policy",
    "exit-peer-session",
    "exit-service-family",
    "flash-update-threshold #",
    "fast-reroute ...",
    "graceful-restart ...",
    "ignore lsa ...",
    "input-queue #",
    "ispf",
    "is-type ...",
    "limit ...",
    "log-adjacency-changes ...",
    "max-lsa|max-metric ...",
    "maximum-paths|maximum-prefix|maximum-routes ...",
    "metric|metric-style ...",
    "mpls ...",
    "neighbor * activate|additional-paths|advertise|advertise-map|advertisement-interval|allowas-in|as-override|bfd|bmp-activate|capability|cluster-id|cost|database-filter|default-originate|description|disable-connected-check|distribute-list|dmzlink-bw|ebgp-multihop|fall-over|filter-list|ha-mode|inherit|internal-vpn-client|local-as|log-neighbor-changes|maximum-prefix|next-hop-self|next-hop-unchanged|password|path-attribute|peer-group|poll-interval|prefix-list|priority|remote-as|remove-private-as|route-map|route-reflector-client|route-server-client|send-community|send-label|shutdown|slow-peer|soft-reconfiguration|soo|timers|translate-update|transport|ttl|ttl-security|unsuppress-map|update-source|version|weight ...",
    "neighbor * # ...",
    // The same on EOS.
    "neighbor * peer group *",
    "net ...",
    "network # area ...",
    "network # # area ...",
    "network # backdoor|mask|route-map ...",
    "network #",
    "no-summary",
    "nsf ...",
    "offset-list ...",
    "output-delay #",
    "passive-interface ...",
    "prefix-suppression ...",
    "queue-depth ...",
    "redistribute ...",
    "router-id #",
    "shutdown",
    "spf-interval ...",
    "summary-address ...",
    "summary-metric ...",
    "synchronization",
    "table-map ...",
    "template peer-policy|peer-session *",
    "timers ...",
    "traffic-share ...",
    "ttl-security ...",
    "validate-update-source",
    "variance #",
    "version 1|2",
    "vrf ...",
];

const ACCESS_LIST: &[&str] = &[
    "# deny|permit|remark|evaluate|dynamic ...",
    "default ...",
    "deny ...",
    "dynamic ...",
    "end",
    "evaluate ...",
    "exit",
    "permit ...",
    "remark ...",
    "sequence # ...",
    "statistics per-entry",
];

const CLASS_MAP: &[&str] = &["description ...", "end", "exit", "match ...", "rename *"];

const POLICY_MAP: &[&str] = &[
    "class type|insert-before ...",
    "class *",
    "description ...",
    "end",
    "exit",
    "rename *",
    "sequence ...",
];

const CLASS: &[&str] = &[
    "bandwidth ...",
    "class type|insert-before ...",
    "class *",
    "compress header ...",
    "compression ...",
    "congestion-control ...",
    "description ...",
    "drop",
    "end",
    "estimate ...",
    "exit",
    "fair-queue ...",
    "mls ...",
    "netflow-sampler *",
    "pass ...",
    "police ...",
    "priority ...",
    "queue-buffers ...",
    "queue-limit ...",
    "random-detect ...",
    "service-policy *",
    "set ...",
    "shape ...",
    "trust ...",
];

const DHCP_POOL: &[&str] = &[
    "accounting *",
    "address # ...",
    "bootfile *",
    "class *",
    "client-identifier *",
    "client-name *",
    "default-router # ...",
    "dns-server # ...",
    "domain-name *",
    "end",
    "exit",
    "hardware-address * ...",
    "host # ...",
    "import all",
    "lease # ...",
    "lease infinite",
    "netbios-name-server # ...",
    "netbios-node-type *",
    "network # ...",
    "next-server # ...",
    "option # ascii|hex|ip ...",
    "origin ...",
    "relay ...",
    "renew ...",
    "reserved-only",
    "subnet ...",
    "update ...",
    "utilization ...",
    "vrf *",
];

const ROUTE_MAP: &[&str] = &[
    "continue ...",
    "description ...",
    "end",
    "exit",
    "match ...",
    "set ...",
];

const VRF: &[&str] = &[
    "address-family ...",
    "context *",
    "description ...",
    "end",
    "exit",
    "exit-address-family",
    "export map|ipv4|ipv6|vrf ...",
    "import map|ipv4|ipv6|vrf ...",
    "ip ...",
    "ipv6 ...",
    "maximum routes ...",
    "mdt ...",
    "rd *",
    "route-replicate ...",
    "route-target both|export|import * ...",
    "route-target *",
    "shutdown",
    "vnet tag ...",
    "vni # ...",
    "vpn id *",
];

/// What may stand at one place of a command, and what after it.
#[derive(Default)]
struct Step {
    words: Vec<(&'static str, Step)>,
    value: Option<Box<Step>>,
    name: Option<Box<Step>>,
    /// Whatever follows is not read.
    rest: bool,
    /// The command may end here.
    ends: bool,
}

impl Step {
    fn add(&mut self, words: &[&'static str]) {
        let Some((word, after)) = words.split_first() else {
            self.ends = true;
            return;
        };
        match *word {
            "..." => {
                self.rest = true;
                self.ends = true;
            }
            "#" => self.value.get_or_insert_default().add(after),
            "*" => self.name.get_or_insert_default().add(after),
            either => {
                for word in either.split('|') {
                    if word == "#" {
                        self.value.get_or_insert_default().add(after);
                        continue;
                    }
                    let at = match self.words.iter().position(|(known, _)| *known == word) {
                        Some(at) => at,
                        None => {
                            self.words.push((word, Step::default()));
                            self.words.len() - 1
                        }
                    };
                    self.words[at].1.add(after);
                }
            }
        }
    }

    fn of(phrases: &'static [&'static str]) -> Step {
        let mut root = Step::default();
        for phrase in phrases {
            root.add(&phrase.split(' ').collect::<Vec<_>>());
        }
        root
    }
}

fn commands(mode: Mode) -> &'static Step {
    macro_rules! read_once {
        ($phrases:expr) => {{
            static STEPS: LazyLock<Step> = LazyLock::new(|| Step::of($phrases));
            &STEPS
        }};
    }
    match mode {
        Mode::Global => read_once!(GLOBAL),
        Mode::Interface => read_once!(INTERFACE),
        Mode::Vlan => read_once!(VLAN),
        Mode::Line => read_once!(LINE),
        Mode::Router => read_once!(ROUTER),
        Mode::AccessList => read_once!(ACCESS_LIST),
        Mode::ClassMap => read_once!(CLASS_MAP),
        Mode::PolicyMap => read_once!(POLICY_MAP),
        Mode::Class => read_once!(CLASS),
        Mode::DhcpPool => read_once!(DHCP_POOL),
        Mode::RouteMap => read_once!(ROUTE_MAP),
        Mode::Vrf => read_once!(VRF),
    }
}

/// Words a device takes in full as well as the longer one they start, so that
/// something shorter still is the longer one: `line c 0`.
const ALSO_SHORT: &[&str] = &["con"];

/// One way to read the words of a line: for each, as far as the command is
/// known here, the word it stands for, or `None` where it is a value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) words: Vec<Option<&'static str>>,
    /// Every word of the line belongs to the command, and it may end there.
    whole: bool,
}

/// How these words read in `mode`, all the ways that make the most of them.
/// Nothing where not even the first is known there.
pub(crate) fn readings(words: &[&str], mode: Mode) -> Vec<Reading> {
    let mut found = Vec::new();
    follow(commands(mode), words, Vec::new(), &mut found);
    let much = |reading: &Reading| (reading.words.len(), reading.whole);
    let best = found.iter().map(much).max().unwrap_or_default();
    if best.0 == 0 {
        return Vec::new();
    }
    found.retain(|reading| much(reading) == best);
    // The line as it was typed is one of its readings: `m` can be what
    // somebody called a class map.
    let as_typed = |reading: &Reading| {
        reading
            .words
            .iter()
            .zip(words)
            .all(|(read, typed)| read.is_none_or(|read| read.eq_ignore_ascii_case(typed)))
    };
    if let Some(at) = found.iter().position(as_typed) {
        return vec![found.swap_remove(at)];
    }
    found
}

fn follow(step: &Step, words: &[&str], read: Vec<Option<&'static str>>, found: &mut Vec<Reading>) {
    let with = |word: Option<&'static str>| {
        let mut read = read.clone();
        read.push(word);
        read
    };
    let Some(word) = words.get(read.len()) else {
        let whole = step.ends;
        found.push(Reading { words: read, whole });
        return;
    };
    if let Some((known, next)) = step
        .words
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(word))
    {
        return follow(next, words, with(Some(known)), found);
    }
    let is_word = word.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    if let Some(next) = step.value.as_deref().filter(|_| !is_word) {
        return follow(next, words, with(None), found);
    }
    let mut goes_on = false;
    // A word starts with a letter, whatever its case: `Desc`, `SW`.
    if word.chars().all(|c| c.is_ascii_alphabetic() || c == '-') && !word.starts_with('-') {
        let start = word.to_ascii_lowercase();
        for (known, next) in &step.words {
            if known.to_ascii_lowercase().starts_with(&start) && !ALSO_SHORT.contains(known) {
                follow(next, words, with(Some(known)), found);
                goes_on = true;
            }
        }
    }
    if let Some(next) = &step.name {
        follow(next, words, with(None), found);
        goes_on = true;
    }
    if !goes_on {
        let whole = step.rest;
        found.push(Reading { words: read, whole });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str, mode: Mode) -> Vec<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut out: Vec<String> = readings(&words, mode)
            .into_iter()
            .map(|reading| {
                let mut out: Vec<&str> = reading
                    .words
                    .iter()
                    .zip(&words)
                    .map(|(read, typed)| read.unwrap_or(typed))
                    .collect();
                out.extend(&words[reading.words.len()..]);
                out.join(" ")
            })
            .collect();
        out.sort();
        out
    }

    #[test]
    fn a_line_cut_short_has_the_reading_the_open_section_gives_it() {
        for (mode, typed, full) in [
            (Mode::Global, "int fa0/3", "interface fa0/3"),
            (Mode::Global, "en sec 5 x", "enable secret 5 x"),
            (Mode::Global, "ip rou 0.0.0.0 0.0.0.0 10.0.0.1", ""),
            (
                Mode::Global,
                "ip dom name x.example",
                "ip domain name x.example",
            ),
            (Mode::Global, "line c 0", "line console 0"),
            (
                Mode::Global,
                "ip acc ext WEB",
                "ip access-list extended WEB",
            ),
            (Mode::Interface, "desc Staff PC1", "description Staff PC1"),
            (Mode::Interface, "sw acc vl 10", "switchport access vlan 10"),
            (Mode::Interface, "sw mo acc", "switchport mode access"),
            (
                Mode::Interface,
                "sw tr al v ad 30",
                "switchport trunk allowed vlan add 30",
            ),
            (Mode::Interface, "shut", "shutdown"),
            (Mode::Interface, "sp 100", "speed 100"),
            (
                Mode::Interface,
                "ip add 10.0.0.1 255.255.255.0",
                "ip address 10.0.0.1 255.255.255.0",
            ),
            (
                Mode::Interface,
                "chan 1 mo act",
                "channel-group 1 mode active",
            ),
            (Mode::Interface, "SW mode ACCESS", "switchport mode access"),
            (Mode::Line, "trans in ssh", "transport input ssh"),
            (Mode::Line, "logg syn", "logging synchronous"),
            (
                Mode::Router,
                "netw 10.0.0.0 0.0.0.255 ar 0",
                "network 10.0.0.0 0.0.0.255 area 0",
            ),
            (
                Mode::Router,
                "nei 10.0.0.2 remote 65001",
                "neighbor 10.0.0.2 remote-as 65001",
            ),
            (Mode::Vlan, "na Staff", "name Staff"),
        ] {
            let found = read(typed, mode);
            if full.is_empty() {
                assert!(found.len() > 1, "{typed}: {found:?}");
            } else {
                assert_eq!(found, [full], "{typed}");
            }
        }
    }

    #[test]
    fn a_line_written_out_reads_as_it_is() {
        for (mode, line) in [
            (Mode::Global, "ip domain name lab.example"),
            (Mode::Global, "ip domain-name lab.example"),
            (Mode::Global, "line con 0"),
            (Mode::Global, "ip host files 10.0.0.9"),
            (Mode::Global, "snmp-server enable traps"),
            (Mode::Global, "username ad privilege 15 secret x"),
            (Mode::Global, "class-map m"),
            (Mode::Global, "ip access-list ex"),
            (Mode::Interface, "encapsulation dot1Q 100"),
            (Mode::Interface, "encapsulation dot1q 100"),
            (Mode::Interface, "switchport"),
            (Mode::Interface, "service-policy in"),
            (Mode::Line, "login"),
            (Mode::Line, "exec-timeout 5 0"),
        ] {
            let words: Vec<&str> = line.split_whitespace().collect();
            let found = readings(&words, mode);
            assert_eq!(found.len(), 1, "{line}: {found:?}");
            assert!(
                found[0]
                    .words
                    .iter()
                    .zip(&words)
                    .all(|(read, typed)| read.is_none_or(|read| read.eq_ignore_ascii_case(typed))),
                "{line}: {found:?}"
            );
        }
        assert!(readings(&["frobnicate"], Mode::Global).is_empty());
    }

    #[test]
    fn the_section_that_is_open_says_which_commands_there_are() {
        let open = |sections: &[&str]| {
            let open: Vec<String> = sections.iter().map(|line| line.to_string()).collect();
            Mode::of(&open)
        };
        for (sections, mode) in [
            (&[][..], Some(Mode::Global)),
            (&["interface FastEthernet0/1"], Some(Mode::Interface)),
            (&["vlan 10,20"], Some(Mode::Vlan)),
            (&["vlan access-map X 10"], None),
            (&["router bgp 65001"], Some(Mode::Router)),
            (
                &["router bgp 65001", "address-family ipv4 vrf RED"],
                Some(Mode::Router),
            ),
            (
                &["vrf definition RED", "address-family ipv4"],
                Some(Mode::Vrf),
            ),
            (&["ip vrf RED"], Some(Mode::Vrf)),
            (&["policy-map WAN", "class VOICE"], Some(Mode::Class)),
            (&["ip dhcp pool OFFICE"], Some(Mode::DhcpPool)),
            (&["key chain OSPF"], None),
        ] {
            assert_eq!(open(sections), mode, "{sections:?}");
        }
    }
}
