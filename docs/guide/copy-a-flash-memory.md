<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Copy a flash memory

**You need:** an SPI programmer with a CH341A, and a clip. **It has not been done on our bench yet.**

The firmware can have passwords, and its manufacturer has rights over it. Copy it only with the owner's authorization, to repair or keep a backup.

## Before you connect

1. Look for the memory in its datasheet. **One of 1.8 V cannot be used**, and it looks the same.
2. **Measure the signals of the programmer without a chip.** [Many drive 5 V](../protocols/spi.md#ch341a), also with the supply at 3.3 V.
3. Turn the equipment off, and disconnect its supply and its battery.
4. Put pin 1 of the clip on pin 1 of the memory, which has a mark.

## With Glossa

1. Open **SPI**, and press **Identify the memory**. Say the voltage.
2. Compare the manufacturer and the capacity with what is printed on the chip.
3. Press **Copy the memory**.

![A memory identified in Glossa](../images/sessions-spi-identified-1200.png)

## With the terminal

`--signals-checked` says that you did step 2 of before:

```bash
interpres-cli flash identify ch341a-usb1-3/spi --voltage 3.3 --signals-checked
interpres-cli flash dump ch341a-usb1-3/spi --voltage 3.3 --signals-checked
```

It reads the memory twice and compares. **It has no way to erase or write it.**

## Is the copy good

| Result | What to do |
|---|---|
| Verified | Two readings were the same. Keep it. |
| Not verified | It was read once. Repeat it. |
| Unreliable | The readings were different. Clean the pins, move the clip, and repeat. |
| Partial | It ended before the end. Repeat it. |

The usual cause of a bad copy is that the rest of the board takes supply from the clip, or its processor uses the memory at the same time. [What to do then](../protocols/spi.md#copy-a-flash-memory).

The file is `memoria-1.bin`, in the session. [Export it](../sessions.md#export-a-session) to take it out.
