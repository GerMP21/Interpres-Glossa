#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that every simulated bus answers through its kernel interface."""

import ctypes
import fcntl
import os
import pathlib
import socket
import struct

I2C_SLAVE = 0x0703
I2C_SMBUS = 0x0720
SMBUS_WRITE, SMBUS_READ, SMBUS_BYTE_DATA = 0, 1, 2
GPIO_GET_CHIPINFO_IOCTL = 0x8044B401


def named(pattern, name):
    """The entries matching the pattern whose `name` file has that content."""
    return [
        path
        for path in pathlib.Path("/sys").glob(pattern)
        if (path / "name").read_text().strip().startswith(name)
    ]


def smbus_byte(device, address, direction, register, value=0):
    data = ctypes.create_string_buffer(bytes([value]), 34)
    request = struct.pack(
        "@BBIP", direction, register, SMBUS_BYTE_DATA, ctypes.addressof(data)
    )
    fcntl.ioctl(device, I2C_SLAVE, address)
    fcntl.ioctl(device, I2C_SMBUS, request)
    return data.raw[0]


def check_i2c():
    (adapter,) = named("bus/i2c/devices/i2c-*", "SMBus stub driver")
    device = os.open(f"/dev/{adapter.name}", os.O_RDWR)
    smbus_byte(device, 0x76, SMBUS_WRITE, 0xD0, 0x60)
    assert smbus_byte(device, 0x76, SMBUS_READ, 0xD0) == 0x60
    try:
        smbus_byte(device, 0x77, SMBUS_READ, 0xD0)
    except OSError:
        return
    raise AssertionError("0x77 answered, but only 0x76 is simulated")


def check_can(sender, receiver):
    frame = struct.pack("=IB3x8s", 0x123, 3, b"\x01\x02\x03")
    with (
        socket.socket(socket.AF_CAN, socket.SOCK_RAW, socket.CAN_RAW) as output,
        socket.socket(socket.AF_CAN, socket.SOCK_RAW, socket.CAN_RAW) as input_,
    ):
        input_.settimeout(5)
        input_.bind((receiver,))
        output.bind((sender,))
        output.send(frame)
        assert input_.recv(16) == frame


def check_gpio():
    labels = {}
    for path in pathlib.Path("/dev").glob("gpiochip*"):
        with open(path, "rb") as chip:
            info = fcntl.ioctl(chip, GPIO_GET_CHIPINFO_IOCTL, bytes(68))
        _, label, lines = struct.unpack("=32s32sI", info)
        labels[label.rstrip(b"\0").decode()] = lines
    assert 8 in labels.values(), labels


def check_usb():
    controllers = list(pathlib.Path("/sys/class/udc").iterdir())
    assert controllers, "no USB device controller"


check_i2c()
check_can("vcan0", "vcan0")
check_can("vxcan0", "vxcan1")
check_gpio()
check_usb()
