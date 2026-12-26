<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Adapters for the field

Read [Safety with machinery](../safety.md) first.

> **No adapter is accepted yet.** The ones below are candidates to buy and test, chosen by what their makers say. Until one passes [the test](#how-an-adapter-is-accepted), connect none to real machinery.

## Candidates for CAN

Read in the makers' pages on 2026-12-25.

| | [uCAN CFUC-ISO](https://www.lectronz.com/products/isolated-usb-can-fd-adapter-cfuc-iso) | [DSD TECH SH-C30G](https://www.deshide.com/product-details_SH-C30G.html) |
|---|---|---|
| Isolation | 2.5 kVrms, signal and supply | Signal and supply. **Voltage not stated** |
| Listen-only | Stated by the maker | Not stated. Its candleLight firmware has it |
| 120 Ω termination | With a switch | Built in, can be disabled |
| Driver | `gs_usb` | `gs_usb` |
| Documents | Firmware published | Firmware, schematic and board published |

**Suggestion: the CFUC-ISO first**, because it is the only one that states a voltage and listen-only mode. Buy two of the same model: the bench needs a second node.

## Candidates for RS-485

| | [DSD TECH SH-U11F](https://www.deshide.com/product-details_SH-U11F.html) | [Waveshare USB TO RS485 (B)](https://www.waveshare.com/usb-to-rs485-b.htm) |
|---|---|---|
| Isolation | Signal and supply. **Voltage not stated** | **None stated. Not for the field** |
| Direction | Not stated | Automatic |
| 120 Ω termination | With a jumper, off by default | Built in |
| Chip | FT232RL, which Interpres knows | CH343G, which Interpres lists with the CH340 |

The SH-U11F is the only candidate of the two. Ask the seller for the isolation voltage and whether the direction is automatic. To listen, the direction does not matter. To read, it does.

## How an adapter is accepted

Once for each model **and version of firmware**. Write down both, the serial number and the date, and take photographs.

1. **Isolation, disconnected from everything.** With the multimeter in ohms, measure from the ground and the shield of the USB plug to each terminal of the bus, also its ground. All must be open. This proves that no cable crosses, **not how many volts it stands**: nobody should test that at home.
2. **What is inside.** Open one unit of each model and photograph the isolator. Copies exist without the one that they announce.
3. **Termination.** Measure between CAN H and CAN L, or A and B: more than 10 kΩ with it off, and about 120 Ω with it on. Leave it off.
4. **Silence.** Repeat PRU-20 and PRU-22 of the bench with it: the logic analyzer must see no edge from the adapter in ten minutes of traffic.
5. **Supply of a machine.** With a bench supply at 12 V and then at 24 V on the other side, listen for one hour to simulated traffic. Nothing may be lost.

It is refused if one of them fails. There are no exceptions.

## Connectors

**Measure before trusting any table, this one too.** Makers use the free pins as they want.

### Diagnostic connector of nine pins, J1939-13

| Pin | Use |
|---|---|
| A | Negative of the battery |
| B | Positive of the battery, **always on** |
| C | CAN H |
| D | CAN L |
| E | Shield |
| F, G | J1708, in older machines |
| H, J | Chosen by each maker. Sometimes a second CAN |

- The black one is for 250 kbit/s. The green one is for 500 kbit/s.
- Your cable needs only C, D and, if the adapter has an isolated ground, A. **Do not put a wire in B.** A short with it burns the cable.
- With the machine off and the battery disconnected, there must be about 60 Ω between C and D. About 120 Ω means that a termination is missing, and that belongs in the report.

### RS-485

There is no standard connector. The maker's manual says which terminals are A, B and ground, and some makers use the letters the other way round. If you only see errors, exchange the two wires: that damages nothing.

**If the terminals are next to mains voltage, a qualified person connects them.**
