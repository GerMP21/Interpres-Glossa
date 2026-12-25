<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# WiFi

When a station loses its connection, these commands show which networks reach that spot and how strong they are. **They only observe:** Interpres cannot connect, disconnect, change a profile or turn the radio on.

It needs NetworkManager, the network service of most desktop systems.

## The current connection

```console
$ interpres-cli wifi status
wlan9: connected
  Network   Workshop
  BSSID     02:00:00:00:00:01
  Channel   channel 6 (2.4 GHz)
  Signal    71 %   -47 dBm
  Security  WPA2
```

If WiFi cannot be used, it says why and what to do.

## The networks nearby

```console
$ interpres-cli wifi scan
BSSID              Signal           Seen  Channel  Network
02:00:00:00:00:02   88 %     - dBm    40 s      100  Workshop  [WPA2]
02:00:00:00:00:01   71 %   -47 dBm     0 s        6  Workshop  [WPA2]  connected
02:00:00:00:00:03   20 %     - dBm       -       36  (hidden)  [open]
```

Each line is an access point. Two with the same name are two devices, or two radios of one.

### Units

- **The percentage** is a quality that NetworkManager calculates. It is good to compare networks on the same computer, and it is not a measurement.
- **dBm** is the power that the radio measured: -50 is strong, and below -80 many devices lose the connection. `-` means that the driver did not say it. Interpres never calculates one from the other.

An antenna, a case or another radio changes both. The station may receive more or less than this computer at the same spot.

### Age

**Seen** is the time since the access point was heard. NetworkManager keeps networks for some minutes after they are gone, so an old one may not reach this spot any more.

NetworkManager refuses a scan soon after another one. The command then warns, and shows what was already known with its age.

## Follow a signal

```console
$ interpres-cli wifi watch --every 5 --seconds 1
      0 s   71 %   -47 dBm
```

Use it while you move an antenna or walk around. Every reading goes to the [session](../sessions.md) with its time.

- Without an address, it follows the connected access point, which the radio measures all the time. No scan is made, since it would interrupt the connection.
- With the BSSID of another one, a reading is as old as the last scan. Interpres asks for a new one every 10 seconds at most, so wait at each spot.
- `not heard` means that the access point is not in the last scan. It can come back.

The session keeps the names and addresses of all the networks heard, which can reveal where you were. Consider it before you share one.
