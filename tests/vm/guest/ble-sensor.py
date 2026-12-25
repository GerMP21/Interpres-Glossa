# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""A Bluetooth sensor on the second virtual radio of the test VM.

Written from the D-Bus documentation of BlueZ: `org.bluez.GattManager`,
`org.bluez.GattCharacteristic` and `org.bluez.LEAdvertisement`. It has a battery that
can be read, a temperature that notifies, and a value that can be written, which says
so if somebody does it.
"""

import os
import sys

from gi.repository import Gio, GLib

assert os.environ.get("INTERPRES_TEST_VM") == "1", "only for the test VM"
adapter = f"/org/bluez/{sys.argv[1]}"
bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)


def standard(number):
    return f"0000{number}-0000-1000-8000-00805f9b34fb"


INTERFACES = Gio.DBusNodeInfo.new_for_xml("""<node>
<interface name="org.freedesktop.DBus.ObjectManager">
  <method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method>
</interface>
<interface name="org.bluez.GattService1">
  <property name="UUID" type="s" access="read"/>
  <property name="Primary" type="b" access="read"/>
</interface>
<interface name="org.bluez.GattCharacteristic1">
  <method name="ReadValue"><arg type="a{sv}" direction="in"/><arg type="ay" direction="out"/></method>
  <method name="WriteValue"><arg type="ay" direction="in"/><arg type="a{sv}" direction="in"/></method>
  <method name="StartNotify"/>
  <method name="StopNotify"/>
  <property name="UUID" type="s" access="read"/>
  <property name="Service" type="o" access="read"/>
  <property name="Flags" type="as" access="read"/>
</interface>
<interface name="org.bluez.LEAdvertisement1">
  <method name="Release"/>
  <property name="Type" type="s" access="read"/>
  <property name="LocalName" type="s" access="read"/>
  <property name="ServiceUUIDs" type="as" access="read"/>
</interface>
</node>""")

SERVICE, CHARACTERISTIC = "org.bluez.GattService1", "org.bluez.GattCharacteristic1"
objects = {}


def service(path, number):
    objects[path] = {
        SERVICE: {
            "UUID": GLib.Variant("s", standard(number)),
            "Primary": GLib.Variant("b", True),
        }
    }


def characteristic(path, number, *flags):
    objects[path] = {
        CHARACTERISTIC: {
            "UUID": GLib.Variant("s", standard(number)),
            "Service": GLib.Variant("o", path.rsplit("/", 1)[0]),
            "Flags": GLib.Variant("as", flags),
        }
    }


service("/sensor/battery", "180f")
characteristic("/sensor/battery/level", "2a19", "read")
service("/sensor/air", "181a")
characteristic("/sensor/air/temperature", "2a6e", "notify")
characteristic("/sensor/air/setting", "2a6f", "read", "write")
advertisement = {
    "Type": GLib.Variant("s", "peripheral"),
    "LocalName": GLib.Variant("s", "Station"),
    "ServiceUUIDs": GLib.Variant("as", [standard("180f")]),
}
timer = 0
sent = 0


def notify():
    global sent
    sent += 1
    value = GLib.Variant("ay", (2500 + sent).to_bytes(2, "little"))
    changes = GLib.Variant("(sa{sv}as)", (CHARACTERISTIC, {"Value": value}, []))
    bus.emit_signal(None, "/sensor/air/temperature", "org.freedesktop.DBus.Properties",
                    "PropertiesChanged", changes)
    return True


def call(_bus, _sender, path, _interface, method, arguments, invocation):
    global timer
    answer = None
    if method == "GetManagedObjects":
        answer = GLib.Variant("(a{oa{sa{sv}}})", (objects,))
    elif method == "ReadValue":
        print("read", path, flush=True)
        answer = GLib.Variant("(ay)", (b"\x57",))
    elif method == "WriteValue":
        print("WRITTEN", path, arguments.unpack()[0], flush=True)
    elif method == "StartNotify":
        print("subscribed", flush=True)
        timer = timer or GLib.timeout_add(200, notify)
    elif method == "StopNotify":
        print("unsubscribed", flush=True)
        if timer:
            GLib.source_remove(timer)
        timer = 0
    invocation.return_value(answer)


def get(_bus, _sender, path, interface, name):
    return objects[path][interface][name] if path in objects else advertisement[name]


def export(path, interface):
    bus.register_object(path, INTERFACES.lookup_interface(interface), call, get, None)


export("/sensor", "org.freedesktop.DBus.ObjectManager")
for path, interfaces in objects.items():
    for interface in interfaces:
        export(path, interface)
export("/advertisement", "org.bluez.LEAdvertisement1")


def register(interface, method, path):
    def done(_bus, result):
        try:
            bus.call_finish(result)
            print("ready", method, flush=True)
        except GLib.Error as error:
            print("failed", method, error.message, flush=True)
            loop.quit()

    bus.call("org.bluez", adapter, interface, method, GLib.Variant("(oa{sv})", (path, {})),
             None, Gio.DBusCallFlags.NONE, -1, None, done)


loop = GLib.MainLoop()
register("org.bluez.GattManager1", "RegisterApplication", "/sensor")
register("org.bluez.LEAdvertisingManager1", "RegisterAdvertisement", "/advertisement")
loop.run()
