# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
# shellcheck shell=bash
#
# What the cases share. A case fails with its first command that fails.

set -Eeuo pipefail
[ "${INTERPRES_TEST_VM:-}" = 1 ] || { echo "only for the test VM" >&2; exit 1; }
trap 'echo "failed at line $LINENO: $BASH_COMMAND"; journalctl -u interpres --no-pager -n 20 -o cat' ERR
# What a case left running would also keep its output open.
trap 'pkill -KILL -u technician || true' EXIT
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
simulated=$root/tests/vm/guest

# Someone without privileges, who has no program to type a password in.
cli() { setpriv --reuid technician --regid technician --clear-groups interpres-cli "$@"; }

# Waits up to ten seconds until a command succeeds.
until_true() {
    for _ in {1..100}; do
        "$@" >/dev/null 2>&1 && return
        sleep 0.1
    done
    echo "it never happened: $*"
    return 1
}

expect_code() {
    local expected=$1 code=0
    shift
    "$@" || code=$?
    [ "$code" -eq "$expected" ] || { echo "code $code instead of $expected: $*"; return 1; }
}

# A line that starts with `!` never ends a script, so it would check nothing.
never() {
    ! "$@" || { echo "it should not happen: $*"; return 1; }
}

same() { [ "$1" = "$2" ] || { printf 'expected: %s\n   found: %s\n' "$2" "$1"; return 1; }; }

# Restarts a service. systemd stops trying when it happens too often, as here.
again() {
    systemctl reset-failed "$1" 2>/dev/null || true
    systemctl restart "$1"
}

# Lets the technician do something without a password, as an administrator could decide.
# Who is at the computer can read without this, but here nobody opened a session.
permit() {
    cat >"/etc/polkit-1/rules.d/10-$1.rules" <<RULE
polkit.addRule(function(action, subject) {
    if (action.id == "eco.interpres.$1" && subject.user == "technician")
        return polkit.Result.YES;
});
RULE
    again polkit
}
forbid() {
    rm -f "/etc/polkit-1/rules.d/10-$1.rules"
    again polkit
}
permit read
forbid write

# The identifiers of the buses that the daemon shows.
buses() {
    cli --json bridges | python3 -Ic '
import json, sys
print(*(bus["id"] for bridge in json.load(sys.stdin)["result"] for bus in bridge["buses"]))'
}

# Turns on what is off by default.
flag() { sed -i "s/^#$1 = false/$1 = true/" /etc/interpres/flags.toml; }

# Runs the daemon on simulated nodes, in the same service.
use_nodes() {
    mkdir -p /run/systemd/system/interpres.service.d
    printf '[Service]\nExecStart=\nExecStart=/usr/lib/interpres-test/simulated-buses %s\n' "$*" \
        >/run/systemd/system/interpres.service.d/simulated.conf
    systemctl daemon-reload
    again interpres
}

# The node of `i2c-stub`, and the chip of `gpio-sim`.
stub_node() { basename "$(dirname "$(grep -l 'SMBus stub' /sys/bus/i2c/devices/i2c-*/name)")"; }
lirc_node() { basename "$(readlink -f /sys/class/lirc/* | grep /virtual/ | head -n 1)"; }
sim_chip() { cat /sys/kernel/config/gpio-sim/interpres/bank/chip_name; }
