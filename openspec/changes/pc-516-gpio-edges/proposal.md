# Proposal

## Why

The PRD asks for GPIO edges (RF-13, P0), and it is still open because no bridge that Interpres knew could announce them. The Pico board can: it gives every edge in order and with its direction, and says when it lost some.

## What Changes

- Watch the edges of one or several lines, live and in a session: rising, falling or both.
- The losses of each place are counted and shown separately: in the board, in Linux and in a slow client.
- The time of an edge is presented as when it reached the computer, which is not when it happened.
- Bridges without edges still refuse, with the reason and the periodic reading.
- A way to watch them in the command line and in Glossa.

It does not measure frequency nor pulse width: the times are not good enough, and the logic analyzer exists for that. It does not add debouncing nor pull resistors.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gpio-control`: delivering edges, their losses and their times. This capability comes from `pc-012`, which is not archived yet.
- `glossa-gpio-adc`: watching edges.

## Impact

- The GPIO service, the live data (a new kind of record), the published format of the sessions, the report, the CLI and Glossa.
- **BREAKING** `WatchEdges` of the D-Bus API receives several lines and which edges, and gives a stream. Nothing was released.
- Closes RF-13 in `docs/requirements.md`, except its bench.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-012, pc-101, pc-203, pc-214, pc-515
- PRD references: RF-13
