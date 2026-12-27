# Design

## Context

See `proposal.md` for the reasons. `pc-508` already runs `rtl_test` and `rtl_power` apart (`program.rs`, `radio.rs`), rejects two receivers, explains who has the receiver and has a fake program for the tests.

`rtl_433` 25.12, the package of Arch, was tried on 2026-12-26 without using the radio:

| Tried | Seen |
|---|---|
| `-c /dev/null` or an empty file | It reads no other configuration |
| Without `-c` | It reads `rtl_433.conf` of the current directory. Its documentation adds the home and `/etc` |
| `-F json -M level -M protocol -M time:unix -C si` | One JSON object in each line, with `time`, `protocol`, `model`, `id`, `channel`, `battery_ok`, `temperature_C`, `humidity`, `mod`, `freq`, `rssi`, `snr` and `noise` |
| `-y` with a code of a thermometer, four times | It decodes it without a receiver, and ends with 0 |
| `-y` with the same code once | Nothing, and it ends with 1 |
| A receiver that does not exist | Nothing in the output, and it ends with 2 |
| `-V` | The version goes to the error output, and that package says `GIT-NOTFOUND` |

The same day it was run with the real receiver (RTL2832U with an FC0013), keeping only counts:

| Tried | Seen |
|---|---|
| `SIGTERM` | It ends with 0, after 119 ms, and once after 502 ms |
| A second program with the receiver in use | It ends with 2, and the error output has `usb_claim_interface error -6` |
| `-F log` next to `-F json` | The reasons go to the error output, but lines such as `SDR: Using device 0`, with the serial number, go to the normal one, between the messages |
| 80 seconds at 433.92 MHz (250 and 1024 kHz) and at 915 MHz (250, 1024 and 2048 kHz) | No message in any of them |

So which rate hears more in 915 MHz is **not known**, and nobody disconnected the receiver. Both need a real sensor and the hands of Germán.

Its help also says: 433.92 MHz and 250 kHz unless told otherwise, `-t biastee=1` powers an antenna, and `-F http` listens on every address of the computer.

## Goals / Non-Goals

**Goals:**

- Contain the program outside the daemon, as `pc-508` does.
- Decide in the daemon, and not in a client, what is saved.

**Non-Goals:**

- Our own decoders, `-X` for unknown devices, raw samples (`-w`, `-S`) and the pulse analyzer.
- Protocols that `rtl_433` has off because they are confused with noise.
- Hopping between bands: while it listens to one, it misses the other.

## Decisions

### `rtl_433` as a separate program

It knows hundreds of devices, and the package exists. Writing decoders of our own was rejected: most of these protocols are not published, and the code of `rtl_433` is GPL, so it can neither be copied nor read for ours. It runs as in `pc-508`: fixed path, empty environment, no capabilities, arguments from closed types, and killed and waited for on every way out.

The arguments are `-c /dev/null -d 0 -f <hz> -s <rate> [-g <gain>] -F json -F log -M level -C si`. `-F log` is what makes it say why it fails. Only the lines that start with `{` are messages; the others are ignored and never kept, since one has the serial number. The time is ours, because the messages arrive as they are heard. A test checks that `-t`, `-X`, `-w`, `-S`, `-F` other than `json` and `log`, and `-R` never appear.

A decision record adds this program to ADR 0013. The hardware of the exception does not change.

### The daemon filters, not the client

Every message arrives at the daemon, which sorts it:

1. **It has a known measurement** (temperature, humidity, pressure, wind, rain, light, moisture, power, energy, water): a sensor. It goes to the client that owns the bus, and to the file only if it was chosen.
2. **It has none:** not a sensor. Only its time and level leave the daemon.

The list of measurements is ours, with the name and the unit of each field, so an unknown field is not shown. A message that has a field of a key, an alarm or a door (`code`, `contact_open`, `tamper` and others) is not a sensor even if it also measures something. Filtering by a list of remotes was rejected: a new one would pass until somebody adds it.

A tire sensor counts as a sensor because of its pressure. Its identifier follows a vehicle, which is one more reason for not saving it by default.

### Choosing

`Choose(model, id, channel, saved)` applies to the capture in progress, and only its owner can call it. The choice is recorded in the session, since it explains why some data is there. It is not remembered for another capture, because the identifier changes with the battery in many models.

### `sensores-radio-N.jsonl`

One line for each message of a chosen sensor: time, model, identifier, channel, a list of values with name, unit and number, check and relative level. It is made from what was understood, and not a copy of the line of the program, so what was not recognized never reaches the disk. The file ends in the operation `radio.sensors`, with the totals of what was not saved.

### Rate

250 kHz in 433 MHz, which is the usual one of the program, and 1024 kHz in 915 MHz, where devices spread more. The limit between both is 800 MHz. The second rate is not confirmed by its documentation as a general value, and could not be measured without a sensor.

### Live data

A new kind of stream, `radio-sensors`. Each record says whether the message is saved. The network API gives only the saved ones, so a remote helper does not see the neighbors. The same holds for another program of this computer: only the one that has the bus sees what was not chosen.

### Glossa

The sensors have their own page and their own row in the list of protocols, next to the spectrum, as Modbus is next to the serial port. Each one has its own flag, so each row can say whether it is off. One page for both was rejected for that reason.

### Tests

The fake `rtl-sdr` learns to answer as `rtl_433`, also with a cut line, an unknown field, silence and a remote. In the containers, the real `rtl_433` decodes codes given with `-y`, which proves the reading of its true output without a receiver. The codes are made by us from the values that we want, and nothing recorded from a real sensor is published.

## Risks / Trade-offs

- [The JSON is not a promised interface] → Read only known fields, discard and count the rest, and record the SHA-256 of the program.
- [Messages of other people] → Nothing is saved without a choice. The manual says that rules about receiving differ in each country.
- [Noise that looks like a message] → Show the check, and mark those that have none.
- [A model with several versions has a wrong scale] → Say that the value comes from `rtl_433`, and suggest comparing it with the display of the sensor.
- [Interference of the receiver itself] → The page explains how to look at the spectrum first.

## Migration Plan

The flag is off, so nothing changes for who does not use it. Going back is turning it off or removing `rtl_433`; the saved files stay readable.
