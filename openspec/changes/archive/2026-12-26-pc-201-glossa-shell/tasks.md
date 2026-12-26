# Tasks

## 1. Shell

- [x] 1.1 Create window, navigation and breakpoints; verify screenshots at 360 and 1200 pixels in a headless compositor.
- [x] 1.2 Add connection and version states; verify with the daemon stopped, restarted and incompatible.
- [x] 1.3 Create the shared error component; verify it with every `interpres-api` error.

## 2. Language and launcher

- [x] 2.1 Configure gettext and both languages; verify a test finds untranslated strings.
- [x] 2.2 Add launcher and `GSK_RENDERER` setting; verify it starts with `ngl`, `vulkan` and `cairo`, recording any that this PC does not support. All three start; GTK 4.24 calls `ngl` `gl`.

## 3. Match the PRD of 2026-12-23

- [x] 3.1 Add the settings place to the bus page, with the voltage; verify at 360 and 1200 pixels, on resizing, by keyboard and with 200 percent text.
