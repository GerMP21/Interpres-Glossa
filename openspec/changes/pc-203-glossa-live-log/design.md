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

### One monospace label per row

Columns are formatted text. It loses resizable columns and gains performance.

### Search in a separate result

Filtering does not rebuild the live model on each keystroke.

## Risks / Trade-offs

- [Removing old rows shifts the position] → Use stable sequence numbers and test the scroll anchor.
