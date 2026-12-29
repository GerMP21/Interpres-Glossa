<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Evidence for each requirement

Every P0 and P1 requirement of the PRD of 2026-12-23, with what proves it today and what is missing. Reviewed on 2026-12-25 for `field-605`. `docs/check` fails if a test named here does not exist.

- **Tested**: a test on fake buses, pseudoterminals or a virtual machine proves the whole requirement. Nothing of it depends on hardware.
- **Bench**: the software is written and tested, and the requirement still needs real hardware.
- **Phone**: the same, on the OnePlus 6.
- **Open**: something is missing, or it needs a decision by Germán.

**Nothing here has been accepted on real hardware.** A requirement marked **Bench** is not fulfilled.

## Bridges and protocols

| Requirement | State | Evidence | Missing |
|---|---|---|---|
| RF-01 Hotplug (P0) | Bench | `every_client_receives_the_same_changes`, `twenty_reconnections_do_not_affect_other_bridges`, `tests/vm/cases/3-hotplug` | Real unplugging |
| RF-02 Identity and limits (P0) | Bench | `bridges_are_listed_with_buses_and_limits`, `every_bridge_declares_the_limits_of_the_prd` | Real identifiers |
| RF-03 Impossible requests are refused (P0) | Tested | `requests_beyond_the_limits_are_rejected`, `combinations_beyond_the_bridge_are_rejected`, `a_voltage_that_the_bridge_does_not_support_is_refused` | |
| RF-04 Voltage before an output (P1) | Bench | `a_voltage_is_needed_and_compared_with_the_measured_one` | A real measurement that does not match |
| RF-10 I2C (P0) | Bench | `a_scan_finds_the_sensor_and_says_how`, `a_scan_and_a_read_are_returned_and_recorded`, `tests/vm/cases/4-i2c` | Real MCP2221, CP2112 and CH347 |
| RF-11 SPI and flash (P1) | Bench | `a_memory_answers_its_identity_and_content`, `a_known_memory_is_copied_and_compared` | A real memory |
| RF-12 UART (P0) | Bench | `every_byte_value_is_preserved_in_both_directions`, `the_speed_is_found_without_sending_anything`, `a_zero_is_evidence_only_if_somebody_counts` | Real cables |
| RF-13 GPIO and edges (P0) | Bench | `every_edge_arrives_and_is_recorded_with_its_losses`, `each_line_has_its_own_gaps`, `only_new_losses_of_the_bridge_count_and_without_a_number_of_edges`, `an_output_is_checked_by_reading_it`, `pins_with_other_functions_and_edges_are_refused`, `tests/vm/cases/5-gpio`, `tests/vm/cases/10-pico` | A known signal in a real Pico, compared with the logic analyzer. **Only the Pico announces edges.** With the other bridges Interpres refuses with the reason instead of inventing them by polling |
| RF-14 ADC in volts (P1) | Bench | `volts_are_the_raw_value_times_the_scale`, `volts_need_a_known_reference`, `the_converter_of_another_bridge_uses_its_own_facts` | A known voltage |
| RF-15 RS-232 (P0) | Bench | The same code as RF-12 | A real RS-232 cable |
| RF-16 Modbus RTU (P1) | Bench | `only_four_functions_exist`, `reading_asks_first_and_stops_when_another_master_speaks` | Real equipment |
| RF-17 CAN (P0) | Bench | `traffic_is_shown_recorded_and_summarized`, `tests/vm/cases/6-can` | A real adapter |
| RF-18 J1939 and ISOBUS (P1) | Bench | `j1939_is_the_same_live_and_in_a_recording`, `isobus_shows_who_is_heard` | A real machine |
| RF-19 BLE (P0) | Bench | `services_are_listed_and_only_what_is_readable_is_read`, `notifications_keep_their_order_and_reach_the_session` | A real device |
| RF-20 WiFi (P1) | Tested | `networks_with_the_same_name_are_separate_and_units_too`, `the_real_connection_is_the_same_after_a_scan` | The phone's radio |
| RF-21 UDP and TCP (P1) | Tested | `datagrams_are_whole_in_order_and_with_their_source`, `messages_reach_another_computer_and_return` | |
| RF-24 Logic analyzer (P1) | Bench | `a_known_signal_is_captured`, `sigrok_captures_and_opens_the_file`, `known_messages_are_found`, `a_trigger_has_its_own_limits` | A real FX2 |
| RF-30 Exact errors (P0) | Tested | `known_kernel_errors_have_their_own_code`, `a_time_limit_never_promises_an_outcome` | |
| RF-31 Everything is recorded (P0) | Tested | `the_intent_is_on_the_disk_before_the_write_happens`, `every_attempt_is_logged_once_with_its_result` | |
| RF-32 No values from incomplete data (P0) | Tested | `a_corrupted_response_has_no_registers`, `a_capture_that_starts_midway_shows_nothing_false`, `missing_or_empty_data_gives_no_values` | |
| RF-33 Chip profiles (P1) | Bench | `the_datasheet_example_gives_its_results`, `chips_without_an_identifier_say_that_they_are_not_confirmed` | A real chip of each kind |
| RF-34 Scripts (P1) | Tested | `the_scripts_of_the_guide_work`, `a_script_is_checked_first_and_stops_at_a_failure` | |

