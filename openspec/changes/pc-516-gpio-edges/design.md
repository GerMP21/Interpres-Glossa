# Design

## Context

See `proposal.md` for the reasons. `WatchEdges` exists and always refuses, with the text `no_edges` of each bridge. `gpiocdev` 0.8 already reads edges, and the live data of `pc-101` carries numbered records to several clients and to the disk.

Facts of the board, from its `INTEGRATION.md` at `a287892`:

- The board keeps 1024 edges and its driver as many more. The file `edges_lost` of the GPIO device counts **how many times** there was no room. It has no line and no number of edges.
- The board only says that it lost some with the next edge that arrives.
- Linux keeps 16 edges for each line unless the program asks for more, 1024 at most, and drops the oldest ones. `line_seqno` has a gap then.
- Linux writes the time when the edge reaches it.

## Goals / Non-Goals

**Goals:**

- Every loss has its place and its unit: edges or times.
- One path for live data and recordings.

**Non-Goals:**

- Measuring time.
- Changing what the line has connected: no pulls, no debouncing.

## Decisions

### Edges are a fact of the bridge

`no_edges` becomes an enumeration: a reason why there are none, or the name of the file that counts the losses. A bridge cannot be added with edges and without saying where it counts its losses. `gpio-dln2`, the driver of Linux for this board, joins edges and gives wrong directions in silence. It is never used, because `pc-515` requires `pico-gpio`.

### One request for all the lines

`WatchEdges` receives the lines and which edges, and gives a stream. One request to the kernel has all the lines, so their order is the one of the kernel (`seqno`), and `line_seqno` shows the gaps of each one. It asks for a buffer of 1024 events. The lines are inputs while the stream is open. A line that is an output of the client is refused, since watching would release it.

`StopEdges` ends it and leaves the other outputs of the client as they are, which releasing the bus would not. `CheckEdges` says whether a bus can be watched, so that Glossa offers it only then. The session has the start, with the lines, as `gpio.watch`, and the end, with the totals and the hash of `flancos-N.csv`, as `gpio.edges`. GPIO buses also publish the interface `Stream`, for a second program that looks.

Watching needs no permission to write, like reading a level: the line does not drive the circuit. The notice of the pull-down of `pc-515` applies.

### A new kind of live record

`Edges`: line, direction, arrival time, and lost edges of that line before it. A record without an edge says that `edges_lost` grew, and by how many times. The daemon reads that file at the start, after each group of edges, once per second and at the end, and only counts the difference. A slow client has its own losses, as in every stream.

Reusing `Messages` with JSON inside was rejected: the published format could not describe it.

### Commands

`gpio watch <bus> <line>... [--edge rising|falling|both]`, with `--json` and `--seconds`, the name that every other command uses. In scripts and in the interactive syntax, `watch <line>... [rising|falling|both] <time>` gives only the totals, for up to 60 seconds, because one line of a script has one answer. The periodic reading keeps `--every` and is never called edges.

### What the report says

Number of edges of each line and direction, the three losses, and the notice about the last ones. No frequency, although it is easy to calculate and somebody will ask: the times come from USB messages.

### How it is tested

`gpio-sim` in the VM gives real edges of the kernel, also with a full buffer, by not reading for a moment. The emulator of `pc-515` gives a line that changes every 2 ms and one hundred pulses at once, and makes `edges_lost` grow.

## Risks / Trade-offs

- [`edges_lost` says neither the line nor the number] → Shown as "times", for all the lines, also the ones that other programs watch.
- [A burst at the very end can hide its loss] → The notice is always there. Asking for the level at the end does not help, because the board only reports with an edge.
- [An input that changes without stopping fills the disk] → The limits of `pc-101` and the check of free space already apply; the test includes a line that never stops.

## Migration Plan

The published format gets a new kind of file, and old sessions do not change. The daemon and its clients are updated together.
