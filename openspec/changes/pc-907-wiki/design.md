# Design

## Context

See `proposal.md` for the reasons. What was found on 2026-12-25:

- `docs/` has the manual, made by mdBook from `docs/SUMMARY.md`. `docs/check` verifies its links, that no page is orphaned, and that pages about machinery start with the safety guide.
- The wiki exists, with branch `master` and one `Home.md` that has GitHub's default text.
- A wiki identifies a page by its file name, without folders. The manual repeats some: `api.md`, `can.md`, `cli.md`, `modbus.md` and `README.md`.
- GitHub says that search engines only index a wiki when its repository has 500 stars and public editing is off.
- `crates/glossa/tests/screenshots` has a reference picture of every screen, 12 MB in total, compared by a test.
- Nothing was accepted on real hardware.

## Goals / Non-Goals

**Goals:**

- Somebody who has never heard of the project knows in five minutes whether it is useful with what they have.
- One source for the manual and the wiki.
- No page promises more than what was tested.

**Non-Goals:**

- To repeat what the protocol pages already say. The new pages summarize and link.
- To publish automatically.

## Decisions

### The source is `docs/`, and the wiki is a generated copy

A wiki edited by hand would become a second manual, outside the review and the checks of the repository. Everything is written in `docs/` and generated from there. Public editing stays off, which is GitHub's default. Alternative: write in the wiki directly, which is quicker the first day and wrong within a month.

### A small generator of our own

`docs/make-wiki`, in Python with only the standard library, like `docs/check`. It reads `docs/SUMMARY.md`, so what is in the manual is in the wiki, in the same order. It:

1. Gives each page one unique name, taken from its title in the summary, such as `CAN` and `Example-CAN`. Two equal names are an error.
2. Rewrites the links between pages, with their anchors. A link to a file that is not in the manual becomes a link to the repository.
3. Copies the pictures that the pages use.
4. Writes `Home.md`, `_Sidebar.md` with the sections of the summary, and `_Footer.md`, which says that the page is generated, where its source is, and its license.
5. Fails if a link of the result leads nowhere.

Alternative: mdBook, which makes HTML and not wiki pages.

### Germán publishes

`just wiki` writes to `target/wiki`, a clone of the wiki, and shows what changed. It never commits or sends. CI does not publish either: that would need a credential with permission to write, in a public repository.

### Only the generator's files are replaced

The clone may have pages that somebody wrote on GitHub. The generator writes a list of its files, and only removes the ones in the previous list. If a page that it did not write exists, it stops and names it. `Home.md` is the exception the first time, and only while it has GitHub's default text.

### Pages that answer by equipment

| Equipment | What works |
|---|---|
| Nothing connected | Bluetooth LE and WiFi, if the computer has them; UDP and TCP; past sessions, reports and scripts; remote viewing, which is off by default |
| A USB cable | Also the serial console of a board whose own USB chip is in the list: FTDI, CP210x, CH340 or MaxLinear |
| A bridge such as the MCP2221 | Also I2C, GPIO, voltages and UART |
| Something specific | SPI (CH341A, or CH347 experimental), CAN, RS-485 for Modbus, logic analyzer, infrared |

A cable alone gives no I2C, SPI, GPIO or CAN, and the page says so first. It also says that boards with another USB chip do not appear, such as an original Arduino Uno or those that use the USB of the microcontroller itself.

### Facts come from the code where possible

`docs/check` compares the new pages with what already exists: the chips named for the USB cable with `docs/bridges.md`, the features called off by default with `packaging/config/flags.toml`, and each `interpres-cli` command with `docs/reference/cli.md`.

### What was not tested is said at the start

`Home` and "What was tested" say that nothing was accepted on real hardware, and which parts were only simulated. The footer of every wiki page links there. When the bench accepts something, that page changes in the same change.

### Pictures are copies, checked against the reference

`docs/images/` has only the pictures that a page uses, in English. mdBook cannot take files from outside `docs/`. A check fails if one is not identical to its reference in `crates/glossa/tests/screenshots`, so a picture cannot show an old screen.

### Diagrams in text

ASCII, as in the rest of the project. They work in the manual without a network, in the wiki and in a terminal.

### English

It is the project's language. A translation would be another set of pages to maintain, and is a separate decision.

## Risks / Trade-offs

- [The wiki falls behind the manual] → The footer has the commit that it came from, and publishing it is a step of each release.
- [People do not find it by searching] → `README.md` links to it. If that is not enough, the same pages can be published with GitHub Pages.
- [A reader connects something dangerous after a quick recipe] → Recipes about machinery start with the safety guide, and the ones that write say which voltage to check. `docs/check` verifies the first.
- [Strangers take the pages as a promise] → The state is in `Home` and in every footer.
- [Many pages, and nobody reads them] → One question per page, and links instead of repeated text.