## API, permissions and safety

| Requirement | State | Evidence | Missing |
|---|---|---|---|
| API-01 D-Bus (P0) | Tested | `each_bus_has_an_object_with_the_interfaces_of_its_protocol` | |
| API-02 Fast data by socket (P0) | Tested | `records_survive_a_round_trip`, `a_slow_client_only_loses_its_own_data` | |
| API-03 Capabilities (P0) | Tested | `capabilities_say_the_bridge_the_limits_and_the_voltage_of_each_bus` | |
| API-04 Versions (P0) | Tested | `another_major_version_is_refused_before_any_operation` | |
| API-05 One client per bus (P0) | Tested | `a_bus_is_exclusive_and_freed_when_its_client_dies` | |
| API-06 WebSocket (P1) | Tested | `another_computer_sees_the_same`. Without axum and jsonrpsee: see the [roadmap](roadmap.md) | |
| SEG-01 Never root (P0) | Tested | `root_is_refused_with_the_right_user`, `tests/vm/cases/1-service` | |
| SEG-02 Only known bridges (P0) | Bench | `the_packaged_rules_match_the_table`, `tests/vm/cases/2-permissions` | Real bridges |
| SEG-03 Only `CAP_NET_ADMIN` (P0) | Tested | `tests/vm/cases/1-service`, and `tests/vm/guest/check-alpine-packages` for OpenRC | |
| SEG-04 polkit (P0) | Bench | `the_policy_defines_what_the_daemon_asks_for`, `a_declined_write_does_not_reach_the_bus` | A person confirming it on a desktop |
| SEG-05 Read-only by network (P1) | Tested | `pru_21_and_24_the_network_has_no_way_to_operate_anything` | |
| SEG-10 CAN only listens (P0) | Bench | `the_mode_is_confirmed_before_and_after_going_up` | PRU-20 |
| SEG-11 No code that sends (P0) | Tested | `nothing_in_the_code_can_send_a_frame`, `no_method_of_the_api_sends_frames`. Modbus reads send requests: [ADR 0010](adr/0010-modbus-reading-is-allowed-with-limits.md) | |
| SEG-12 Modbus never writes (P0) | Tested | `only_four_functions_exist` | |
| SEG-13 Isolation (P0) | **Open** | [Safety with machinery](safety.md), and a reminder in Glossa and the CLI | An [accepted adapter](field/adapters.md) |
| SEG-14 Record of writes (P0) | Tested | `every_attempt_is_logged_once_with_its_result`, `the_log_cannot_be_deleted_through_the_api` | |
| SEG-15 Warning about memories (P1) | Tested | `memories_need_their_own_confirmation` | |
| SEG-20 Overcurrent (P0) | Bench | `overcurrent_is_announced_recorded_and_remembered` | A real event |
| SEG-21 No internal bus (P0) | Phone | `nothing_internal_to_this_computer_is_accepted`, `tests/bench/check-internal-buses` | The buses of the phone |

## Glossa and the CLI

| Requirement | State | Evidence | Missing |
|---|---|---|---|
| GUI-01 Adaptive (P0) | Tested | `just screenshots`, in both sizes | |
| GUI-02 Only with a finger (P0) | Phone | Screens at the width of the phone | Hands on the phone |
| GUI-03 Writing looks different (P0) | Tested | `just screenshots` | |
| GUI-04 What failed and what to do (P0) | Tested | `every_error_has_its_own_text` | |
| GUI-05 Live log (P0) | Tested | `the_newest_rows_stay_in_order`, `losses_are_marked_where_they_happened` | |
| GUI-06 Waveform (P1) | Tested | `a_pulse_of_one_sample_is_seen_at_every_zoom` | |
| GUI-07 Renderer (P0) | Phone | `a_renderer_that_never_drew_is_not_used_again` | A measurement on the phone |
| GUI-08 Equivalent command (P1) | Tested | `a_copied_command_does_the_same_operation` | |
| GUI-09 Two languages (P1) | Tested | `nothing_is_untranslated` | |
| GUI-10 Accessible (P1) | **Open** | Names and keyboard, reviewed in the code | A session with a screen reader |
| CLI-01 Bus Pirate syntax (P0) | Tested | `valid_transfers`, `the_guide_is_true` | |
| CLI-02 Exit codes (P0) | Tested | `every_error_has_its_exit_code` | |
| CLI-03 JSON (P0) | Tested | `failures_have_a_stable_json_form` | |
| CLI-04 Same permissions (P0) | Tested | The daemon applies them: `the_first_write_of_each_client_and_session_is_confirmed` | |
| CLI-05 Remote (P1) | Tested | `another_computer_sees_the_same_and_operates_nothing` | |
| CLI-06 Completion and help (P1) | Tested | `completion_and_help_belong_to_the_bus` | |
| CLI-07 Scripts (P1) | Tested | `the_scripts_of_the_guide_work` | |

