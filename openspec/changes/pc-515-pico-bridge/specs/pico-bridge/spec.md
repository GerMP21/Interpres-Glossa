# Spec Delta

## Purpose

Offers the Raspberry Pi Pico with the firmware Pico USB I/O Board as one experimental bridge, and makes its limits, its pins and what is missing explicit.

## ADDED Requirements

### Requirement: One bridge

The daemon SHALL show the board as one bridge, with every bus that its firmware and its drivers offer.

#### Scenario: Complete board

- **WHEN** the board is connected with its module, its second I2C bus and two more SPI chips turned on, and the flag is on
- **THEN** one bridge appears with two I2C buses, three SPI buses, four serial ports, GPIO and ADC

#### Scenario: What is off

- **WHEN** nobody turned on the second I2C bus
- **THEN** it does not appear, and the limits of the bridge say who can turn it on

### Requirement: Off by default

The daemon MUST NOT open any bus of the board unless the flag `pico` is on, and SHALL show the board without buses and with the way to turn it on.

#### Scenario: Flag off

- **WHEN** the board is connected and the flag is off
- **THEN** it is listed without buses, and says which line to write in the configuration

### Requirement: Experimental notice

While no bench acceptance exists, the system MUST say that the board was never tested on the bench, wherever its limits are shown.

#### Scenario: Limits of the board

- **WHEN** a user asks for the limits of the board
- **THEN** the first one is that notice, and every speed is `unmeasured`

### Requirement: Missing module

The daemon SHALL offer only the serial ports when the module of the board is missing, and SHALL say which driver each other bus needs.

#### Scenario: Only the drivers of Linux

- **WHEN** the board has the generic drivers of Linux
- **THEN** I2C, GPIO, ADC and SPI are not offered, and the limits name the module

### Requirement: Old firmware

The daemon MUST reject the board if its firmware is older than 0.15.

#### Scenario: Version 0.14

- **WHEN** a board with version 0.14 is connected
- **THEN** it is listed with both versions, and its buses are rejected

### Requirement: Only 3.3 V

The daemon MUST reject any declared voltage other than 3.3 V for the board.

#### Scenario: Circuit of 5 V

- **WHEN** the user declares 5 V
- **THEN** it is rejected before anything is sent

### Requirement: Pins of other buses

The daemon MUST NOT offer as GPIO the pins of the I2C, SPI and serial ports that the board always has, nor the ones that the Pico uses for itself.

#### Scenario: Pin of SPI

- **WHEN** a client asks for line 18
- **THEN** it is rejected saying that it belongs to SPI, although the kernel would give it

#### Scenario: Pin of a serial port

- **WHEN** a client asks for line 8
- **THEN** it is rejected, because the serial port would open and move nothing without any error

### Requirement: Pin that is only an output

The daemon SHALL say which GPIO lines of the board can never be inputs. When one is released it MUST go low, and the session SHALL record it as low and not as an input.

#### Scenario: LED of the board

- **WHEN** a client turns on line 25 and then leaves
- **THEN** the line is low
- **AND** the session does not say that it is an input

### Requirement: Nothing with a false name

The daemon MUST NOT offer the port of the logic analyzer as a serial port, nor the GPIO chip that Linux makes from the PWM channels as GPIO.

#### Scenario: Last serial port

- **WHEN** the board is connected
- **THEN** four serial ports appear, and the fifth node is not one of them

#### Scenario: Two GPIO chips

- **WHEN** the kernel shows two GPIO chips for the board
- **THEN** only the one with the real lines is offered

### Requirement: Unknown result on SPI

After a timeout of an SPI transfer, the daemon MUST report the result as unknown and MUST reject more SPI transfers until the board is connected again, because a late answer could be taken as the next one.

#### Scenario: Late answer

- **WHEN** an SPI transfer of the board ends with a timeout and the client asks for another one
- **THEN** the second one is rejected with that reason, and the other buses still work
