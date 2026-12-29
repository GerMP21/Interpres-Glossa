<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Raspberry Pi Pico

A Raspberry Pi Pico is a small board that becomes an adapter with the firmware [Pico USB I/O Board](https://github.com/GerMP21/pico-io-bridge). Its project is called Pico IO Bridge, but the computer and Interpres show the name of the board. It gives two I2C buses, SPI with up to four chips, four serial ports, three analog inputs and thirteen GPIO lines.

[With only a Raspberry Pi Pico H](guide/with-a-raspberry-pi-pico.md) has the first things to try. This page has the details.

**It is experimental, and off in a new installation. Nobody has used one with Interpres yet**, and its firmware has not been tried in a real Pico either. Do not trust its results without another tool.

**Every pin is of 3.3 V. 5 V destroys them.** Interpres refuses a circuit of another voltage, but it cannot measure it: use a multimeter.

## Prepare it

1. Buy a **Raspberry Pi Pico** or Pico H, with the chip RP2040. A Pico 2 has another chip, and this firmware is not for it.
2. Put the firmware in it, version 0.15 or later: hold its button BOOTSEL while you connect it, and copy the file `.uf2` to the drive that appears. [Its instructions](https://github.com/GerMP21/pico-io-bridge#install) have each step. There is no release yet, so [build it, or take the last one that was compiled](https://github.com/GerMP21/pico-io-bridge#download).
3. Install its [udev rule and its module of the kernel](https://github.com/GerMP21/pico-io-bridge#use-from-linux), `pico-io`. Interpres does not include them. Without the module there are only serial ports and the logic analyzer.
4. Write `pico = true` in `/etc/interpres/flags.toml`, and restart the service:

   ```bash
   sudo systemctl restart interpres
   ```

5. Connect the board **with nothing in its pins**, and look at it with `interpres-cli bridges`. If something is missing, its limits say what.

With the flag off, the board is listed without any bus. Its serial ports are off too.

## Pins

The numbers are the ones of the names `GP0` to `GP28`, not the ones of the position in the board.

| Bus | Pins |
|---|---|
| `i2c` | SDA GP4, SCL GP5 |
| `i2c2`, off | SDA GP6, SCL GP7 |
| `spi` | MISO GP16, CS GP17, CLK GP18, MOSI GP19 |
| `spi-cs1`, `spi-cs2`, `spi-cs3`, off | CS GP20, GP21, GP22, with the other three wires of `spi` |
| `onewire`, off | GP11 |
| `uart1` | TX GP0, RX GP1 |
| `uart3` | TX GP8, RX GP9 |
| `uart5` | TX GP12, RX GP13 |
| `uart7` | TX GP14, RX GP15 |
| `adc`, channels 0, 1 and 2 | GP26, GP27 and GP28 |
| `logic`, channels 0 to 15 | GP0 to GP15, also while other buses use them |
| `pwm`, channels 0, 1 and 2, with Linux 6.17 or later | GP2, GP3 and GP10 |
| `gpio` | GP2, GP3, GP6, GP7, GP10, GP11, GP20, GP21, GP22, GP25, GP26, GP27 and GP28 |

- The numbers of the serial ports are the ones of USB, so they are not followed.
- GP25 is the LED of the board, which is useful to try the first output. It can only be an output, so releasing it turns it off.
- Interpres never uses the pins of a bus as GPIO. A line of the last row that is in use by something else gives an error.

## What is different in this board

- **I2C needs pull-up resistors**, such as 4.7 kΩ to 3.3 V. The board has none.
- **A GPIO input has a pull-down resistor of about 50 kΩ.** It can change the level of a circuit that is weak.
- **A serial port that was opened keeps its two pins** until the board is disconnected.
- Serial speeds under 96 baud are refused, because the board would use another one without any error.
- **If an SPI transfer ends without an answer, SPI stops** until you connect the board again: the answer could arrive later and look like the one of another transfer. The other buses continue.
- **It announces the [edges](protocols/gpio.md#watch-every-edge) of its GPIO lines**, which the other adapters cannot do. If it has no room for some, it says that it happened, but not how many. This needs the version 0.15 of the module.
- **It has a [1-Wire](protocols/one-wire.md) bus** in GP11, for DS18B20 thermometers. It is off, and needs a resistor of 4.7 kΩ to 3.3 V.
- **It makes [PWM signals](protocols/pwm.md)** in GP2, GP3 and GP10, with Linux 6.17 or later. The first two always have the same period.
- Channel 3 of the analog inputs is the supply of the board, not a pin, so it is not offered.
- **It has a [logic analyzer](protocols/logic-analyzer.md#with-a-raspberry-pi-pico)** in GP0 to GP15, with triggers. It appears as a fifth serial port in Linux, and Interpres shows it as `logic`. It needs `sigrok-cli`, but not the module of the kernel.

## When the computer sleeps

**An output stays as it was while the computer sleeps, and a PWM signal goes on**, and can stay so after it shuts down, if the USB port keeps its power. Interpres makes its outputs inputs again when the program that uses them ends or the service stops, but it cannot do it if the computer sleeps, hangs or loses the cable. Before you sleep or shut down the computer, release the outputs. To be sure, disconnect the board.

## What is off

The administrator can turn on more buses, and they take pins from GPIO. The daemon never does it by itself, because it cannot write in `/sys`. Create `/etc/udev/rules.d/61-pico-interpres.rules` with the lines that you need:

```
# The second I2C bus, in GP6 and GP7
ACTION=="bind", SUBSYSTEM=="platform", DRIVER=="pico-i2c", ATTR{second_bus}="1"
# Two more SPI chips, in GP20 and GP21
ACTION=="bind", SUBSYSTEM=="platform", DRIVER=="dln2-spi", ATTR{extra_chip_selects}="1-2"
# 1-Wire, in GP11
ACTION=="bind", SUBSYSTEM=="platform", DRIVER=="pico-gpio", ATTR{onewire}="1"
```

Then run `sudo udevadm control --reload` and connect the board again.

**Turn on every SPI chip that is connected before you use any of them**, and give each extra CS a resistor of 10 kΩ to 3.3 V. Until then its pin has a pull-down, so that chip is selected and answers over the others.

## RS-485

The normal firmware does not control the direction, so use an adapter that changes it by itself. The project has a second firmware, whose name ends in `rs485`, that controls it in `uart1` with GP2 and in `uart3` with GP10. Then those two lines are not GPIO. Interpres says which firmware the board has.

**The transceiver must be of 3.3 V.** One of 5 V can destroy the Pico. The board has no isolation: do not connect it to a machine or an industrial network.
