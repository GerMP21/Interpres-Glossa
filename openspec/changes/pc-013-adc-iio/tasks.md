# Tasks

## 1. Engine

- [x] 1.1 Implement reading and scaling; verify with a sample IIO tree, including a missing scale.
- [x] 1.2 Detect pin function and saturation; verify each case with simulated data.

## 2. Client

- [x] 2.1 Add `adc read`; verify JSON includes raw value, scale, reference and warnings.
- [x] 2.2 Write `docs/protocols/adc.md` with the chip's voltage limit and pin conflict; verify no accuracy is presented as measured.
