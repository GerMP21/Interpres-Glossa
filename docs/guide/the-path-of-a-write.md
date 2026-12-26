<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# The path of a write

What happens between the button **Write** and the circuit. Every write to a circuit follows the same path, from any program.

```text
 1  you press Write, or run the command
 2  can this adapter do it?               no --> refused, nothing is sent
 3  is it the address of a memory?       yes --> it needs its own confirmation
 4  did you declare the voltage?          no --> refused, nothing is sent
 5  is a session open?                    no --> one is opened
 6  the system asks for your password     no --> refused, nothing is sent
 7  the INTENT is stored on the disk   fails --> refused, nothing is sent
 8  the bytes go to the circuit, ONCE
 9  the RESULT is stored: ok, error or unknown
10  you see the result
```

## Step by step

**2. The limits.** Each adapter has a longest message. A longer one is refused and never divided, because a chip would take the second part as another order.

**3. Memories.** At the addresses where I2C memories usually are, a write can erase the configuration of the equipment for good.

**4. The voltage.** You say what you measured: 3.3 V, 5 V, or the levels of RS-232 or RS-485. Interpres cannot measure it with today's adapters. Asking makes you look, and it is recorded.

**6. The password.** It is asked once for each program and session. Every `interpres-cli` command is a new program, so each one asks. A script or the interactive mode asks once.

**7. The intent.** It has the time, the bus and the exact bytes, and it is on the disk **before** the circuit is touched. If the power fails in the middle, the record says that something was going to be sent.

**8. Only once.** If there is no answer in time, the result is `unknown`, and nothing is tried again. Look at the state of the device before you repeat it.

## What is different

| Case | Difference |
|---|---|
| A message to the network, or an infrared code | It needs no voltage, because it drives no circuit |
| Reading with Modbus | It has its own permission. It is asked each time, after [listening to the network](../protocols/modbus.md#read) |
| Copying a flash memory | It only reads, but it sends signals, so it needs the voltage and the password. It is one record |
| Receiving Bluetooth notifications | It is recorded before, but it asks for no password, since it only turns notifications on |
| A scan or a read of I2C | It is a read, recorded with its result. It also sends signals: [some chips change](../protocols/i2c.md#scan) |
| CAN | There is no path. The program has nothing that sends |

## Why the password

To stop a program, or a hurried hand, from changing a circuit without a person noticing. An administrator can [change it](../security.md#who-can-do-what). The record cannot be turned off.