## Quality

| Requirement | State | Evidence | Missing |
|---|---|---|---|
| RNF-01 Measured speeds (P0) | Bench | `a_known_duration_is_measured`, `every_speed_is_unmeasured_until_the_bench_says_otherwise` | Every number |
| RNF-02 Fluid log (P0) | Phone | Bounded log and one change per frame | 30 frames per second, measured |
| RNF-03 No lost frames (P0) | Bench | `every_kind_of_frame_arrives_with_its_losses` | A real adapter at full load |
| RNF-04 Battery (P1) | Phone | | Everything |
| RNF-10 Unplugging (P0) | Bench | `unplugging_a_bridge_takes_its_bus_from_the_client` | Real unplugging |
| RNF-11 It returns after a crash (P0) | Tested | `a_killed_daemon_keeps_every_confirmed_record`, `tests/vm/cases/1-service` | |
| RNF-12 A stuck bus (P0) | Bench | `a_stuck_bus_does_not_affect_another` | A real device that holds the line |
| RNF-13 1,000 transactions (P0) | Bench | `an_error_ends_the_run_and_nothing_is_repeated` | The runs |
| RNF-20 Hardened service (P0) | Tested | `tests/vm/cases/1-service`. OpenRC has fewer barriers: [security](security.md) | |
| RNF-21 Network API off (P0) | Tested | `nothing_listens_until_the_user_shares`, `without_a_valid_token_nothing_is_said` | |
| RNF-22 No telemetry (P0) | Tested | `opens_no_network_socket` | |
| RNF-23 Audited dependencies (P0) | Tested | `just deny`, `just audit`, and `cargo auditable` in the packages | |
| RNF-24 Signed versions (P1) | **Open** | The same source gives the same package | Germán's key, and the first tag |
| RNF-30 Young crates behind our interfaces (P0) | Tested | Neither `sae-j1939-rs` nor `oxrok` is used. `just separation` | |
| RNF-31 Manual (P0) | Bench | The manual, with commands that a test checks: `every_command_of_the_manual_is_valid` | Measured limits |
| RNF-32 ADR (P1) | Tested | [`docs/adr`](adr/README.md) | |
| RNF-33 Release notes (P0) | Tested | [Release notes](release-notes.md) | The ones of each version |

## Tests that the PRD asks for

| Requirement | State | Evidence | Missing |
|---|---|---|---|
| PRU-01 to PRU-03 | Tested | `just check`, `just docker-test`, `just vm-test` | |
| PRU-04 aarch64 with musl | Tested | `just phone-test` | |
| PRU-05, PRU-06 | Tested | `just screenshots`; `tests/vm/cases/6-can` | |
| PRU-10, PRU-11, PRU-13 | Bench | [The bench](../tests/bench/README.md) | The bridges and the phone |
| PRU-12 Homelab (P1) | **Open** | | Whether Germán wants it |
| **PRU-20 No edge from the adapter** | **Bench. It blocks the release** | | A second node and the analyzer |
| PRU-21 Nobody can send | Tested, and pending on the bench | `no_method_of_the_api_sends_frames`, `pru_21_and_24_the_network_has_no_way_to_operate_anything` | The bench |
| PRU-22 An adapter without the mode | Tested, and pending on the bench | `an_adapter_without_the_mode_is_not_opened` | A real one |
| PRU-23 No internal bus | Tested on the PC, pending on the phone | `tests/bench/check-internal-buses` | The phone |
| PRU-24 Network API | Tested | `an_address_of_another_network_is_refused_with_a_valid_code` | |
| PRU-25 Every write is recorded | Tested, and pending on the bench | `every_attempt_is_logged_once_with_its_result` | The bench |

## What nobody decided yet

These depend on Germán, not on hardware:

1. **PRU-12**: whether the bench also runs by itself in the homelab.
