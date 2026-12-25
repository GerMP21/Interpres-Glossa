# Tasks

## 1. Before it arrives

- [x] 1.1 Write the guide with parts, steps and what each result means; verify each command against Nura's current documentation. *`docs/phone/first-day.md`, with the page of Nura behind each command.*
- [ ] 1.2 Choose with Germán the phone and two hubs with USB-PD to try; verify that the seller confirms that the bootloader can be unlocked.

## 2. First day

- [ ] 2.1 Unlock and install Nura; verify that it starts, and record its version.
- [ ] 2.2 Connect an MCP2221 through each powered hub; verify with `lsusb` and its serial port, and record the hub, the role and the voltage measured.
- [ ] 2.3 Record the kernel version and configuration, and compare them with the PRD's table; verify which options are missing.
- [ ] 2.4 Scan BLE with `bluetoothctl` and check whether an NFC device exists; verify and record both.

## 3. Decision

- [ ] 3.1 Write the report and update the roadmap's risks; verify with Germán whether the phone stage continues.
