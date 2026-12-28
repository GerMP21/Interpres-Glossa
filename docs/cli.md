<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Command line

The program is provisionally called `interpres-cli`. It never opens hardware itself: every command goes through the daemon.

| Command | Result |
|---|---|
| `interpres-cli status` | Whether the daemon is running and compatible |
| `interpres-cli capabilities` | Versions, buses and feature flags |
| `interpres-cli bridges` | Connected [bridges](bridges.md) with their buses and limits |
| `interpres-cli watch` | Bridges as they are connected and disconnected, and [USB power](bridges.md#usb-power) problems, until interrupted |
| `interpres-cli i2c scan BUS` | Looks for [I2C](protocols/i2c.md) devices |
| `interpres-cli i2c read BUS ADDRESS` | Reads from an I2C device |
| `interpres-cli i2c write BUS ADDRESS BYTES` | Writes to an I2C device, after a [confirmation](security.md) |
| `interpres-cli i2c profile BUS ADDRESS CHIP` | Shows the values of a [known chip](chip-profiles.md). `--set shunt=0.1` says what the chip cannot |
| `interpres-cli flash identify BUS --voltage V` | Says which [flash memory](protocols/spi.md#copy-a-flash-memory) answers, after a [confirmation](security.md) |
| `interpres-cli flash dump BUS --voltage V` | Copies it to the session and reads it again to compare. It cannot erase or program. |
| `interpres-cli spi transfer BUS BYTES --read N` | Transfers bytes with an [SPI](protocols/spi.md) chip, after a [confirmation](security.md) |
| `interpres-cli logic show BUS` | Shows the channels and rates of a [logic analyzer](protocols/logic-analyzer.md) |
| `interpres-cli logic capture BUS --voltage V --rate N --time T` | Captures signals to the session, in a `.sr` file |
| `interpres-cli logic decode FILE PROTOCOL` | Decodes I2C, SPI or UART in a `.sr` file. With `--session ID`, in one of a session. |
| `interpres-cli radio show BUS` | Shows the tuner of a [radio receiver](protocols/radio.md), the frequencies that it reaches and its gains |
| `interpres-cli radio spectrum BUS --from F --to F` | Measures the levels of a range to the session, and shows what stood out |
| `interpres-cli radio sensors BUS --save MODEL/ID` | Shows what [radio sensors](protocols/radio.md#sensors) send, and saves only the named ones |
| `interpres-cli interactive [BUS]` | Works line by line with a [short syntax](cli-syntax.md) |
| `interpres-cli gpio list BUS` | Describes the [GPIO](protocols/gpio.md) lines |
| `interpres-cli gpio get BUS LINE` | Reads a line |
| `interpres-cli gpio set BUS LINE high\|low` | Makes a line an output until the command ends |
| `interpres-cli gpio watch BUS LINE --every MS` | Reads a line periodically and shows its changes |
| `interpres-cli adc read BUS CHANNEL` | Measures a [voltage](protocols/adc.md) |
| `interpres-cli pwm show BUS` | Lists the [PWM](protocols/pwm.md) channels |
| `interpres-cli pwm round BUS CHANNEL --period TIME --pulse TIME` | Says which signal the bridge would make, and does not make it |
| `interpres-cli pwm set BUS CHANNEL --period TIME --pulse TIME` | Makes it until the command ends |
| `interpres-cli onewire search BUS` | Looks for [1-Wire](protocols/one-wire.md) devices |
| `interpres-cli onewire read BUS NUMBER` | Measures with a DS18B20 |
| `interpres-cli loop read BUS INPUT --resistor OHMS` | Measures a [sensor of 4 to 20 mA](protocols/current-loop.md). `loop correct` changes the resistor of what was already measured |
| `interpres-cli ir show BUS` | Says whether an [infrared](protocols/infrared.md) device receives, sends or both |
| `interpres-cli ir record BUS FILE` | Saves the code of one button |
| `interpres-cli ir send BUS FILE` | Sends a saved code once, after a [confirmation](security.md) |
| `interpres-cli uart detect BUS` | Looks for the speed of a [serial port](protocols/uart.md) by listening |
| `interpres-cli uart monitor BUS --baud N` | Shows what a serial port receives |
| `interpres-cli uart send BUS DATA --baud N` | Sends something, after a [confirmation](security.md) |
| `interpres-cli ble scan` | Looks for [Bluetooth Low Energy](protocols/ble.md) devices |
| `interpres-cli ble inspect ADDRESS` | Lists what a device offers |
| `interpres-cli ble read ADDRESS UUID` | Reads a characteristic |
| `interpres-cli ble watch ADDRESS UUID` | Shows its notifications, which **subscribes to the device** |
| `interpres-cli ble capture ADDRESS` | [Records its Bluetooth traffic](protocols/ble.md#record-the-traffic-of-a-device) to the session |
| `interpres-cli wifi status` | Shows the [WiFi](protocols/wifi.md) connection |
| `interpres-cli wifi scan` | Shows the networks nearby, without changing the connection |
| `interpres-cli wifi watch [BSSID]` | Follows a signal |
| `interpres-cli net udp listen PORT` | Shows the [UDP](protocols/network.md) datagrams that arrive |
| `interpres-cli net udp send ADDRESS:PORT DATA` | Sends a datagram, after a [confirmation](security.md), and shows the answers |
| `interpres-cli net tcp listen PORT` | Accepts [TCP](protocols/network.md) connections and shows what arrives |
| `interpres-cli net tcp connect ADDRESS:PORT` | Connects to a device and shows what arrives |
| `interpres-cli net tcp send ADDRESS:PORT DATA` | The same, and sends something once, after a [confirmation](security.md) |
| `interpres-cli can monitor BUS --bitrate N` | Shows the frames of a [CAN](protocols/can.md) bus, without sending |
| `interpres-cli can stats BUS --bitrate N` | Shows the activity of each identifier |
| `interpres-cli j1939 monitor BUS` | Shows the parameters and faults of [J1939](protocols/j1939.md) devices |
| `interpres-cli j1939 table` | Lists the known J1939 parameters and their documents |
| `interpres-cli remote share --on INTERFACE` | Lets another computer [look at this one](remote-access.md), until Ctrl+C |
| `interpres-cli remote look`, `follow BUS`, `records` | Look at another computer, with its code |
| `interpres-cli isobus nodes BUS` | Shows who is heard on an [ISOBUS](protocols/j1939.md#who-is-on-the-isobus) network |
| `interpres-cli modbus sniff BUS --baud N` | Shows the traffic of a [Modbus RTU](protocols/modbus.md) network, without sending |
| `interpres-cli modbus read BUS TABLE START [COUNT] --baud N --device N` | Reads from a [Modbus RTU](protocols/modbus.md#read) device, which **sends requests** |
| `interpres-cli modbus tcp read ADDRESS TABLE START [COUNT]` | Reads from a [device of the network](protocols/modbus.md#read-over-the-network), which **sends requests** |
| `interpres-cli session open NAME` | Starts a [session](sessions.md) with a name |
| `interpres-cli session close` | Closes the current session |
| `interpres-cli session list` | Sessions from the newest |
| `interpres-cli session show [ID]` | With what computer, bridges, buses and flags a session was recorded |
| `interpres-cli session export [ID]` | Saves a session in [one file](sessions.md#export-a-session) |
| `interpres-cli session verify FILE` | Checks that an exported file did not change |
| `interpres-cli session report ID or FILE` | Writes a [report for a client](sessions.md#report-for-a-client) |
| `interpres-cli script check FILE` | Checks a [script](scripts.md) without a connection |
| `interpres-cli script run FILE` | Runs a script, and lists its writes before it asks |

Results go to standard output and messages to standard error.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Unexpected failure |
| 2 | Invalid command, argument or request |
| 3 | The daemon is stopped, unreachable or incompatible |
| 4 | Permission denied |
| 5 | The bus or the device failed |

## JSON

With `--json`, standard output holds a single JSON object. `watch` and `interactive` write one object per line instead. `schema` is the version of this format.

```json
{"schema":1,"result":{"running":true,"api_version":{"major":1,"minor":0},"program_version":"0.1.0-dev"}}
```

A failure has `error` instead of `result`. `bus` is `null` when no bus is involved, and `errno` is `null` unless the kernel failed. The codes are listed in [Errors](errors.md), plus `usage` for an invalid command.

```json
{"schema":1,"error":{"code":"usage","bus":null,"message":"error: unrecognized subcommand 'explode'","action":"Run it with `--help` to see the valid commands.","errno":null}}
```
