# Tasks

## 1. Options

- [x] 1.1 Compare the PRD's list with the current configuration; verify each symbol in that version's Kconfig. *Against 7.1-rc1 and 7.3.7, in `kernel/oneplus6/README.md`.*
- [x] 1.2 Write the fragment for our own package; verify that the kernel's own tools accept every option and that nothing else changes without being listed. *`merge_config.sh` and `olddefconfig` on 7.3.7: 31 present, 0 missing.*
- [ ] 1.3 Germán decides whether he writes a request to Nura himself; verify that the decision is in the roadmap, and that nothing made with AI is sent.

## 2. Backup

- [ ] 2.1 Create the package with another name; verify that it compiles for aarch64 and contains every option.
- [ ] 2.2 Install it on the phone; verify that it starts, can go back to the previous kernel, and loads each module.
- [ ] 2.3 Connect each MVP bridge through the powered hub; verify that its nodes appear.
