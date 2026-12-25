# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""An MCP2221 made of software, for the kernel's own driver in the test VM.

It answers the HID commands of the data sheet (Microchip DS20005565, section 3.1) that
an I2C transfer uses, with one chip of 256 registers at 0x76. `/dev/uhid` gives them to
the driver as if they came from USB. It has no timing, voltages or clock.
"""

import os
import struct
import sys

assert os.environ.get("INTERPRES_TEST_VM") == "1", "only for the test VM"
# Types of event and sizes, from linux/uhid.h.
START, STOP, OPEN, CLOSE, OUTPUT, GET_REPORT = 2, 3, 4, 5, 6, 9
GET_REPORT_REPLY, CREATE2, INPUT2 = 10, 11, 12
EVENT = 4380
# Reports of 64 bytes in each direction, without numbers.
DESCRIPTOR = bytes.fromhex("0600ff0901a1010902150026ff007508954081020903150026ff00750895409102c0")
STATUS, READ_FLASH, GET_DATA = 0x10, 0xB0, 0x40
WRITE, READ, WRITE_NO_STOP, READ_REPEATED = 0x90, 0x91, 0x94, 0x93
ADDRESS = 0x76
# State of its I2C engine. The data sheet only says where it goes. The values are facts
# of the chip that were read in the kernel's driver, `hid-mcp2221`.
NO_ANSWER, PART_READ, ALL_READ = 0x25, 0x54, 0x55

registers = bytearray(256)
registers[0xD0] = 0x60
registers[0x88:0xA2] = bytes.fromhex("706b436718fc7d8e43d6d00b270b8c00f9ff8c3cf8c67017004b")
registers[0xE1:0xE8] = bytes.fromhex("7201001329031e")
registers[0xF7:0xFF] = bytes.fromhex("655ac07eed006d60")
pointer, pending, answered = 0, b"", True


def answer(command):
    """The 64 bytes that the chip gives for a command."""
    global pointer, pending, answered
    reply = bytearray(64)
    reply[0] = command[0]
    if command[0] == STATUS:
        if command[2] == 0x10:
            reply[2] = 0x11  # Nothing was left to cancel.
            pending = b""
        if command[3] == 0x20:
            reply[3], reply[4] = 0x20, command[4]
        reply[8] = 0 if answered else NO_ANSWER
        reply[20] = 0 if answered else 0x40
        reply[22] = reply[23] = 1  # SCL and SDA are high.
        reply[46:50] = b"A6" + b"12"
    elif command[0] in (WRITE, WRITE_NO_STOP):
        length, address = struct.unpack("<HB", command[1:4])
        answered = address >> 1 == ADDRESS
        data = command[4 : 4 + min(length, 60)]
        if answered and data:
            pointer = data[0]
            for value in data[1:]:
                registers[pointer] = value
                pointer = (pointer + 1) % 256
    elif command[0] in (READ, READ_REPEATED):
        length, address = struct.unpack("<HB", command[1:4])
        answered = address >> 1 == ADDRESS
        if answered:
            pending = bytes(registers[(pointer + i) % 256] for i in range(length))
            pointer = (pointer + length) % 256
    elif command[0] == GET_DATA:
        if not answered:
            reply[2] = NO_ANSWER
        elif not pending:
            reply[1], reply[3] = 0x41, 127
        else:
            part, pending = pending[:60], pending[60:]
            reply[2], reply[3] = PART_READ if pending else ALL_READ, len(part)
            reply[4 : 4 + len(part)] = part
    elif command[0] == READ_FLASH:
        reply[2] = 60
    return bytes(reply)


device = os.open("/dev/uhid", os.O_RDWR)
create = struct.pack(
    "<I128s64s64sHHIIII4096s",
    CREATE2, b"MCP2221 of software", b"", b"", len(DESCRIPTOR), 3, 0x04D8, 0x00DD, 0x100, 0, DESCRIPTOR,
)
os.write(device, create)
verbose = "--verbose" in sys.argv
while True:
    event = os.read(device, EVENT)
    kind = struct.unpack_from("<I", event)[0]
    if kind == OUTPUT:
        size = struct.unpack_from("<H", event, 4 + 4096)[0]
        command = event[4 : 4 + size]
        # The first byte is the number of the report when there are none.
        command = (command[1:] if size == 65 else command).ljust(64, b"\0")
        reply = answer(command)
        if verbose:
            print(command[:8].hex(" "), "->", reply[:8].hex(" "), flush=True)
        os.write(device, struct.pack("<IH4096s", INPUT2, 64, reply))
    elif kind == GET_REPORT:
        number = struct.unpack_from("<I", event, 4)[0]
        os.write(device, struct.pack("<IIHH4096s", GET_REPORT_REPLY, number, 5, 0, b""))
