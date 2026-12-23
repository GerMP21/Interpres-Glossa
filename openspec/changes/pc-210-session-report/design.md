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

## Risks / Trade-offs

- [The report exposes sensitive data] → Preview before saving and allow sections to be excluded, stating that they were excluded.
