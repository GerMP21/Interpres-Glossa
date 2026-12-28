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

# The emulated Raspberry Pi Pico, from tests/vm/build-pico or from the image of CI.
pico=${CARGO_TARGET_DIR:-$root/target}/vm-pico
[ -d "$pico" ] || pico=/opt/pico

# Installs its rule and loads its module, or ends the case and says what is missing.
pico_or_leave() {
    local module=$pico/$(uname -r)/pico-io.ko driver
    [ -e "$module" ] || {
        echo "note: the module of the Pico is not compiled for $(uname -r), so it was not checked"
        exit 0
    }
    for driver in vhci-hcd dln2 i2c-dln2 spi-dln2 gpio-dln2 dln2-adc cdc-acm spidev i2c-dev; do
        modinfo "$driver" >/dev/null 2>&1 || {
            echo "note: this kernel has no $driver, so the Pico was not checked"
            exit 0
        }
    done
    install -m 644 "$pico"/60-pico-usb-io-board.rules /usr/lib/udev/rules.d
    udevadm control --reload
    modprobe -a vhci-hcd dln2 i2c-dln2 spi-dln2 gpio-dln2 dln2-adc cdc-acm spidev i2c-dev
    if ! grep -q ^pico_io /proc/modules; then
        modinfo -F depends "$module" | tr ',' '\n' | xargs -r modprobe -a
        insmod "$module"
    fi
}

plug_pico() { systemd-run --quiet --collect --unit pico "$pico/emulator"; }
unplug_pico() { systemctl stop pico; }
pico_id() {
    cli --json bridges | python3 -Ic '
import json, sys
print(next(own["id"] for own in json.load(sys.stdin)["result"] if own["id"].startswith("pico-")))'
}
# Whether the daemon shows these buses, in any order.
has_buses() { [ "$(buses | xargs -n 1 | sort)" = "$(xargs -n 1 <<<"$1" | sort)" ]; }
# The nodes of its buses.
pico_nodes() {
    local usb
    usb=$(dirname "$(grep -l '^6170$' /sys/bus/usb/devices/*/idProduct)")
    find "$usb/" -name dev -path '*:1.*' -printf '%h\n' | xargs -n 1 basename |
        grep -E '^(i2c-|spidev|iio:|ttyACM)' | grep -v "$(basename "$usb"/*:1.9/tty/*)"
}
