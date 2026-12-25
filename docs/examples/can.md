<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Jobs with CAN

**Interpres only listens.** Even so, use an isolated adapter, leave its termination disconnected and get the owner's authorization. [Safety with machinery](../safety.md) says why.

CAN is off in a new installation: set `can_listen = true` and [restart the service](../protocols/can.md#enable-it).

## EJ-01 A harvester with a fault

*Which sensor reports an error, without the scanner of the brand.*

```bash
interpres-cli j1939 monitor candlelight-0001/can0 --seconds 60
```

It shows the parameters that it knows and the active faults: the device, the number of the parameter (SPN) and the kind of failure (FMI). Look for that number in the workshop manual.

- **Tested:** decoding, with simulated traffic and a [sample recording](../protocols/j1939.md#recordings).
- **Confirm on the equipment:** the connector and its pins, the speed (250 or 500 kbit/s) and that it speaks J1939. Brands also have messages of their own, which appear without a name.
- **A fault says what a module noticed**, not which part is broken. The cable, the connector and the supply are suspects before the sensor.

## EJ-04 A tractor and a planter that do not understand each other

*Who is on the ISOBUS and who does not answer.*

```bash
interpres-cli isobus nodes candlelight-0001/can0 --seconds 120
```

Start it **before** turning on the implement, because devices say their names when they start. The result has each address that was heard, its name if it said it, and the requests that nobody answered.

- **Tested:** the list, the conflicts of addresses and the unanswered requests, with simulated traffic.
- **Confirm on the equipment:** the connector, and that you listen on the implement bus and not on the one of the tractor.
- A device that was not heard can be there: it may be waiting, or have no supply. Measure its supply before saying that it failed.

## EJ-10 A car with an electrical fault

*Which module goes silent when the fault appears.*

```bash
interpres-cli can stats candlelight-0001/can0 --bitrate 500000 --seconds 60
```

Record once while the car works well and once during the fault. An identifier that is only in the first one, or whose last message is old, belongs to the module that went silent.

- **Tested:** the statistics, with simulated traffic and in the kernel's virtual interfaces.
- **Confirm on the equipment:** the speed, and which module sends each identifier: only the manufacturer's documents say it.
- **Many cars have a gateway behind the diagnostic connector**, so only a part of the traffic, or none, is heard there. Whether it does depends on the brand.
- OBD-II requests are not possible: they would need to transmit.
