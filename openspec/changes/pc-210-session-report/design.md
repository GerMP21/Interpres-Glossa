# Design

## Context

Data comes from analyzed equipment and may be hostile. HTML can be printed to PDF from any browser.

## Goals / Non-Goals

**Goals:**

- One file any client can open.

**Non-Goals:**

- Digital signatures, invoices or automatic diagnosis.

## Decisions

### HTML with print styles

Generating PDF directly would add a large dependency. The phone browser can also open it.

### Summary first, detail as an appendix

Long sessions include counts and selected excerpts; the full record stays in the export.

### Language chosen per report

English or Spanish, independent of the interface language.

### Written from the exported file

The generator is in `interpres-api` and reads the same package that the client receives. So the hash in the report is that of the file, an altered package gives no report, and it also works without the daemon.

### The browser is the preview

An engine to show HTML inside Glossa would be a large dependency. The preview is a private file in the runtime directory, which is deleted when the page closes.

### Failures cannot be excluded

The summary, the failures and the losses are always there. Modbus requests are counted apart from the writes, because they transmit but do not change anything.

## Risks / Trade-offs

- [The report exposes sensitive data] → Preview before saving and allow sections to be excluded, stating that they were excluded.
