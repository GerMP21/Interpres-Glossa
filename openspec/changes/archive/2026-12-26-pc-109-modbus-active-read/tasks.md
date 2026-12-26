# Tasks

## 1. Safety

- [x] 1.1 Implement the closed function type; verify that functions 05, 06, 15, 16 and unknown codes cannot be built or requested.
- [x] 1.2 Implement prior listening and suspension; verify a present, late and absent master.
- [x] 1.3 Add confirmation; verify that denying it leaves zero bytes sent.

## 2. Reading

- [x] 2.1 Implement reads and validation; verify against a simulated device with exceptions, delays and corrupt responses.
- [x] 2.2 Implement maps with units; verify integer, signed, scaled and both word orders.

## 3. Client

- [x] 3.1 Add `modbus read`; verify readable and JSON output.
- [x] 3.2 Update `docs/protocols/modbus.md` with the difference between listening and reading; verify it states that reading transmits.
