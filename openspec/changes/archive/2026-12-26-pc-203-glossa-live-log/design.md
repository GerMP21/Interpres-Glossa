# Design

## Context

The research found that `GtkColumnView` stutters with thousands of rows. This laptop has an integrated UHD 620 and does not predict the phone's result.

## Goals / Non-Goals

**Goals:**

- Make cost depend on visible rows, not received records.

**Non-Goals:**

- Fixing the phone's target, which is measured on the phone.

## Decisions

### Custom `GListModel` over a circular buffer

One change notification per frame. Inserting each record in `GListStore` was rejected because of its cost.

The newest rows up to the limit always stay. Old rows leave in groups of a tenth of the limit: on this PC, removing them at each frame dropped the view from 60 to 10 frames per second, because GTK creates its row widgets again.

### One monospace label per row

Columns are formatted text. It loses resizable columns and gains performance.

### Search in a separate result

Filtering does not rebuild the live model on each keystroke.

## Risks / Trade-offs

- [Removing old rows shifts the position] → Use stable sequence numbers and test the scroll anchor.

## Measurements

On 2026-12-23, in a compositor without a screen on this laptop: 60 seconds of 8,000 rows per second, 480,000 in total.

| Renderer | Average | Worst second | Lost | Memory |
|---|---|---|---|---|
| `gl` | 56 frames/s | 37 | 0 | 175 to 198 MB |
| `vulkan` | 56 frames/s | 45 | 0 | 103 to 108 MB |

The first second is not counted: it includes the start of the renderer, with 22 and 24 frames. Repeat it with `GSK_RENDERER=gl LOAD_SECONDS=60 cargo test -p glossa --test ui -- log_is_smooth`. A real screen and the phone are not measured.
