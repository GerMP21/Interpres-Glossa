<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Bench

Tests with real hardware. They need the packages installed and the daemon running, and they are the only ones that prove that a bridge works.

| Script | What it checks |
|---|---|
| `m0 BRIDGE` | I2C, GPIO, ADC and unplugging, for one bridge |
| `send-modbus PORT` | Nothing: it plays Modbus traffic with known results, for M1. **It sends.** |
| `check-internal-buses` | That the `interpres` user cannot reach the internal I2C, SPI and GPIO nodes, on the PC and on the phone (PRU-23). It opens nothing. |

## Parts for M0

- MCP2221A and CP2112 boards, both with 3.3 V lines
- BME280 module that works at 3.3 V
- Two 4.7 kΩ resistors, if the module has no pull-ups
- LED with a 1 kΩ resistor, or a relay module with a transistor or optocoupler input
- 10 kΩ potentiometer, for the ADC
- Multimeter and thermometer

## Connections

Make them **with the USB cable disconnected**, and check each one with the multimeter before connecting it.

### BME280

| BME280 | Bridge |
|---|---|
| VCC | 3.3 V |
| GND | GND |
| SCL | SCL, with 4.7 kΩ to 3.3 V if the module has no pull-up |
| SDA | SDA, with 4.7 kΩ to 3.3 V if the module has no pull-up |

- Some boards have a jumper that chooses 5 V. **Measure the supply first: 5 V destroys a bare BME280.**
- Address 0x76 or 0x77 depends on its SDO pin. For 0x77, use `BME280_ADDRESS=0x77 tests/bench/m0 ...`.

### LED or relay

```text
line 0 --[ 1 kOhm ]--|>|-- GND             LED

line 0 --+-- IN of the relay module        relay
         |
      [ 10 kOhm ]
         |
        GND
```

**Never connect a relay coil to the bridge.** A module has the transistor, the diode and its own supply. Switch nothing dangerous: this test only needs to hear the relay.

Line 0 is GP0 on the MCP2221 and GPIO.0 on the CP2112. It must be configured as GPIO.

### ADC, only MCP2221

Connect the ends of the potentiometer to 3.3 V and GND, and its middle to the first pin that is configured as analog. Set it to about half. The ADC must be configured to use the supply as its reference. Otherwise, the comparison fails.

## Run it

```bash
interpres-cli session open "M0 bench"
interpres-cli bridges                      # shows the name of the bridge
tests/bench/m0 mcp2221-0001
tests/bench/m0 cp2112-usb1-3
interpres-cli session close
```

The script asks for each connection and measurement, compares the results and ends with code 1 if something failed. To repeat a part, add its name: `tests/bench/m0 mcp2221-0001 adc`.

Each run writes a new file in `tests/bench/results/`, with the date, the kernel, the versions and everything that the program showed. **Keep the failed ones too.** If a bridge fails, repeat with another unit of the same model before blaming the software: there are many counterfeits.

The accepted differences, 3 °C and 0.2 V, only detect gross mistakes. They say nothing about accuracy, which stays `unmeasured` until `pc-903`.

## M1: serial, CAN and Modbus

**Never do this on real machinery.** The bench needs devices that send, which Interpres does not do. Use another computer for them, or adapters that Interpres does not manage.

### Parts

- USB-CAN adapter to test, with an accessible TX line between its controller and its transceiver
- Another CAN adapter that can send, and a second node that acknowledges
- Two USB to RS-485 adapters with isolation
- Logic analyzer, used with PulseView
- Two 120 Ω resistors for each bus

### Before connecting

1. With everything off, measure between CAN H and CAN L: **60 Ω**, which are both terminations in parallel. 120 Ω means that one is missing, and 40 Ω that there is one too many. RS-485 is the same between A and B.
2. Check that no supply is above the maximum of the adapters.
3. Connect the analyzer to the TX line of the adapter to test, and its GND. The bus alone does not show which node sent something.

### PRU-20: nothing is sent

1. **Positive control.** On the other computer, use the adapter to test in normal mode, without Interpres, and send frames from the other node. The analyzer must see the pulses of the acknowledgment on TX. Without this, silence proves nothing: it could be a loose wire.
2. Connect the adapter to Interpres and run `interpres-cli can monitor BUS --bitrate 250000 --seconds 600` with traffic. TX must not have a single edge in ten minutes.

If it has one, the adapter is not accepted and the release is blocked. There are no exceptions.

### Known traffic

