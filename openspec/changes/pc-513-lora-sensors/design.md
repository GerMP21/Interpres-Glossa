# Design

## Context

See `proposal.md` for the reasons. Read in the documentation of Meshtastic, Heltec and The Things Network on 2026-12-26:

| Subject | What it says |
|---|---|
| Board | ESP32-S3 and SX1262, with a CP2102 between the USB and the serial port. There is a version for 902 to 928 MHz |
| Serial protocol | Each message starts with `0x94 0xc3` and its length, up to 512 bytes, and its content is protobuf. Anything else is text for debugging |
| Start | The client sends `want_config_id`. The board answers with its settings and its nodes, and then with what arrives |
| Decryption | The board gives the messages already decrypted, if it has the key of the channel |
| Transmission | On by default. `lora.tx_enabled` turns it off. Without a region, nothing is transmitted |
| Role `CLIENT_MUTE` | It does not repeat the messages of others. The page does not say that it is silent |
| Telemetry | Every 30 minutes by default. It reads sensors such as the BME280 by I2C |
| License | Firmware, definitions of the messages and Python library: GPL-3.0 |
| Region for Uruguay | Not in its list. Argentina, Chile and Brazil use `ANZ`, from 915 to 928 MHz |

**Not known yet:** whether a board with its transmission off still receives, and whether opening the port restarts it. Task 1.2 answers both, before anything is built on them.

The CP210x is already in the table of bridges as a serial port, so the board needs no new rule of udev.

## Goals / Non-Goals

**Goals:**

- Respect the GPL of Meshtastic without changing the license of the rest.
- That "it does not transmit" depends on code that does not exist, and not on a check.

**Non-Goals:**

- Our own firmware. It was the recommended option, since it could hear any LoRa sensor and would have no code to transmit. Germán chose Meshtastic, which is maintained and needs nothing of ours on the board.
- LoRaWAN. Its content is encrypted with keys of each device, and one SX1262 listens to one combination of frequency and speed at a time, so it cannot replace a gateway.
- Changing settings, also the ones that would silence the board.

## Decisions

### A program apart, under the GPL

The definitions of the messages are GPL-3.0, so code generated from them is too, and our license rules keep it out of `crates/`. Options:

| Option | Result |
|---|---|
| Definitions in `interpres-decoders` | Rejected: it would make the library GPL |
| Writing our own definitions after reading theirs | Rejected: our rules forbid porting |
| The official Python program | Rejected: `--listen` has no documented format, it can also send, and it is not in the repositories of Arch |
| **`helpers/lora-reader`, ours and GPL-3.0-only** | Chosen: small, and it can only do what we write in it |

It is another row in the table of licenses, as `kernel/` already is, with its own `Cargo.lock`, its own package `interpres-lora-reader` and its own check of dependencies. The daemon starts it and speaks to it through pipes with JSON lines. No code goes from the helper to the rest. Whether that separation is enough joins the question for a lawyer that `sigrok-cli` already has.

If Germán does not accept a GPL program of ours, this change stops at task 1.1.

### The daemon keeps the port

The daemon opens the serial port, as with any other, with DTR and RTS inactive, and gives it already open to the helper. The helper has no access to other files, no capability and no network. This keeps "Interpres is the sole owner of the hardware", and needs no third exception to the kernel only: the port uses the driver of the kernel.

### What the helper can say to the board

A closed type with two orders: ask for the state (`want_config_id`) and keep the connection. The type for sending a packet is not in the helper: the definitions are reduced to the messages that are used. A test goes through every order and checks the bytes.

These bytes go to the board through USB, and not to a circuit, so they need neither a voltage nor a password. The user chooses the port, and the session records that it was opened for this.

### What the helper lets out

The board gives all its settings, including the keys of its channels, and everything that it hears. The helper builds new messages with only the known fields: firmware, region, frequency settings, role, state of the transmission, name and identifier of the nodes, and telemetry. The rest becomes a count. The debug text of the board is discarded, since it can contain messages.

The choice of what is saved is in the daemon, with the code of `pc-509`.

### The board can transmit

Interpres cannot prove that the board is silent: it shows what its settings say. It does not refuse to work with the transmission on, because a normal node is legal and useful, but it says it all the time. The page explains how to turn it off with the application of Meshtastic, and that **a board must never transmit without its antenna**, which can damage it.

### Session

`sensores-lora-N.jsonl`, with the same form for each value as `sensores-radio-N.jsonl`, and the operation `lora.sensors` with the state of the board, without its keys.

### Words

Meshtastic is a trademark of others. It is named to say what the board uses, with the notice that its owner asks for, and it is not part of the name of any of our packages, commands or screens.

### Tests

A fake board speaks through a pseudoterminal, with messages made by a program inside `helpers/`, so that the GPL does not reach `tests/`. The workspace only has the JSON lines, written by us.

## Risks / Trade-offs

- [The board stops receiving when its transmission is off] → Task 1.2 finds it out first. If so, the page recommends `CLIENT_MUTE` and says that it still transmits.
- [Meshtastic changes its messages] → Unknown fields are ignored, the version of the firmware is recorded, and the page says which one was tried.
- [Only Meshtastic nodes are heard] → Said on the first line of the page and in the questions. The spectrum shows the others.
- [The wrong region breaks the rules of the country] → Interpres does not suggest one for Uruguay. The user confirms it with the regulator, URSEC.
- [Nodes of other people] → Nothing is saved without a choice, and no messages nor positions leave the helper.
- [One more program to maintain] → Few lines, and optional.

## Migration Plan

The flag is off and the helper is in another package. Going back is removing it; the saved files stay readable.
