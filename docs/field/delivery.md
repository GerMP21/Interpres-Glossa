<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Delivering a job

What the client receives, and the text that goes with it. The [authorization](../safety.md#authorization) is signed before the job, and this after it.

> These texts are examples, and were not reviewed by a lawyer. **Ask one about the paragraphs with §**, which speak of responsibility and data.

## What to deliver

1. The [report](../sessions.md#report-for-a-client), printed or as PDF, with your signature.
2. The [exported session](../sessions.md#export-a-session), in a USB stick or by another private way. Not by a public link.
3. Its SHA-256, **by another way**: in the signed report, or dictated by phone.

The client needs none of our programs. The report opens in any browser, and the session page says how to check and open the file with the usual tools of Linux.

```bash
interpres-cli session export 20270110-093000
interpres-cli session report 20270110-093000 --output report.html
```

## Your conclusion goes apart

The report says what was recorded: times, values, errors, losses and writes. **It does not say what is broken.** That is your conclusion, and you sign it. Do not write that the tool diagnosed something.

## Text

> **Work done on** ______ (date) **on** ______ (equipment, serial number) **for** ______.
>
> **What was connected:** ______ (adapter and its connector), only to listen / to listen and read.
>
> **What was recorded:** from ______ to ______. Lost data: ______. Writes: none / those of the attached list.
>
> **My conclusion:** ______
>
> **What I could not check:** ______
>
> **Files:** ______, with SHA-256 ______. If one byte of the file changes, that code changes too.
>
> § This work describes the equipment as it was on that date. It does not certify that it is safe or that it will keep working.
>
> § I keep a copy of the data until ______, only to answer questions about this job. I will not give it to others without your permission.
>
> Signatures, names and date: ______

## If something went wrong

Write it in the text, also if it was the fault of the tool: a lost connection, a value that did not match the panel, or that you had to use the second instrument. Then write it down for this project, without the data of the client.
