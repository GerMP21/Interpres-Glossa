<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Deliver a report

A client can open the report in any browser. It needs none of our programs.

## Before the job

Give the session a name, so that it does not mix with another:

```bash
interpres-cli session open "Pump 2, client A"
```

## After it

```bash
interpres-cli session close
interpres-cli session list
interpres-cli session report 20261225-093000 --technician "Your name" --client "Client A" --equipment "Pump 2"
interpres-cli session export 20261225-093000
```

In Glossa, open **Sessions**, choose it, and press **Report for a client…** and **Export…**.

![A session in Glossa](../images/sessions-session-1200.png)

## What each file is for

| | For |
|---|---|
| The report, `.html` | Reading. It has a summary, the values, the failures, what was lost and what was written. `--language es` makes it in Spanish. |
| The export, `.tar.zst` | Proof. It has everything, and the SHA-256 of each part. |

Send the SHA-256 of the export by another way, such as a call. Then the client can check that the file did not change:

```bash
interpres-cli session verify interpres-20261225-093000.tar.zst
```

## Your part

- **The report does not diagnose.** Write your conclusion in `--comments`, or in your notes in Glossa. It appears under your name, apart from what was recorded.
- **Read it before you send it.** It can have passwords or data of the client. `--exclude received` leaves out what was received, and the report says so.
- Say what you could not check.

[Delivering a job](../field/delivery.md) has a text to go with it.