`../data/machine.log` has ten seconds of an invented tractor whose engine overheats. On the computer that sends, with [can-utils](https://github.com/linux-can/can-utils):

```bash
canplayer -I tests/data/machine.log can0=can0
```

| Command of Interpres | Must show |
|---|---|
| `j1939 monitor BUS --changes` | `../data/machine-j1939.txt` |
| `isobus nodes BUS --seconds 15` | `../data/machine-isobus.txt` |
| `modbus sniff BUS --baud 9600`, while the other adapter runs `send-modbus` | `../data/network-modbus.txt` |

The times are different, and so are the notes about lost frames. The tests of the project also check these files, with simulated buses.

### CU-07 and PRU-21: Modbus reading

Reading sends, so use only the isolated bench. On the other computer, a simulator of a Modbus device answers through its adapter.

1. `interpres-cli modbus read BUS holding 0 2 --baud 9600 --device 1 --voltage rs485` must show the values of the simulator, after 10 seconds and your password.
2. Run `send-modbus` in a loop while Interpres listens for those 10 seconds. The reading must be refused with `busy`, and the analyzer must not see anything on the TX of its adapter.
3. Read a map of many registers and start `send-modbus` meanwhile. The reading must stop with `busy`.
4. Ask the daemon for function 6. It must answer `unsupported`, and nothing may appear on TX. [The API guide](../../docs/api.md) says how to write the PATH of the bus:

```bash
busctl call eco.interpres PATH eco.interpres.Modbus Read "(yyqqu)" 1 6 0 1 1000
```

## M3: SPI and logic analyzer

Tick the tasks of `pc-302` to `pc-306` and `pc-308` with these results. Nothing here was done yet.

### Parts

- CH341A programmer, and an isolated test memory of 3.3 V, never one of a client
- CH347 module, optional: its kernel module must be loaded first in the VM of `pc-303`
- Clip of 8 pins, multimeter
- FX2 analyzer of 8 channels, with `sigrok-cli` and its firmware

### SPI

1. **Without a chip**, measure CS, CLK and MOSI of the programmer. Many drive them at 5 V, which destroys a 3.3 V memory. Write its model and the voltages in `docs/protocols/spi.md`. If they are 5 V, stop here.
2. Join MOSI to MISO and do the [loop](../../docs/protocols/spi.md). The same bytes must arrive.
3. With the memory, repeat `interpres-cli flash identify BUS --voltage 3.3` one hundred times. The JEDEC ID must be always the one of the datasheet.
4. Copy it ten times with `interpres-cli flash dump BUS --voltage 3.3`. The ten hashes must be the one of a copy made with another program.
5. Do it once in Glossa, only with what the screen says. Then remove the clip in the middle of a copy: the result must be partial or unreliable, never verified.

### Analyzer

1. Connect it for the first time and look at `interpres-cli bridges`. It must be there before and after it receives its firmware, without root.
2. Capture a signal of a known frequency, such as the clock of an I2C bridge. Decode it, and measure a period in Glossa.
3. Export the session and open its `captura-N.sr` with PulseView. The signals must be the same.
4. Capture at 24 MHz until one is `INCOMPLETE`. PulseView must also open that file.

## M5: radios and network

Tick task 2.2 of `pc-501`, 3.2 of `pc-505`, 3.1 of `pc-506` and 3.2 of `pc-507` with these results. Nothing here was done yet.

### Parts

- A BLE sensor or beacon of your own, and a second Bluetooth device in use, such as headphones
- ESP32 or similar board that sends UDP or TCP
- A second person with another computer

### Bluetooth and network

1. `interpres-cli ble scan` must hear the device. `ble inspect`, `ble read` and `ble watch` must agree with an application of the manufacturer or with `bluetoothctl`.
2. Turn the device off during `ble watch`. The command must end with an error, and the session must have what arrived.
3. Repeat it in Glossa, only with what the screen says. Do the same with the messages of the board.

### Traffic of a device

This records what a radio in use carries, so agree on it first. It needs the units of `packaging/systemd/interpres-ble-capture*` installed and `ble_capture = true`.

1. Use the headphones, and start `interpres-cli ble capture ADDRESS --seconds 60` for the sensor. Read it from another terminal.
2. `btmon -r trafico-1.btsnoop` must show the connection of the sensor. The address of the headphones must not be there.
3. Repeat it while the sensor pairs. The command must say how many packets it left out, and `btmon` must not show any key.

### LoRa sensors

For tasks 1.2 and 8.2 of `pc-513`. It needs two boards with the firmware of Meshtastic, both with their antennas and the region that URSEC allows, a BME280, and `lora_sensors = true`. **Never give power to a board without its antenna.**

1. Connect one and use `interpres-cli lora show`. Write down how long it takes, the version of its firmware, and whether its screen shows that it restarted when the port was opened.
2. Receive with `interpres-cli lora sensors` while the other one sends. Then turn off the transmission of the connected board, with the application of Meshtastic, and repeat it: it must be known whether it still receives.
3. Save the other node, and read its BME280 by I2C just before or after. The values must agree.
4. Disconnect the board during a reception. It must end as `INCOMPLETE`, with what arrived before.
5. Look for the identifiers of other nodes in the files of the session and in its report. None can be there.

### Remote access

Give the other person `docs/remote-access.md` and nothing else. They must see the same values as you, and you must be able to cut them off. Write down where they hesitated.

## Measurements

`measure` says how fast a bus is for a client of Interpres. That includes the driver, USB and the daemon, so it is lower than the clock on the wire, which only the logic analyzer shows. **Publish them separately.**

```bash
cargo build -p interpres-cli --release --example measure
measure=target/release/examples/measure

# I2C: only reads. The register must have as many bytes behind it.
$measure --setup 'BME280 module, 10 cm, 4.7 kOhm' mcp2221-0001/i2c i2c --address 0x76 --register 0x88 --sizes 1,8,24

# SPI: MOSI and MISO joined, and NO chip connected.
$measure --setup 'loop of 5 cm' ch341a-usb1-2/spi spi --voltage 3300 --signals-checked

# What another adapter sends. Say how many, to know that none is missing.
$measure --setup 'two adapters, 120 Ohm at each end' candlelight-0001/can0 can --bitrate 500000 --sent 50000
$measure --setup 'loop with a second port' ftdi-a1b2/uart uart --baud 115200 --sent 100000

$measure --setup 'BME280 at 100 kHz' fx2-usb1-4/logic logic --rate 1000000 --samples 10000000 --voltage 3300
```

It makes three runs. In I2C and SPI, each one has 1,000 transactions of every size. **One error ends the run, and nothing is repeated.** It writes the median, the 5th and 95th percentiles, the errors and the losses in `results/`, with the conditions of the computer.

- It refuses to measure if other programs use more than a quarter of the processors.
- Choose the same power profile every time: `powerprofilesctl get`.
- Test the speed of an analyzer with a session that nobody else records.
- A value goes to the table of bridges only with the name of its file.

**Consumption cannot be measured on this laptop.** Its battery reports 0 V and 0 W, so it needs a meter between the charger and the plug.
