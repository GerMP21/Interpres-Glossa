<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Jobs with consoles and memories

The firmware of a device can have passwords and data of its owner, and its manufacturer has rights over it. **Copy it only with the owner's written authorization**, to repair or keep a backup of that device, and do not give the copy to anybody else.

## EJ-02 A router that does not start

*What it says when it starts, and a backup before touching anything.*

1. Find the pins of its console. Measure their voltage with the router on: most use 3.3 V. **Never connect RS-232 levels to them.**
2. Connect only GND and the TX of the router to the RX of the bridge. Do not connect its supply.
3. Listen while it starts:

   ```bash
   interpres-cli uart detect cp210x-0001/uart0
   interpres-cli uart monitor cp210x-0001/uart0 --baud 115200
   ```

4. Turn the router off and disconnect it. Put a clip on its SPI memory, whose voltage must be the one of the bridge, and [copy it](../protocols/spi.md#copy-a-flash-memory):

   ```bash
   interpres-cli flash dump ch347-usb1-2/spi --voltage 3.3
   ```

The copy is good only if **both readings are identical**. Keep the original file and work on another copy. Interpres cannot erase or write a memory.

- **Tested:** the console on pseudoterminals, and the copy with simulated memories.
- **Confirm on the equipment:** the voltage of the memory. Some use 1.8 V, which no supported bridge has. The rest of the board can also take supply from the clip, or use the memory at the same time: then the readings are different, and the chip has to be removed.
- The [CH347](../bridges.md#ch347) is experimental, and nobody has used it on our bench.

## EJ-11 A lock or a camera

*The internal console, and a backup of the firmware before the work.*

The steps are the ones of EJ-02, with more care about who authorizes:

- **The owner of the equipment**, not only whoever uses it. In a building, that is usually the administration.
- An access control system has the codes and the entries of other people, and a camera may have recordings. Agree in writing on what will be copied, who keeps it and when it is deleted.
- Never open, disable or go around a lock that protects somebody without that person knowing it.

- **Tested:** the same as EJ-02.
- **Confirm on the equipment:** the voltages, and that the lock keeps closing, or opens safely, while it has no supply.
