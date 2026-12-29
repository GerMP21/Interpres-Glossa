<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Safety with machinery

Read this before connecting anything to a tractor, a vehicle, a plant or a building. A mistake can hurt somebody, stop a process or destroy a module that costs more than the job.

## Before you go

1. **Get the owner's authorization in writing.** Say what you will connect, where, whether you will only listen or also read, and what you will do with the data. [There is a text below](#authorization).
2. **Check that your adapter is isolated.** On equipment with 12 V, 24 V or its own supply, use only adapters with galvanic isolation. Interpres cannot detect it: look for the isolation voltage in the manufacturer's specifications.
3. **Try the adapter at home** with a second one. An unknown adapter must not be used for the first time on somebody's machine.
4. Take the laptop charged. Work on its battery, without the charger: a charger connects the computer to the ground of the building.

No adapter has been accepted by this project yet, so there is no list of recommended models.

## On site

1. Stop the machine and take away the key. Follow the safety procedure of the place.
2. Use the diagnostic connector. Do not cut or pierce cables.
3. Measure before connecting: the supply, and each line against ground.
4. Leave the 120 Ω termination of your adapter disconnected. The bus already has its own.
5. Connect with the machine off. Turn it on with nobody near what moves.
6. **If anything behaves in another way after connecting, disconnect.** A warning light, a module that restarts or a machine that stops is enough reason.

Interpres tells you what it observed. It does not certify that a machine is safe, and it does not replace the manufacturer's procedures.

## Loops of 4 to 20 mA

**Opening a loop in service makes its PLC see 0 mA**, and that can open a valve or stop a process. The inputs of the bridges also share GND with the computer, so 24 V in the wrong place destroy both. [Read how to connect it](protocols/current-loop.md#before-you-connect-it) before you touch a cable. For equipment in service, use an isolated module.

## What Interpres does by itself

| Bus | What it can do | Barriers |
|---|---|---|
| CAN, J1939, ISOBUS | **Only listen.** It cannot send a frame. | The code to send is not in the program. The controller must also confirm listen-only mode, in which it does not even acknowledge frames. Interpres refuses an adapter that does not. |
| Modbus, listening | **Only listen.** | The port is opened without permission to write. |
| Modbus, reading on a serial line | **Sends requests** to read. It cannot write. | Only functions 01 to 04 exist. It listens first, refuses if somebody else speaks, and asks for a confirmation. |
| Modbus, reading over the network | **Sends requests** to read. It cannot write. | Only functions 01 to 04 exist. It cannot listen first, so it asks for a confirmation for each device, and limits how often it asks. |
| I2C, SPI, UART, GPIO, 1-Wire, PWM | Can write. | Each write needs a declared voltage and a confirmation. **Do not use them on a machine in service.** |

- Both CAN and Modbus are off in a new installation.
- **Every write is recorded before it is done**, with the time, the program, the bus and the data, and the applications cannot delete that record. If it cannot be recorded, it is not done.
- A write to an address where I2C memories usually are has its own warning, since it can erase the configuration of the equipment.
- After a timeout, the result of a write is unknown. Nothing is repeated.
- **An output or a [PWM signal](protocols/pwm.md) of a [Raspberry Pi Pico](pico.md#when-the-computer-sleeps) stays on while the computer sleeps.** A servo or a motor would go on moving. The board has no isolation either, so it is not for machines.

## Listening to Modbus is not reading from Modbus

**Listening** does nothing to the network. Always start with it.

**Reading** makes the computer one more master. An RS-485 network has only one: if two speak at once, their messages collide, and a pump or an inverter can stop. Some devices also change something when they are read, such as a counter. Read only if:

- the usual master is disconnected or stopped, and the person in charge knows it,
- nothing that moves depends on the network meanwhile,
- the manual of the device says what the registers are.

**Over the network there is nothing to listen to.** The messages do not collide, but [Interpres cannot know who else uses the device](protocols/modbus.md#read-over-the-network). Read only if the person in charge says that:

- the device accepts one more connection, so that ours does not take the place of the control system,
- it can answer a few more requests without delaying the others,
- if a gateway is in the middle, the serial line behind it can wait its turn.

## Authorization

This is an example. Adapt it, and ask a lawyer whether it is enough for your work.

> I, ______, owner or person in charge of the equipment ______ (brand, model, serial number), authorize ______ to connect a diagnostic tool to it on ______.
>
> The tool will **only listen** to: ______.
>
> ☐ I also authorize it to **read** from ______ by sending requests, with the usual controller stopped.
>
> ☐ I also authorize a **copy of the memory** of ______, only to repair or keep a backup of this equipment.
>
> The recorded data belongs to me. It may be kept until ______ and will not be given to others without my permission.
>
> Signature, name and date: ______

Keep it with the [exported session](sessions.md#export-a-session), whose code proves that the recording did not change.
