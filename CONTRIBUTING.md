# Contributing

## Sign your commits

Contributions use the [Developer Certificate of Origin](https://developercertificate.org/), version 1.1. By signing, you state that you wrote the change or have the right to submit it under the license of the files that it changes. There is no other agreement to sign.

```bash
git commit --signoff
```

It adds a line such as `Signed-off-by: Your Name <you@example.com>`. Every commit of a pull request needs it, and a check rejects those without it.

## Do not copy code between licenses

1. **Write decoders only from specifications.** Never read, translate or port the code of sigrok or Wireshark, not even a part. Their licenses do not allow it in `interpres-decoders`.
2. Add the document that you used to [`SOURCES.md`](crates/interpres-decoders/SOURCES.md), in the same change.
3. `interpres-decoders` and `interpres-client` cannot depend on anything under the GPL or the LGPL, nor on another crate of this repository. `just deny` checks it.
4. Never copy code between `kernel/` and the rest, in either direction.

## Before you send a change

Run `just check`. Every new file needs an SPDX header with the license of its directory, as the [README](README.md#licenses) lists.

Changes that send anything to machinery, or that weaken a [safety rule](docs/security.md), are not accepted.
