# Interpres session format, version 2

This document defines the files of a session, so that any program can read and write them. It is licensed under [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/). The samples in `tests/data/sessions/` are under CC0-1.0, and `tests/session-format/read.py` is a small reader that was written only from this document. [Sessions](../sessions.md) explains how to use sessions from Interpres.

A field is always written with the name that is in the first column of a table. A program that writes a session must not add fields that are not here. A program that reads one should ignore the fields that it does not know.

## The directory

A session is one directory. Its name is the `id` of the session. All the text is UTF-8, with lines that end in a line feed.

| File | When | Content |
|---|---|---|
| `sesion.toml` | Always | What the session is, and with what it was recorded |
| `transacciones.jsonl` | Always | Everything that happened, in order |
| `escrituras.log` | If something was written | One readable line for each write |
| `memoria-N.bin` | If a memory was copied | Its bytes from the address 0. N starts at 1. The operation `flash.dump` says whether it is complete. |
| `captura-N.sr` | If a logic analyzer captured something | Its samples, in version 2 of the [format of sigrok](https://sigrok.org/wiki/File_format:Sigrok/v2). N starts at 1. The operation `logic.capture` says whether it is complete. It never has anything from a bridge. |
| `trafico-N.btsnoop` | If the traffic of a Bluetooth device was captured | Its packets, in the format of `btmon`, which `btsnoop(7)` describes, with the type 2001 of Linux. N starts at 1. It never has packets of other devices nor of a pairing. The operation `ble.capture` says how many are not there. |
| `espectro-N.csv` | If the levels of radio frequencies were measured | [Every sweep](#spectrum), as text. N starts at 1. The operation `radio.spectrum` says how it was measured and whether it is complete. |
| `sensores-radio-N.jsonl` | If the messages of a radio sensor were saved | [One line for each message](#radio-sensors) of the sensors that the user chose. N starts at 1. The operation `radio.sensors` says how they were received and whether it is complete. |
| `sensores-lora-N.jsonl` | If the messages of a LoRa node were saved | [One line for each message](#lora-nodes) of the nodes that the user chose. N starts at 1. The operation `lora.sensors` says how they were received and whether it is complete. |
| `flancos-N.csv` | If the edges of GPIO lines were watched and there was one | [Every edge](#edges), as text. N starts at 1. The operation `gpio.edges` says how many there are and what was lost. |
| `<interface>.log` | If a CAN interface received something | Its frames, in the format of `candump -L` |

The names are in Spanish and do not change with the language of the program. Other files are allowed only if a later version defines them.

## Rules for every value

- **Bytes** are hexadecimal text in lowercase, with two digits for each byte and nothing between them, such as `f427`.
- **Dates** follow RFC 3339, with six decimals and the offset of the place where they were recorded, such as `2026-12-23T09:30:00.123456-03:00`.
- **Units** are at the end of the name: `_mv` is millivolts, `_us` microseconds and `_hz` hertz.
- **A missing field was not recorded.** It is not zero, nor empty, nor "none". An empty text means that the thing was looked at and has no value: `serial = ""` is a bridge without a serial number.

## Identifiers

- `id` of a session: the local date and time when it started, as `20261223-093000`. If it exists, `-02`, `-03` and so on are added.
- `id` of a bridge: its model and its serial number or USB port, such as `mcp2221-0001` or `cp2112-usb1-3`. The Bluetooth radio of the computer is `bluetooth-` and its name in Linux, such as `bluetooth-hci0`. A WiFi interface is `wifi-` and its name, such as `wifi-wlan0`. Network ports and connections are of `network`.
- `id` of a bus: the identifier of its bridge, a slash, and the protocol with a number if there can be several, such as `mcp2221-0001/i2c`.

## `sesion.toml`

[TOML 1.0](https://toml.io/en/v1.0.0). "Since" is the version of the format that added the field.

| Field | Type | Since | Meaning |
|---|---|---|---|
| `format` | integer | 1 | Version of the format of all the files |
| `id` | text | 1 | Identifier of the session |
| `name` | text | 1 | What the user called it when it was opened, or empty |
| `automatic` | boolean | 1 | Whether the program opened it because nobody had |
| `state` | text | 1 | `open`, `closed` or `interrupted` |
| `started` | date | 1 | When it started |
| `ended` | date | 1 | When it ended. Missing while it is open. In an interrupted one, the date of its last record. |
| `time_zone` | text | 1 | IANA name of the time zone, or `unknown` |
| `program_version` | text | 1 | Version of the program that recorded it |
| `api_version` | text | 2 | Version of its D-Bus API, such as `1.0` |
| `client` | text | 2 | Program that opened it. In an automatic one, the first that used it. Missing if nobody has yet. |
| `operations` | integer | 1 | Number of `operation` records |
| `losses` | integer | 1 | Number of `loss` records |
| `writes` | integer | 2 | Number of writes: `operation` records that have `intent`, except the ones that `requests` counts |
| `requests` | integer | 2 | Number of `operation` records of `modbus.read`, `flash.identify`, `flash.dump`, `ble.subscribe`, `lora.open`, `onewire.search` and `onewire.measure`. They only read, but something had to be sent to the circuit or the device. |
| `discarded_bytes` | integer | 1 | Bytes of the incomplete last lines that a crash left. They are not in the files any more. |
| `computer` | table | 2 | Where it was recorded |
| `flags` | table | 2 | State of each flag of the program, by its name: `on`, `off` or `not_compiled` |
| `bridges` | list of tables | 2 | Bridges that were used, in the order of their first use. Missing if there were none. |
| `buses` | list of tables | 2 | Buses that were used, in the same way |
| `notes` | table | 1 | What a user added later |
| `files` | table | 1 | Only in an exported session: the SHA-256 of every other file, in hexadecimal, by its name |

While `state` is `open`, the counters can be behind, and a program that needs them must count the records.

### `computer`

It never has the name of the computer, which is often that of a person.

| Field | Type | Meaning |
|---|---|---|
| `model` | text | Manufacturer and model |
| `kernel` | text | Release of the Linux kernel |
| `architecture` | text | Such as `x86_64` or `aarch64` |

### `bridges`

| Field | Type | Meaning |
|---|---|---|
| `id` | text | Identifier of the bridge |
| `model` | text | Such as `MCP2221` |
| `vendor` | text | USB vendor, with four hexadecimal digits |
| `product` | text | USB product, in the same way |
| `serial` | text | Serial number that the bridge announces, or empty if it has none |

### `buses`

| Field | Type | Meaning |
|---|---|---|
| `id` | text | Identifier of the bus |
| `bridge` | text | Identifier of its bridge |
| `voltage_mv` | integer | Last level that a user declared to write. `12000` is RS-232 and `485` is RS-485, whose wires have no single voltage. |
| `settings` | table | Last settings of the bus |

The settings are a summary. If the records say something else, the records are right.

| Field | Protocol | Meaning |
|---|---|---|
| `clock_hz` | I2C | Clock of the bus, according to the driver |
| `baud` | UART, Modbus | Speed that was asked for |
| `format` | UART, Modbus | Data bits, parity and stop bits, such as `8N1` |
| `bitrate` | CAN | Bits per second |
| `reference` | ADC | Text that says which reference the values in volts use |

### `notes`

| Field | Type | Meaning |
|---|---|---|
| `name` | text | Replaces `name` in lists. The first one is kept. |
| `text` | text | Notes |
| `edited` | date | When they changed for the last time |

## `transacciones.jsonl`

One JSON object in each line. A complete line never changes after it was written. If the file does not end in a line feed, the program stopped while it was writing, and what follows the last line feed must be ignored.

| Field | Type | Meaning |
|---|---|---|
| `seq` | integer | Starts at 1 and grows by 1 in each line. A jump means that the file is damaged. |
| `time` | date | When the line was written. The clock of the computer can be corrected in the middle of a session. |
| `elapsed_us` | integer | Time since the session started, from a clock that never goes back. Use it for intervals. |
| `type` | text | One of the types below |

### Type `intent`

A write that is about to happen. It is on the disk before the bus is touched. It has the fields of a request:

| Field | Type | Meaning |
|---|---|---|
| `client` | text | Program that asked for it, with its process number |
| `bus` | text | Identifier of the bus |
| `bridge` | text | Identifier of the bridge |
| `operation` | text | One of the operations below |
| `address` | integer | Address of the I2C or Modbus device, in decimal |
| `written` | bytes | What was sent, or was going to be sent |
| `voltage_mv` | integer | Level that the user declared, as in `buses` |
| `parameters` | object | What else was asked for |

### Type `operation`

Something that was done. It has the fields of a request and these:

| Field | Type | Meaning |
|---|---|---|
| `intent` | integer | `seq` of its `intent`. Only writes and requests have it. |
| `result` | text | `ok`, `error` or `unknown` |
| `read` | bytes | What was read. Missing if it failed or nothing was read. |
| `details` | object | What else was obtained |
| `error` | object | Why it failed |
| `duration_us` | integer | How long it took |

`ok` means that the kernel confirmed it. `unknown` means that it may have happened or not, after a timeout, a disconnection or a crash. An `intent` without an `operation` that refers to it is also unknown.

| Field of `error` | Type | Meaning |
|---|---|---|
| `code` | text | One of the [codes](../errors.md) of the program |
| `message` | text | Explanation in English |
| `errno` | integer | Error number of Linux, if the kernel gave one |

### Operations

| Operation | `parameters` | `details` |
|---|---|---|
| `i2c.scan` | | `present`, `used_by_kernel`, `untested`, `probed_by_reading`: addresses. `failed`: list of `address`, `errno` and `message`. `notes`: texts. |
| `i2c.chip` | `chip`: name of the chip that the user says that is at `address`, `settings`: table of texts with what the chip cannot say, such as `shunt` | |
| `i2c.read` | `length`: bytes asked for | `method`: how the kernel was asked |
| `i2c.write` | | `method` |
| `i2c.transfer` | `length` | `method` |
| `spi.transfer` | `mode`: from 0 to 3, `clock_hz`: highest one asked for, or 0 for the bridge's own, `cs_high`: whether the chip is selected with a high level, `signals_checked`: whether the user said that the voltage of the signals was measured | `accepted_hz`: clock that the driver accepted, or 0 if it does not say, `effective_clock`: `unmeasured`, or how the real one is known |
| `flash.identify` | `clock_hz`, `signals_checked`: as in `spi.transfer` | `manufacturer`, `name`: empty if they are not known, `capacity`: bytes, or 0 if it is not known, `capacity_source`: `sfdp` if the memory says it, `datasheet`, `user` or `unknown`, `sfdp`: whether the parameters of the memory were `found`, `missing` or `damaged`, `busy`: whether it was erasing or programming |
| `flash.dump` | `clock_hz`, `signals_checked`, `jedec_id`: bytes, `capacity`, `capacity_source`: as in `flash.identify`, `read_command`: number, `once`: whether a second reading was not asked for, `file`: where the copy is | `complete`: whether the file has the whole capacity, `valid_bytes`: size of the file, `sha256`: hash of the file, `comparison`: `identical`, `different` or `not_done`, `first_difference`: address, or `null`, `different_bytes`, `stopped`: whether the user ended it |
| `logic.capture` | `rate_hz`: samples per second, `samples`: how many of each channel were asked for, `channels`: names, `file`: where they are. If it waited for some levels, also `trigger`: list of `channel` and `level`, which is `low` or `high`; `before_percent`: how much was asked from before them; and `wait_s`: the longest wait, in seconds | `complete`: whether the file has all of them, `samples`: how many it has, `sha256`: hash of the file, `stopped`: whether the user ended it, `model`: what the analyzer says that it is, `program`: the one that used it, with its version |
| `radio.spectrum` | `low_hz`, `high_hz`: range, `step_hz`: largest distance between two levels, `gain_db`: gain that was chosen, or `null` if the receiver chose it, and then its levels cannot be compared with those of another capture, `seconds`: how long to measure, `file`: where the levels are | `complete`: whether it lasted what was asked for and the file has every sweep that arrived, `stopped`: whether the user ended it, `sweeps`: how many the file has, `cut`: how many were discarded because a part was missing, `not_stored`: how many the disk had no time for, `sha256`: hash of the file, `tuner`: what the receiver says that it has, `range_checked`: whether it is known what that tuner reaches, `program`: the one that measured, `program_sha256`: its hash, since it does not say its version, `floor_db`: median of the highest level of each frequency, `peaks`: list, from the strongest, of the frequencies that were 6 dB or more over it, up to 10. Each one has `hz`, `level_db`: its highest level, and `doubtful`: whether the receiver itself can have produced it. The first sweep does not count for `floor_db` nor `peaks`. |
| `radio.sensors` | `frequency_hz`: center of what was heard, `gain_db`: gain that was chosen, or `null` if the receiver chose it, `seconds`: how long to listen, `chosen`: list of the sensors that were saved from the start, each with `model`, `id` and `channel`, which are `null` if it sends none, `file`: where their messages are | `complete`: whether it lasted what was asked for and the file has every message of the chosen sensors, `stopped`: whether the user ended it, `saved`: how many messages the file has, `not_chosen`: how many were of sensors that nobody chose, `others`: how many were of something that is not a sensor, such as a remote control, `not_understood`: how many were discarded because they were cut or not valid, `not_stored`: how many the disk had no time for, `sha256`: hash of the file, `tuner`, `range_checked`, `program` and `program_sha256`: as in `radio.spectrum`, `sensors`: list of the ones in the file, each with `model`, `id`, `channel`, `messages`: how many, `unverified`: how many of them have no check of their content, and `values`: list with `name`, `unit`, `first`, `last`, `lowest` and `highest`. **Nothing says which other sensors were near.** |
| `radio.choose` | `model`, `id`, `channel`: a sensor, `saved`: whether its messages are saved from then on | |
| `lora.open` | `baud`, `format`: of the serial port of the board | `board`: what the board said: `node`: its identifier, `firmware`, `role`, `region`: empty if it has none, `preset`: empty if the next three were chosen by hand, `bandwidth_khz`, `spread_factor`, `coding_rate`, `slot` and `frequency_mhz`, which are 0 if it did not say them, and `transmission`: `on`, `off` or `unknown`. **With `on`, the board transmits by itself.** Its state was asked for, and nothing else. |
| `lora.sensors` | `seconds`: how long to listen, `chosen`: list of the identifiers of the nodes that were saved from the start, `file`: where their messages are | `complete`: whether it lasted what was asked for and the file has every message of the chosen nodes that the board gave, `stopped`: whether the user ended it, `saved`: how many messages the file has, `not_chosen`: how many were telemetry of nodes that nobody chose, `others`: how many were of something else, such as texts between people, `damaged`: how many were discarded because they were not whole, `not_stored`: how many the disk had no time for, `sha256`: hash of the file, `board`: as in `lora.open`, at the end, `nodes`: list of the ones in the file, each with `node`, `name` or `null`, `messages`: how many, `repeated`: how many of them other nodes repeated, and `values`: as in `radio.sensors`. **Nothing says which other nodes were near.** |
| `lora.choose` | `node`: its identifier, `saved`: whether its messages are saved from then on | |
| `gpio.lines` | | |
| `gpio.get` | `line`: number | `line`, `high`: whether its level is high |
| `gpio.set` | `line`, `high` | `line`, `high`: the level that was set |
| `gpio.release` | | `inputs`: lines that are inputs again, and `low`: the ones that can only be outputs, if there were any |
| `gpio.watch` | `lines`: numbers, `edge`: `rising`, `falling` or `both` | |
| `gpio.edges` | `lines`, `edge`: as in `gpio.watch`, `file`: where they are | `lines`: list with `line`, `rising` and `falling`: how many arrived, and `lost`: how many the kernel threw away, `bridge_lost`: how many times the bridge lost some, `not_stored`: how many the disk had no time for, `last_unknown`: always `true`, since the bridge may have lost the last ones without saying so, `sha256`: hash of the file |
| `adc.channels` | | `channels`: list of the numbers of the channels that the bridge has |
| `adc.read` | `channel`: number | `channel`, `raw`, `min_raw` and `max_raw`: the lowest and highest values that the converter can give, and 0 if there is no `min_raw`, `scale_known`, `scale_mv`: millivolts of each step, `millivolts`, `reference`, `saturated`: whether it is at the end of its range, `notes`: texts. Without `scale_known`, `scale_mv` and `millivolts` mean nothing. |
| `loop.declare` | `channel`, or `input` of the chip at `address`. `settings`: table of texts with `resistor_ohm`, and maybe `tolerance_percent`, `at_4_ma`, `at_20_ma`, `unit` and `name`. `corrects`: whether it replaces the previous one of its input. | |
| `onewire.describe` | | `on`: whether the bus is on, `problem`: why it cannot be used, or empty |
| `onewire.search` | | `devices`: list with `number`, as Linux writes it, `family`: number of the kind of device, `valid`: whether the CRC of its number is right, and `model`: empty if it is not a known one. Without any, no response was observed. |
| `onewire.measure` | `number`: the one of the thermometer | `celsius`: temperature, `resolution_bits`: from 9 to 12, `may_be_initial`: whether it is exactly 85 °C, which is also what the thermometer has before its first measurement |
| `pwm.describe` | | `channels`: list of `channel`, `pin`, `shares_period_with`: channels that always have the same period, `on`: whether this program has a signal in it, `period_ns` and `pulse_ns`: that signal, in nanoseconds, as its driver announces it |
| `pwm.round` | `channel`, `period_ns`, `pulse_ns`: the signal that was asked for | `channel`, `period_ns`, `pulse_ns`: the one that the bridge would make. The pin does not change. |
| `pwm.set` | `channel`, `period_ns`, `pulse_ns`: as in `pwm.round`, `real_period_ns` and `real_pulse_ns`: what the user saw before it was sent | `channel`, `period_ns`, `pulse_ns`: the signal that the driver announces. **Nobody measured it.** It ends with a `pwm.release`, with the bus or with the program. |
| `pwm.release` | `channel`: missing if all of them were released with the bus | `channels`: list of the ones whose signal stopped |
| `ir.describe` | | `receives`, `sends`, `sets_carrier`: whether it can send with another frequency than 38 kHz |
| `ir.record` | `seconds`: most time to wait | `times_us`: microseconds of light and of darkness in turn, `carrier_hz`: frequency of the light, or 0 if it was not measured, `complete`: whether all of it arrived, `reason`: why not, or empty |
| `ir.send` | `carrier_hz` | |
| `uart.detect` | `baud`, `format` | `framing_errors`: how many the driver counted, or `null` if it does not count them or that is not known |
| `uart.monitor` | `baud`, `format` | `baud`: the one that the driver applied. `reception_errors`: `available` or `unavailable`. `dtr_rts`: `inactive` or `unavailable`. |
| `uart.send` | | |
| `uart.stop` | | `reason`, `received_bytes` |
| `can.monitor` | `bitrate` | `bitrate`, `mode`: always `listen-only`, `time_source`: `adapter` or `system`, `file`: where the frames are |
| `can.stop` | | `reason`, `frames`, `errors`, `lost` |
| `modbus.monitor` | `baud`, `format` | As in `uart.monitor`: `baud`, `reception_errors`, `dtr_rts` |
| `modbus.open` | `baud`, `format` | The same: `baud`, `reception_errors`, `dtr_rts` |
| `modbus.connect` | `transport`: `tcp`, `address`: address and port of the device. The `address` of the record is the unit that the user confirmed. | |
| `modbus.read` | `function`: from 1 to 4, `start`: first register or bit, `count`, and over the network `transport`: `tcp`. Without `transport`, it was on a serial line. | Only over the network, `discarded`: how many messages for another question arrived meanwhile |
| `modbus.stop` | | `reason`, `received_bytes` |
| `udp.listen`, `tcp.listen` | `address`: with the port that was asked for, where 0 lets the system choose | `local`: address and port, `exposed`: list of addresses where it can be reached |
| `tcp.connect` | `address`: of the device, with its port | `local`: address and port of this computer, `exposed`: empty |
| `tcp.opened`, `tcp.closed` | `address`, `from`: the other end | A `tcp.closed` with an `error` was not a normal end |
| `net.send` | `to`: destination of the datagram, or empty in a connection | `sent`: bytes that the system took, which does not mean that they arrived |
| `net.close` | `address` | `reason`, `received_bytes` |
| `wifi.scan` | | `networks`: list of access points, `fresh`: whether there was a new scan, and `note`: why not, or empty. Each one has `name`: empty if it is hidden, `ssid`: its bytes, `bssid`, `frequency_mhz`, `channel`: 0 if it is not a known one, `band`, `security`, `strength_percent`: a quality without a unit, `age_s`: seconds since it was heard, which mean nothing without `age_known`, `signal_dbm` and `signal_age_ms`: what the driver measured and how long ago, which mean nothing without `signal_known`, and `connected` |
| `wifi.signal` | `bssid`: empty for the connected one | `network`: the same fields |
| `ble.scan` | | `devices`: list of what was heard, with `address`, `address_type`: `public` or `random`, `name`: empty if it is not known, `rssi_dbm`: last signal, which means nothing without `rssi_known`, `services`: UUIDs, `last_seen`: date, or empty if this scan did not hear it, and `connected` |
| `ble.connect` | `device`: address, `address_type` | `services`: list of `handle`, `uuid`, `name` and `characteristics`, which have `handle`, `uuid`, `name` and `operations`: what the device permits |
| `ble.read` | `device`, `handle`: number of the characteristic in the device, `uuid` | |
| `ble.subscribe` | `device`, `handle`, `uuid` | |
| `ble.stop` | `device`, `handle`, `uuid` | `reason`, `notifications`: how many arrived |
| `ble.capture` | `device`: address, `seconds`: most time that was asked for, `file`: where the packets are | `packets`: how many the file has, with the state of the radio, `others`: how many were left out because they are of other devices or nobody can tell, `keys`: how many because they can carry keys, `lost`: how many the computer discarded, `sha256`: hash of the file, `was_connected`: whether the device was already connected, and then the packets of that connection are among `others`, `end`: `stopped` by the user, `time`, `size` or `failed` |
| `ble.disconnect` | `device` | `closed`: whether the connection was ended. If not, another program had made it. |

The `written` of `i2c.read` is the register that was asked for, and it is not a write. The `written` of `onewire.measure` is two messages of ten bytes, the second one after the measurement, and there is a reset of the bus before each one. The one of `onewire.search` is only the command: it is sent several times for each device, after a reset, and what follows it depends on the answers. `i2c.chip` sends nothing: it says how to understand the reads that follow at that address, and nobody checked it. `loop.declare` sends nothing either: it says that the voltages of that input are the ones over the resistor of a loop of 4 to 20 mA. **With `corrects`, it is also for the voltages that were read since the last one without it,** and the voltages themselves never change. `read` of `spi.transfer` is what arrived while `written` was sent, byte by byte, and it does not prove that a chip answered. If `samples` of the result of `logic.capture`, `packets` of `ble.capture`, `sweeps` of `radio.spectrum`, or `saved` of `radio.sensors` or `lora.sensors`, is 0 there is no file. If `sha256` of `gpio.edges` is empty there is no file either. `read` of `flash.identify` is the JEDEC ID. `ble.subscribe` writes the descriptor of the device that starts its notifications, and nothing else. **A copy with `comparison` `different` is unreliable. One without `complete`, or whose intent has no result with `details`, is partial.** `read` of `modbus.read` is the whole answer, with its address and CRC on a serial line, or with its header over the network. There, `address` is the unit. `written` of `ir.send` has the microseconds of light and of darkness in turn, each one as 4 bytes with the lowest first.

### Type `data`

Bytes that arrived without asking for them.

| Field | Type | Meaning |
|---|---|---|
| `bus` | text | Identifier of the bus |
| `from` | text | Who sent them, if it is known. In BLE, the address of the device, a slash and the `handle` of the characteristic with four hexadecimal digits. Then the record is one complete message. In a network port, the address and port of the other end: in UDP the record is one datagram, and in TCP it is not a message. |
| `received` | date | When they arrived, which is before `time` |
| `read` | bytes | The bytes |

Without `from`, limits between bytes are only those of the driver: one record is not one message.

### Type `reception_errors`

Totals since the port was opened. Some bytes before this line are wrong, and it is not known which.

| Field | Type | Meaning |
|---|---|---|
| `bus` | text | Identifier of the bus |
| `framing` | integer | Bytes without a correct stop bit |
| `parity` | integer | Bytes with a wrong parity |
| `breaks` | integer | Times that the line was held low |
| `overrun` | integer | Times that the hardware lost bytes |

### Type `loss`

Something that should be in the session and is not.

| Field | Type | Meaning |
|---|---|---|
| `source` | text | Bridge, bus or file. Missing if it is the whole session. |
| `reason` | text | One of the reasons below |
| `amount` | integer or `null` | Bytes, CAN frames, UDP messages, Bluetooth packets or edges that are missing. `null` if it cannot be known. |

| Reason | Meaning |
|---|---|
| `bridge_disconnected` | The bridge was unplugged |
| `output_state_unknown` | A GPIO or PWM bus was unplugged while in use, and it is not known how its outputs were left |
| `overrun` | The computer did not read a port in time |
| `kernel_queue_full` | UDP messages or edges of GPIO lines arrived faster than the program read them, and the kernel threw them away |
| `bridge_queue_full` | The bridge had no room for some edges of its GPIO lines. `amount` is always `null`, since it does not say how many. |
| `adapter_overrun` | The adapter received more than it could deliver |
| `disk_too_slow` | The records did not reach the disk in time |
| `capture_cut` | The program stopped suddenly during a capture. The file in `source` has only the samples, packets, sweeps, messages or edges that reached the disk, and there is no `logic.capture`, `ble.capture`, `radio.spectrum`, `radio.sensors`, `lora.sensors` or `gpio.edges` for it. |
| `traffic_overrun` | Bluetooth packets were not read in time, or did not fit in the file in `source` |
| `daemon_stopped` | The program stopped suddenly. It is the last record of an interrupted session. |

### Type `overcurrent`

Since version 2. The Linux kernel reported overcurrent in a USB port, which can explain a failure or a disconnection near it.

| Field | Type | Meaning |
|---|---|---|
| `port` | text | The port, with the name that a device in it has, such as `1-2` |
| `events` | integer | How many times since the last record |
| `bridges` | list of texts | Bridges in the same hub. Any of them may be affected. It is not known which one caused it, if any did. |

## `escrituras.log`

It repeats, for people, each `operation` that has `intent`. The line has the `time`, `#` with the number of the intent, `client="…"`, the bus and the operation. Then, if they exist: `address=0x76`, `data=f427`, and `voltage=3.3V`, `level=RS-232` or `level=RS-485`. It ends with `result=` and, for an error, its code and `errno=`. If it does not agree with `transacciones.jsonl`, the second is right.

## CAN logs

Each line is `(1766492994.123456) can0 18FEEE00#7D7D7D7D7D7D7D7D`: seconds since 1970, interface, and identifier and data in hexadecimal. A standard identifier has three digits, and an extended one eight. `#R` and an optional length is a remote frame.

## Spectrum

The first line of `espectro-N.csv` has the names of the columns. A receiver measures a wide range in several parts, so a sweep over all of it has one line for each part, in the order of their frequencies.

```
sweep,part,parts,time,low_hz,step_hz,samples,levels_db
1,1,1,2026-12-26T10:00:00.000000-03:00,433000000,7812.5,16,-20.10 -19.80 -5.00
```

| Column | Meaning |
|---|---|
| `sweep` | Number of the sweep, from 1. In the first one the receiver was still settling: do not use its levels to compare. |
| `part`, `parts` | Which part it is, from 1, and how many the sweep has |
| `time` | When the sweep arrived. Each part was measured some time before. |
| `low_hz` | Frequency of the first level |
| `step_hz` | Distance between two levels. It can have decimals. |
| `samples` | How many measurements each level is the average of |
| `levels_db` | The levels, separated by spaces |

- The frequency of the level `i` of a part, from 0, is `low_hz` + `i` × `step_hz`.
- **The levels are relative decibels that nothing calibrated. They are not dBm.** Only those of captures with the same receiver, antenna and gain can be compared.
- With `n` levels in a part, the receiver itself can have produced the ones from `n`/2 − 1 to `n`/2 + 1, with `n`/2 rounded down.
- A receiver does not listen to every part all the time, so a short signal can be missing.
- A sweep always has all its parts. After a sudden stop, what follows the last whole one was deleted.

## Radio sensors

Each line of `sensores-radio-N.jsonl` is a JSON object with a message that a chosen sensor sent.

```jsonl
{"time":"2026-12-26T10:00:03.000000-03:00","model":"Nexus-TH","id":"92","channel":"1","values":[{"name":"temperature","value":21.2,"unit":"°C"},{"name":"humidity","value":40.0,"unit":"%"}],"battery":1.0,"check":null,"level_db":-3.5}
```

| Field | Type | Meaning |
|---|---|---|
| `time` | text | When it arrived |
| `model` | text | What the program that received it calls this sensor |
| `id` | text or `null` | The identifier that the sensor sends |
| `channel` | text or `null` | The channel that it sends |
| `values` | list | What it measured: `name`, `value`: number, and `unit` |
| `battery` | number or `null` | From 0, empty, to 1. Most sensors only send whether it is good (1) or low (0). `null` if it sends nothing. |
| `check` | text or `null` | The check of the content that the message passed: `CRC`, `CHECKSUM`, `PARITY` or another one. **`null` means that nothing proves that its values arrived well.** |
| `level_db` | number or `null` | How strong it arrived, in relative decibels that nothing calibrated |

- The identifier does not prove which sensor it is. Another one can have the same, and in many models it changes with the battery.
- A sensor that is not there was not heard, or was not chosen. It does not mean that it is off.

## LoRa nodes

Each line of `sensores-lora-N.jsonl` is a JSON object with what a chosen node measured, as a board with the Meshtastic firmware gave it.

```jsonl
{"time":"2026-12-30T10:00:03.000000-03:00","board_time":"2026-12-30T10:00:02-03:00","node":"!a1b2c3d4","name":"Roof","values":[{"name":"temperature","value":21.2,"unit":"°C"}],"level_dbm":-97,"over_noise_db":6.25,"hops":0,"through_internet":false}
```

| Field | Type | Meaning |
|---|---|---|
| `time` | text | When it reached the computer |
| `board_time` | text or `null` | When the board received it, by its own clock, which can be wrong. `null` if it has none. **A board can keep messages and give them later,** so it can be long before `time`. |
| `node` | text | Identifier of the node: `!` and 8 hexadecimal digits |
| `name` | text or `null` | The name that the node gives itself |
| `values` | list | What it measured: `name`, `value`: number, and `unit` |
| `level_dbm` | integer or `null` | Level of the last hop, as the board says it. `null` if it did not say it, for example because the board itself measured it. |
| `over_noise_db` | number or `null` | The same, over the noise |
| `hops` | integer or `null` | How many nodes repeated it. **If it is not 0, the levels are those of the last one of them,** and not of the node. `null` if it is not known. |
| `through_internet` | boolean | Whether some part of its way was the Internet and not the radio |

- Neither the identifier nor the name proves which node it is.
- A node that is not there was not heard, or was not chosen. It does not mean that it is off.

## Edges

The first line of `flancos-N.csv` has the names of the columns. Each one of the others is an edge, or something that was lost at that point.

```
time,line,event,lost
2026-12-28T10:00:03.000000-03:00,7,rising,0
2026-12-28T10:00:03.000100-03:00,7,falling,20
2026-12-28T10:00:03.000200-03:00,,bridge_lost,1
```

| Column | Meaning |
|---|---|
| `time` | **When it reached the computer,** which is not when it happened. Several edges can arrive together. |
| `line` | Number of the line. Empty if the event is not of only one. |
| `event` | `rising`: it went from low to high, `falling`: from high to low, `bridge_lost`: the bridge had no room for some, or `not_stored`: the disk had no time for some |
| `lost` | For an edge, how many of the same line the kernel threw away before it. For `bridge_lost`, how many times it happened since the last time that the program looked: **how many edges and of which line is not known.** For `not_stored`, how many edges. |

- The order of the edges is right, also between lines.
- **Do not calculate a frequency or the length of a pulse with the times.**
- A bridge says that it lost some only with the next edge that arrives. The last ones can be missing without notice, and `last_unknown` says so.
- After a sudden stop, what follows the last whole line was deleted.

## Exported session

One [tar](https://pubs.opengroup.org/onlinepubs/9799919799/utilities/pax.html) archive compressed with [Zstandard](https://www.rfc-editor.org/rfc/rfc8878), called `interpres-<id>.tar.zst`. It has the files of the session under one directory with its `id`, and nothing else: no links and no other directories. Its `sesion.toml` has the table `files`.

The hashes show that nothing was damaged. They do not show who made it.

## Data that can identify somebody

`serial`, `name`, `notes` and `client`, the addresses and names of the Bluetooth devices and WiFi networks nearby, the identifiers of radio sensors, the identifiers and names of LoRa nodes, and everything that was read or written, which can be passwords, firmware or positions. Check a session before you publish it.

## Example

`sesion.toml`:

```toml
format = 2
id = "20261223-093000"
name = "Pump of client A"
automatic = false
state = "closed"
started = "2026-12-23T09:30:00.123456-03:00"
ended = "2026-12-23T10:02:41.000417-03:00"
time_zone = "America/Argentina/Buenos_Aires"
program_version = "0.1.0"
api_version = "1.0"
client = "interpres-cli (PID 4021)"
operations = 2
losses = 1
writes = 1
requests = 0
discarded_bytes = 0

[computer]
model = "Example Laptop 1"
kernel = "6.18.68-1-lts"
architecture = "x86_64"

[flags]
can_listen = "off"
usb_bridges = "on"

[[bridges]]
id = "mcp2221-0001"
model = "MCP2221"
vendor = "04d8"
product = "00dd"
serial = "0001"

[[buses]]
id = "mcp2221-0001/i2c"
bridge = "mcp2221-0001"
voltage_mv = 3300

[buses.settings]
clock_hz = 400000
```

What a user adds later goes at the end:

```toml

[notes]
name = "Pump 2"
text = "New cable"
edited = "2026-12-24T08:00:00.000000-03:00"
```

`transacciones.jsonl`:

```json
{"seq":1,"time":"2026-12-23T09:30:01.000210-03:00","elapsed_us":876754,"type":"operation","client":"interpres-cli (PID 4021)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.read","address":118,"written":"d0","result":"ok","read":"60","duration_us":1840}
{"seq":2,"time":"2026-12-23T09:30:09.114002-03:00","elapsed_us":8990546,"type":"intent","client":"interpres-cli (PID 4030)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.write","address":118,"written":"f427","voltage_mv":3300}
{"seq":3,"time":"2026-12-23T09:30:09.116388-03:00","elapsed_us":8992932,"type":"operation","intent":2,"client":"interpres-cli (PID 4030)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.write","address":118,"written":"f427","voltage_mv":3300,"result":"error","error":{"code":"no_response","message":"No response observed (No such device or address (os error 6))","errno":6},"duration_us":1902}
{"seq":4,"time":"2026-12-23T09:31:00.500000-03:00","elapsed_us":60376544,"type":"loss","source":"mcp2221-0001","reason":"bridge_disconnected","amount":null}
```

`escrituras.log`:

```text
2026-12-23T09:30:09.116388-03:00 #2 client="interpres-cli (PID 4030)" mcp2221-0001/i2c i2c.write address=0x76 data=f427 voltage=3.3V result=error no_response errno=6
```

## Versions

- A reader must refuse a `format` that is greater than the ones it knows, and say which one it is.
- A program that opens a session of an older format must not change it to the new one, and must say that the new fields were not recorded.
- **Version 1** did not have the fields that say "2" in the column "Since", nor `computer`, `bridges` and `buses`, nor the type `overcurrent`.
- **Version 2** only adds them. Nothing else changed.
