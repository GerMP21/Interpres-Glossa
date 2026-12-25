<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Checklist for a recording on a machine

Read [Safety with machinery](../safety.md) first. Print this page and fill it in on site. **It has not been used on a machine yet.**

## The day before

- [ ] The [authorization](../safety.md#authorization) is signed, and says what is recorded and for what.
- [ ] The adapter is in the list of [accepted ones](adapters.md), with this version of its firmware.
- [ ] You tried this same laptop, adapter and cable at home, listening to a second adapter for ten minutes. You also disconnected it in the middle, and the session could still be read.
- [ ] The 120 Ω termination of the adapter is off. You measured it.
- [ ] The laptop is charged, and has more than 10 GB free.
- [ ] A second instrument is in the bag, so that the job does not depend on this one.

## Before connecting

- [ ] Machine: brand, model, serial number, hours: ______
- [ ] Warnings on the panel **before** connecting, with a photograph: ______
- [ ] The machine is off, the key is in your pocket, and nobody is near what moves.
- [ ] Between CAN H and CAN L there are ______ Ω. It should be about 60.
- [ ] The laptop works on its battery, without a charger.

## Connect

- [ ] Start the session **before** connecting, with the name of the machine:

```bash
interpres-cli session open "tractor of the client, 2027-01-10"
interpres-cli bridges
```

- [ ] Connect with the machine off. Then listen, with the speed of the connector:

```bash
interpres-cli can monitor candlelight-0001/can0 --bitrate 250k
```

If only errors appear, stop it and try 500k. A wrong speed does not disturb the machine, because the adapter never answers.

## Record

At least ten minutes of each one. Write the time when each begins.

| State | From | To | Lost | New warnings |
|---|---|---|---|---|
| Key on, engine off | | | | |
| Engine on, still | | | | |
| Working, **driven by another person** | | | | |

- [ ] Photograph the panel in each state, with the revolutions, the temperature and the faults. The decoded values are compared with it later.
- [ ] **If something behaves in another way, disconnect at once** and write what happened: ______

## Before leaving

- [ ] The machine is off. Then the adapter is disconnected.
- [ ] Start the machine without the adapter. Its panel has the same warnings as at the beginning.
- [ ] Close the session, export it and verify the file:

```bash
interpres-cli session close
interpres-cli session export 20270110-093000
interpres-cli session verify interpres-20270110-093000.tar.zst
```

- [ ] The losses are ______. If they are not zero, they are in the report.
- [ ] The owner saw the machine work and signed: ______

## Later

A recording can identify a machine, its owner and the places where it was. Do not publish it, and do not add it to the samples of this project, without a permission that says so.
