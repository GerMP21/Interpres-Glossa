# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Prints the first frames that arrive at a CAN interface, such as 123#0102."""

import socket
import struct
import sys

with socket.socket(socket.AF_CAN, socket.SOCK_RAW, socket.CAN_RAW) as source:
    source.settimeout(20)
    source.bind((sys.argv[1],))
    for _ in range(int(sys.argv[2])):
        number, length, data = struct.unpack("=IB3x8s", source.recv(16))
        extended = number & 0x80000000
        identifier = f"{number & 0x1FFFFFFF:08X}" if extended else f"{number & 0x7FF:03X}"
        content = "R" if number & 0x40000000 else data[:length].hex().upper()
        print(f"{identifier}#{content}", flush=True)
