#!/usr/bin/env bash
# Runs the routed-network tests (tests/lab.rs) inside a throw-away topology of Linux network
# namespaces. Needs root (or CAP_NET_ADMIN + CAP_SYS_ADMIN) and iproute2.
#
#   client ── r1 ── r2 ── target
#
#   client  10.201.1.1/24        (ping sockets enabled, so both ICMP socket kinds are testable)
#           and 10.201.7.1, from which r1 forwards nothing (-> admin prohibited); its own table
#           has no way to 10.201.88.0/24 (host unreachable) and 10.201.89.0/24 (network)
#   r1      10.201.1.254 and .50 on the client LAN, ignores echo requests (answers ARP and TCP)
#           10.201.2.1/24 towards r2, where packets of at most 1400 bytes pass;
#           no route to 10.201.9.0/24 (-> network unreachable)
#   r2      10.201.2.254/24, 10.201.3.254/24; rejects 10.201.66.0/24 (-> admin prohibited)
#   target  10.201.3.10/24, .21 and .22
#
# The same in IPv6 where the kernel has it: fd00:201:1::1 (client), fd00:201:1::fe and
# fd00:201:2::1 (r1), fd00:201:2::fe and fd00:201:3::fe (r2), fd00:201:3::10, ::21, ::22 (target);
# r1 has no way to fd00:201:9::/64, r2 rejects fd00:201:66::/64.
#
# Usage: tests/lab/run.sh [extra arguments for the test binary]
set -euo pipefail

cd "$(dirname "$0")/../.."
crate_dir=$PWD
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/home/user/.cache/nocturne-target/netprobe}

# The integration tests of tests/lab.rs, and the unit tests named lab_* (the ones that need
# crate-internal access, such as driving the system traceroute directly).
built=$(cd ../.. && cargo test -p nocturne-netprobe --lib --test lab --no-run --message-format=json 2>/dev/null \
    | grep -o '"executable":"[^"]*"' | cut -d'"' -f4)
binary=$(echo "$built" | grep '/lab-' | tail -1)
unit_binary=$(echo "$built" | grep '/nocturne_netprobe-' | tail -1)
[ -x "$binary" ] && [ -x "$unit_binary" ] || { echo "could not build the lab tests" >&2; exit 1; }

p="npl$$"
c="$p-c"; r1="$p-r1"; r2="$p-r2"; t="$p-t"
listener_pid=""
cleanup() {
    [ -n "$listener_pid" ] && kill "$listener_pid" 2>/dev/null || true
    for ns in "$c" "$r1" "$r2" "$t"; do ip netns del "$ns" 2>/dev/null || true; done
}
trap cleanup EXIT

for ns in "$c" "$r1" "$r2" "$t"; do
    ip netns add "$ns"
    ip -n "$ns" link set lo up
    # Deterministic tests: no ICMP rate limiting inside the lab.
    ip netns exec "$ns" sysctl -qw net.ipv4.icmp_ratelimit=0
done

ip -n "$c" link add lan type veth peer name lan netns "$r1"
ip -n "$r1" link add core type veth peer name core netns "$r2"
ip -n "$r2" link add edge type veth peer name edge netns "$t"

ip -n "$c" addr add 10.201.1.1/24 dev lan
ip -n "$c" addr add 10.201.7.1/32 dev lo
ip -n "$r1" addr add 10.201.1.254/24 dev lan
ip -n "$r1" addr add 10.201.1.50/24 dev lan
ip -n "$r1" addr add 10.201.2.1/24 dev core
ip -n "$r2" addr add 10.201.2.254/24 dev core
ip -n "$r2" addr add 10.201.3.254/24 dev edge
for host in 10 21 22; do ip -n "$t" addr add "10.201.3.$host/24" dev edge; done
ip -n "$c" link set lan up; ip -n "$r1" link set lan up
ip -n "$r1" link set core up; ip -n "$r2" link set core up
ip -n "$r2" link set edge up; ip -n "$t" link set edge up

ip -n "$r1" link set core mtu 1400; ip -n "$r2" link set core mtu 1400

ip -n "$c" route add default via 10.201.1.254
ip -n "$c" route add unreachable 10.201.88.0/24
ip -n "$c" route add throw 10.201.89.0/24
ip -n "$t" route add default via 10.201.3.254
ip -n "$r1" route add 10.201.3.0/24 via 10.201.2.254
ip -n "$r1" route add 10.201.66.0/24 via 10.201.2.254
ip -n "$r1" route add prohibit default table 201
ip -n "$r1" rule add from 10.201.7.1 table 201
ip -n "$r1" route add 10.201.7.1/32 via 10.201.1.1
ip -n "$r2" route add 10.201.1.0/24 via 10.201.2.1
ip -n "$r2" route add prohibit 10.201.66.0/24
ip netns exec "$r1" sysctl -qw net.ipv4.ip_forward=1 net.ipv4.icmp_echo_ignore_all=1
ip netns exec "$r2" sysctl -qw net.ipv4.ip_forward=1
ip netns exec "$c" sysctl -qw net.ipv4.ping_group_range="0 2147483647"

export NETPROBE_LAB=1 RUST_BACKTRACE=0
if [ -e /proc/net/if_inet6 ]; then
    export NETPROBE_LAB_V6=1
    for ns in "$c" "$r1" "$r2" "$t"; do
        # No waiting for an address to be found unique, and no limit on the errors sent.
        ip netns exec "$ns" sysctl -qw net.ipv6.conf.all.disable_ipv6=0 \
            net.ipv6.conf.all.accept_dad=0 net.ipv6.icmp.ratelimit=0
    done
    ip -n "$c" addr add fd00:201:1::1/64 dev lan nodad
    ip -n "$r1" addr add fd00:201:1::fe/64 dev lan nodad
    ip -n "$r1" addr add fd00:201:2::1/64 dev core nodad
    ip -n "$r2" addr add fd00:201:2::fe/64 dev core nodad
    ip -n "$r2" addr add fd00:201:3::fe/64 dev edge nodad
    for host in 10 21 22; do ip -n "$t" addr add "fd00:201:3::$host/64" dev edge nodad; done
    ip netns exec "$r1" sysctl -qw net.ipv6.conf.all.forwarding=1
    ip netns exec "$r2" sysctl -qw net.ipv6.conf.all.forwarding=1
    ip -n "$c" -6 route add default via fd00:201:1::fe
    ip -n "$t" -6 route add default via fd00:201:3::fe
    ip -n "$r1" -6 route add fd00:201:3::/64 via fd00:201:2::fe
    ip -n "$r1" -6 route add fd00:201:66::/64 via fd00:201:2::fe
    ip -n "$r1" -6 route add unreachable fd00:201:9::/64
    ip -n "$r2" -6 route add fd00:201:1::/64 via fd00:201:2::1
    ip -n "$r2" -6 route add prohibit fd00:201:66::/64
fi

# A management port that is open on r1's second LAN address.
ip netns exec "$r1" python3 -c '
import socket, time
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("10.201.1.50", 8291)); s.listen(16)
while True:
    conn, _ = s.accept(); conn.close()
' &
listener_pid=$!
sleep 0.3

cd "$crate_dir"
ip netns exec "$c" "$binary" --test-threads=1 "$@"
ip netns exec "$c" "$unit_binary" --test-threads=1 lab_ "$@"
