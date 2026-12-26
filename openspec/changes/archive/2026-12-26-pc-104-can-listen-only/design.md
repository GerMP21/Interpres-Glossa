# Design

## Context

`vcan` does not offer listen-only mode, so it must be rejected in release builds. It is still needed to test reception.

## Goals / Non-Goals

**Goals:**

- Make transmission impossible through the product's normal paths.

**Non-Goals:**

- Protecting against another privileged program on the same PC.

## Decisions

### Two independent barriers

Controller mode and a receive-only wrapper that does not expose the library's write function. Neither replaces the other.

### Confirm by reading back from the kernel

Accepting the configuration request is not enough; query the active mode before and after bringing it up.

### No exception for `vcan`

`vcan` announces no modes, so it is refused like any adapter without them, and it does not hang from a USB bridge. There is no exception for tests: they use a fake interface that answers like the kernel. The real netlink exchange is checked in `pc-900`.

### `socketcan` for netlink, and our own reading

The crate reads back the active and the supported modes. It can also send, so only `can/kernel.rs` may use it, it keeps a bare descriptor, and a test reads the code looking for calls that send. Reading uses `recvmsg` from `nix`, because the crate does not give the frames that the kernel discarded.

### Confirm the mode again while listening

Twice per second. The mode cannot change while the interface is up, so another program would have to bring it down first, which also ends the capture.

### Capability only for the daemon

`CAP_NET_ADMIN` is assigned by the unit, with no setuid helper.

## Risks / Trade-offs

- [The adapter announces the mode but does not honor it] → PRU-20 checks each supported model with an external analyzer.
- [Wrong bit rate] → In listen-only it does not disturb the bus; report errors and do not guess the speed.
