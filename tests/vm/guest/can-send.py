# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Sends frames such as 123#0102 to a virtual CAN interface of the test VM."""

import errno
import os
import pathlib
import socket
import struct
import sys
import time

assert os.environ.get("INTERPRES_TEST_VM") == "1", "only for the test VM"
interface, *frames = sys.argv[1:]
assert pathlib.Path(f"/sys/devices/virtual/net/{interface}").exists(), "it is not virtual"
repeat = 1
if frames[0] == "--repeat":
    repeat, frames = int(frames[1]), frames[2:]


def encode(text):
    identifier, _, data = text.partition("#")
    number = int(identifier, 16) | (0x80000000 if len(identifier) == 8 else 0)
    if data == "R":
        return struct.pack("=IB3x8s", number | 0x40000000, 0, b"")
    content = bytes.fromhex(data)
    return struct.pack("=IB3x8s", number, len(content), content)


with socket.socket(socket.AF_CAN, socket.SOCK_RAW, socket.CAN_RAW) as output:
    output.bind((interface,))
    for frame in [encode(text) for text in frames] * repeat:
        while True:
            try:
                output.send(frame)
                break
            except OSError as error:
                if error.errno != errno.ENOBUFS:
                    raise
                time.sleep(0.001)
