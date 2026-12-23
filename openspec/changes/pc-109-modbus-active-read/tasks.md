# Tasks

## 1. Safety

- [ ] 1.1 Implement the closed function type; verify that functions 05, 06, 15, 16 and unknown codes cannot be built or requested.
- [ ] 1.2 Implement prior listening and suspension; verify a present, late and absent master.
- [ ] 1.3 Add confirmation; verify that denying it leaves zero bytes sent.

## 2. Reading

- [ ] 2.1 Implement reads and validation; verify against a simulated device with exceptions, delays and corrupt responses.
- [ ] 2.2 Implement maps with units; verify integer, signed, scaled and both word orders.

## 3. Client

- [ ] 3.1 Add `modbus read`; verify readable and JSON output.
- [ ] 3.2 Update `docs/protocols/modbus.md` with the difference between listening and reading; verify it states that reading transmits.
