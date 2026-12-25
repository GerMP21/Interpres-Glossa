# Contributing

## Sign your commits

Contributions use the [Developer Certificate of Origin](https://developercertificate.org/), version 1.1. By signing, you state that you wrote the change or have the right to submit it under the license of the files that it changes. There is no other agreement to sign.

```bash
git commit --signoff
```

It adds a line such as `Signed-off-by: Your Name <you@example.com>`. Every commit of a pull request needs it, and a check rejects those without it.

## Do not copy code between licenses

Everything outside `kernel/` is MIT OR Apache-2.0, so nothing under the GPL or the LGPL can enter it.

1. **Never copy, translate or port code** from sigrok, Wireshark, flashrom, BlueZ, the kernel or any other GPL or LGPL project, not even a part. Whoever writes a decoder does not read theirs: write it only from specifications.
2. Add the document that you used to the [`SOURCES.md` of the decoders](crates/interpres-decoders/SOURCES.md) or to the [one of the other crates](crates/SOURCES.md), in the same change.
3. No dependency can be only under the GPL, the LGPL or the AGPL. `just deny` checks it.
4. sigrok only runs as a separate program, `sigrok-cli`, through arguments and pipes. Never link it, include it or run its decoders inside our programs.
5. `interpres-decoders` and `interpres-client` depend on no other crate of this repository, so that they are useful alone. `just separation` checks it, and also the rule about sigrok.
6. Never copy code from `kernel/` to the rest. What both need is written outside, where MIT permits its use in the kernel.

## Before you send a change

Run `just check`. Every new file needs an SPDX header with the license of its directory, as the [README](README.md#licenses) lists.

Changes that send anything to machinery, or that weaken a [safety rule](docs/security.md), are not accepted.
