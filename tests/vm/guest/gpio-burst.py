#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Makes a line go up while the edges of another one are asked for, and reads none.

gpio-burst.py CHIP OUTPUT LINE

The lines are the ones that Interpres refuses, so another program has to do it.
`linux/gpio.h` has the structures.
"""

import fcntl
import struct
import sys
import time

GET_LINE = 0xC250B407
SET_VALUES = 0xC010B40F
INPUT, OUTPUT, RISING, FALLING = 1 << 2, 1 << 3, 1 << 4, 1 << 5


def request(chip, line, flags):
    """Asks for one line, and returns its descriptor."""
    text = struct.pack("=256s32sQ", struct.pack("=I", line), b"gpio-burst", flags)
    text += bytes(264) + struct.pack("=II20xi", 1, 0, 0)
    answer = fcntl.ioctl(chip, GET_LINE, text)
    return struct.unpack("=i", answer[-4:])[0]


with open(sys.argv[1], "rb") as chip:
    watched = request(chip, int(sys.argv[3]), INPUT | RISING | FALLING)
    output = request(chip, int(sys.argv[2]), OUTPUT)
    fcntl.ioctl(output, SET_VALUES, struct.pack("=QQ", 1, 1))
    time.sleep(0.5)
