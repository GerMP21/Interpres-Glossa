# Glossa

Glossa is the graphical application. It asks [Interpres](security.md) for everything and never opens the hardware itself. Nothing in this guide has been accepted on real hardware yet.

## First steps

1. Start Glossa from the application menu, or with `glossa`. If it says **Interpres is not running**, start the service. Glossa connects by itself.
2. Connect a USB bridge. It appears under **Equipment** with its buses. If it does not, check that it is one of the [supported bridges](bridges.md).
3. Choose a bus. If you do not know which one you need, use **Choose by protocol**: it lists the buses that can do it, or says which bridge is missing or which function is off.
4. If you are going to write, measure the voltage of the circuit and press **Declare…**. Choosing it does not change the voltage of the bridge; it is what the daemon checks and records.

Glossa takes a bus when you first use it and gives it back when you open something else. While it has the bus, no other program can operate it.

The settings of the bus have the voltage and what each protocol needs, such as the speed. They are beside the content in a wide window. In a narrow one, the bar at the bottom says the voltage and what is chosen, and opens them.

### What the voltage says

| Text | Meaning |
|---|---|
| Unknown | Nobody declared it. Writes are refused |
| Declared, not measured | You declared it and the bridge cannot measure it |
| Declared and measured | The bridge measures about the same |
| Declared, but the bridge measures another | Check the circuit before you write |

The declaration ends when the bus is given back or the daemon restarts.

## I2C

To find a sensor and read it:

1. Open the I2C bus and press **Scan the bus**. It sends a short message to every address, which changes the state of some devices.
2. The map shows each address: `●` present, `–` no answer, `!` error, `?` not scanned, `K` in use by the kernel. **Only the present ones** hides the rest.
3. Press an address to use it below.
4. If the chip is in **Known chips**, press **Read values**. Press a value to see the bytes it comes from. Some chips need one write to measure, and Glossa asks first. Press the name of one with settings to say what it cannot know, such as the shunt resistor of an INA219. **The chip is not confirmed** means that it has no identifier, so another one could have answered: [what is checked](chip-profiles.md#chips-without-an-identifier).

   ![The values of an INA219 in a narrow window, with the notice that the chip is not confirmed](images/sessions-i2c-chip-360.png)
5. For any other, write the register and how many bytes you want, and press **Read from the device**.

To write, choose **Write**. Its button has a pencil and another colour. The line above the keypad shows the exact address, register and bytes. Then:

- If the voltage is not declared, Glossa asks for it.
- The system asks for its own [confirmation](security.md). It needs a polkit agent, which most desktops start by themselves.
- If the address is usual for memories, Glossa asks again, because the content is replaced.

**History**, below, has what you did on this page: the time, the message and its result, or its error. Press one to fill the form with it. **Nothing is sent until you press the button again.** It is of this page only; the [session](#sessions) keeps everything.

An address has 7 bits, from `08` to `77`. A register with one or two digits is sent as one byte, and with three or four, as two. More about [I2C](protocols/i2c.md).

## SPI

SPI has two parts: a guided copy of a flash memory and a console. A bridge that says **Experimental** was never tested on our bench, so check its results with another tool.

### Copy a flash memory

1. **Turn the equipment off** and disconnect its battery. Look for the voltage of the memory in its datasheet: a 1.8 V memory cannot be used with these bridges.
2. Place the clip. Pin 1 has a mark.
3. Press **Identify the memory** and say the voltage that you measured. With some programmers Glossa also asks whether you measured their signals, because they can be of 5 V. The answer is only for that voltage and while the page is open.
4. Glossa shows the manufacturer, the capacity and where it comes from. If the capacity is not known, choose the one of the datasheet: nobody guesses it.
5. Press **Copy the memory**. The progress has the bytes and, when there is enough of it, how long the rest takes. The screen can turn off. If you go back, it continues, and the same bus shows it again. If you open something else or close Glossa, the copy ends there.

| Result | What to do |
|---|---|
| Verified copy | Two readings were the same |
| Copy without verification | Copy it again with **Read it twice and compare** |
| UNRELIABLE copy | Two readings were different. Do not use it. Check the clip and copy it again |
| PARTIAL copy | Only a part of the memory is in the file |

The file and its SHA-256 are in the [session](#sessions). Every attempt has its own file. Glossa cannot erase or program a memory here. If nothing answers, check the clip, its orientation and the voltage; the memory is not necessarily faulty.

### Console

It sends the bytes that you write and shows what arrives. With **Then read** it keeps the clock working and shows only the bytes of that part. A chip can take any byte as an order to write or erase, so every transfer counts as a write: it needs the voltage and the confirmation. The mode, the clock and the level that selects the chip are in the settings of the bus. More about [SPI](protocols/spi.md).

## Logic analyzer

It records when each line of a circuit is high or low, shows the signals, decodes them and measures times. The [guide of the analyzer](protocols/logic-analyzer.md) says which ones work and how to choose the rate.

1. Connect the GND of the analyzer first, and then its channels. Its inputs are for 3.3 V or 5 V, and only for 3.3 V in a Raspberry Pi Pico.
2. Press **Prepare the analyzer**. The first time after connecting it, an FX2 receives its firmware, which takes some seconds.
3. Choose the samples per second, the time and the channels, and press **Capture**. Glossa asks for the voltage of the circuit. You can stop the capture, and what arrived stays.
   With a Raspberry Pi Pico, **Wait for some levels** starts it only when the chosen channels have the [chosen levels](protocols/logic-analyzer.md#wait-for-some-levels). Nothing arrives until it ends, so Glossa shows the time and not a percentage.
4. The signals appear when the capture ends. A filled part means that the signal changes more often than what fits there, even once: zoom in to see it.

| To | By touch | Mouse | Keyboard, on the signals |
|---|---|---|---|
| Move | Drag | Drag, or wheel with Shift | Left and right, Home, End |
| Zoom | Pinch | Wheel with Ctrl | + and −, 0 for all |
| Place a cursor | Tap | Click | Shift with left and right |

**A** and **B** choose which cursor moves. A tap next to a change of the signal goes to the change. With both cursors, Glossa shows the time between them, and the frequency if that is one period. A capture cannot say more than its rate: the text has the resolution, and between which frequencies the real one is.

**Decode** finds the messages of I2C, SPI or UART. Choose the channel of each line first. The marks are below the signals, each one over its samples:

| Mark | Meaning |
|---|---|
| `S`, `Sr`, `P` | Start, repeated start and stop of I2C |
| `50 W`, `50 R` | Address, and whether it is written or read |
| `A`, `N` | Acknowledged or not |
| `9F/EF` | A word of SPI: MOSI/MISO |
| `…` | A piece of a message that is not whole |
| Red, with `!` | It has a problem |
| `?` at the end | Doubtful, because the capture may have started in the middle of a message |

The list has the first 50 problems, and the arrows go through all of them. If the result says **NOT RELIABLE**, capture again with a higher rate.

A capture that says **INCOMPLETE** has no gaps, but it ends before what you asked, and the reason is there. The file `captura-N.sr` is in the [session](#sessions) and has every sample. Glossa shows up to 256 million samples of 8 channels, or 128 million of 16, and says so if there are more.

## Radio spectrum

It measures how strong the radio is at each frequency, with an RTL-SDR receiver. It only receives. The [guide of the receiver](protocols/radio.md) says what its levels mean.

1. Connect the antenna and press **Prepare the receiver**. Glossa says its tuner and which frequencies it reaches.
2. Choose what to look at. A range that the tuner does not reach cannot be chosen. **Another range** takes any other, up to 100 MHz wide.
3. Press **Start**. **Stop** ends it before its time, and what was measured stays.

| On the chart | Meaning |
|---|---|
| Thick line | The last sweep |
| Thin line | The highest level of each frequency, without the first sweep |
| Triangle with `?` | The receiver itself can have produced what is there |
| Below | The last 600 sweeps, with the newest at the top. Lighter is stronger. If there is no room for all, each line has the highest of several, so a short signal does not disappear |

Tap the chart to read a frequency, or use the arrows, Page Up, Page Down, Home and End. **Frequencies that stood out** has the strongest ones as text; press one to see it on the chart.

If Glossa is late, it says how many sweeps it did not draw. The file `espectro-N.csv` of the [session](#sessions) has all of them.

## Radio sensors

It shows what wireless thermometers, weather stations, tires and other known sensors send, with the same receiver. It only receives.

1. Press **Prepare the receiver**, and choose the frequency. The ones that the tuner does not reach are not there.
2. Press **Start** and wait: many sensors transmit only every few minutes.
3. Turn on **Save** in the row of each sensor of yours. **Nothing is saved until you do it**, and what it sent before is not saved.

Each sensor has one row, with its last values, how long ago they arrived, its battery, whether its message has a check, and whether it is saved. **Unverified** means that nothing proves that the values arrived well.

Remote controls, keys and alarms are only counted, without their code. The list has up to 100 sensors: when there are more, the ones heard the longest ago leave it, but never the ones that you save. The next reception starts without any chosen sensor, because an identifier can change with the battery.

## LoRa sensors

It shows what the nodes of a Meshtastic mesh measure, through a board connected to a serial port. It is in **Choose by protocol**, since any serial port could have a board. Read [its page](protocols/lora.md) first, above all what it says about the antenna and the region.

1. Check that the port is the one of the board, and press **Look at the board**. It can take up to 20 seconds. If something else is there, Glossa says that it did not answer and releases the port.
2. Read the notice. It says whether the board **transmits by itself**, and stays there while you receive. Glossa cannot turn that off, but says how to.
3. Choose the time and press **Start**. The nodes usually send every 30 minutes, so the list can be empty for long, and says for how long it has listened.
4. Turn on **Save** in the row of each node of yours. **Nothing is saved until you do it.**

Each node has one row, with its last values, how long ago they arrived and how: directly, or repeated by other nodes. In that case the signal is only the one of the last node. The rest of the traffic of the mesh is only counted, and its content is never shown.

If the board restarts or is disconnected, the reception ends as **INCOMPLETE**, and nothing starts again by itself.

## GPIO

Each line shows its direction and its level, as the daemon read them. Press a line to see its options; that changes nothing by itself.

- **Use as an output**, **Low** or **High**: the line becomes an output with that level. The text changes only after the daemon confirms it.
- **Watch**, with an adapter that does not announce edges: reads the line every 50 ms and lists the changes. Shorter changes are lost.
- **Watch its edges**, with a [Raspberry Pi Pico](pico.md): chooses the line. Below the lines, **Watch the edges** starts with all the chosen ones, and lists [every change](protocols/gpio.md#watch-every-edge) in order. Where something was lost there is a mark, and the total of each kind of loss stays over the list. Meanwhile the lines cannot be changed.

While a line is an output, a notice stays at the bottom of the window with **Release all**, even if you open something else. Releasing, or closing Glossa, turns the lines into inputs. If the daemon or the bridge disappears, the notice says that the outputs may still be active.

**Do not use this for anything that is dangerous if it stays on.** Read [how to control a relay](protocols/gpio.md#control-a-relay) before you connect one.

## Analog inputs

The page reads each channel once per second while you look at it. Below the volts are the raw value, the reference and the warnings. If it says **volts unknown**, measure the supply of the bridge and write it in **Reference that you measured**. More about the [ADC](protocols/adc.md).

### Loop of 4 to 20 mA

**Measure a loop…** is at the end of the analog inputs, and of I2C for an ADS1115.

1. Read how to connect it. **A mistake can stop a process or destroy the computer.** The form appears after **It is connected like this**.
2. Write the resistor. If you know the tolerance and the range of the sensor, the result has its uncertainty and its value.
3. Press **Measure the loop**, or turn on **Repeat every second** first. It stops when you leave the page or change the form.

The first line of the result is the [state](protocols/current-loop.md#what-the-state-means), with a different icon for each one. If the resistor was wrong, write the right one, turn on **Correct the readings before it too** and measure again.

![A normal loop in a narrow window, with its state, its current, its value and where they come from](images/sessions-loop-normal-360.png)

## 1-Wire

With a [Raspberry Pi Pico](pico.md) whose bus is on. If it is off, the page says how the administrator turns it on.

1. Press **Look for devices**. It sends commands, so it asks for the voltage and for your password.
2. Press **Measure** next to a DS18B20.

The value has the time when it was measured. If the next measurement fails, the old one stays with its time, and the failure is below it. A value of exactly 85 °C has a warning, because [it may not be the temperature](protocols/one-wire.md#when-there-is-no-temperature).

![The 1-Wire page, with a thermometer and when it was measured](images/sessions-pico-onewire-360.png)

## PWM

With a [Raspberry Pi Pico](pico.md) and Linux 6.17 or later. Each channel has its period, its pulse and a slider for the part of the period that is high.

1. Open a channel and write its period and its pulse, such as `20ms` and `1.5ms`, or move the slider. **Nothing changes in the circuit yet.**
2. Press **Apply**. Glossa shows the values that the board can really make, and the warning that [the signal goes on while the computer sleeps](protocols/pwm.md#when-it-stops).
3. Press **Turn on**.

If you change something later, the page says that it is not applied until you press **Apply** again. While a signal is on, there is a notice on every page, with a button that turns off all of them.

![The PWM page, with the signal of a servo in channel 0](images/sessions-pico-pwm-360.png)

## Infrared

The first line says whether the device receives, sends or both. What it cannot do is not offered.

1. Press **Record a button…** and give it a name.
2. Aim the remote control at the receiver and press its button for a moment. Glossa waits 15 seconds.
3. The code appears in the list. An incomplete one says why and cannot be sent: delete it and record it again.

**Send** asks for your password and sends the code once. **Look at the device:** nothing tells Glossa whether it obeyed. Read about [what a code can move](protocols/infrared.md#send-it) first.

Your codes are text files in `~/.local/share/glossa/infrared`, which the [command line](protocols/infrared.md) can also use.

## Serial port

To reach the console of a router:

1. **Measure the idle line against GND.** A negative voltage means RS-232, which destroys a 3.3 V or 5 V adapter. Connect GND, and the TX of the device to the RX of the adapter.
2. Open the serial port, choose the speed and the format, and press **Listen**. Nothing is sent.
3. If you do not know the speed, press **Find the speed** and restart the device meanwhile. Glossa shows the possible speeds with what arrived at each one. Press **Use** in the one that makes sense: none is chosen for you.
4. To type, press **Enable sending…** and say the level that you measured. **Will send** shows the exact bytes, with the line ending. Press **Send**, or Enter.

The row of keys sends what each one says, as soon as you press it: Ctrl-C, Tab, Esc and the arrows. **Bytes** sends hexadecimal bytes instead of text, without a line ending.

**Text** and **Hexadecimal** show the same bytes. In the text:

- Only basic colours and bold are applied. The rest of the sequences are shown, such as `␛[2J`, and do nothing: a device cannot change the window or the clipboard.
- Control characters have a symbol, such as `␀`. Bytes that are not text appear like `\xff`.
- Every end of line looks the same, and `↪` continues a line of more than 2000 characters. Use **Hexadecimal** for the exact bytes.

The button with a clock shows **when each line started to arrive**, in both views. The time is the one when this computer read it, so it does not measure short pauses.

If sending fails, the text stays in the field and nothing is sent again by itself. More about [serial ports](protocols/uart.md).

## CAN, J1939 and ISOBUS

To find out why a machine does not start:

1. **Use an adapter with galvanic isolation, without its termination.** Glossa reminds you before opening the bus. See [before connecting to machinery](protocols/can.md#before-connecting-to-machinery).
2. Open CAN, choose the speed and press **Listen**. The top of the page always says whether the listen-only mode is confirmed, and how many frames were heard and lost. No button sends anything.
3. Look at each part:

| Part | What it shows |
|---|---|
| **Summary** | Known parameters with their unit, and then the messages without a public definition |
| **Faults** | What each device says about its faults, and its lamps |
| **Devices** | Who is on the bus, address conflicts, and requests with no response observed |
| **Traffic** | One row per identifier, with its count, average period and last data, or every frame in order |

- `●` and bold text mark what changed in the last 2 seconds. An old value says how long ago it was heard.
- `not available` is what the device answers. `unknown` means that there is no public definition. `incomplete` means that a part did not arrive, so nothing is interpreted.
- Press a row to see all its bytes and where its definition comes from.
- **"No active faults observed" does not prove that all is well.** It says for how long Glossa listened and how many frames were lost.

If another program changes the adapter, the capture closes, and Glossa says so and keeps what it heard. More about [CAN](protocols/can.md) and [J1939](protocols/j1939.md).

## Modbus

Glossa opens Modbus RTU only to listen. The top of the page always says whether it can transmit: **Listening: sends nothing** or **Reading: transmits**. It never writes registers or coils.

### Listen

1. Open Modbus RTU, choose the speed and the format of the network, and press **Listen**.
2. **Heard** shows each request, response and refusal, and the requests that nobody answered. `ambiguous` and `invalid` mean [what is not certain](protocols/modbus.md#what-is-not-certain).

### Read registers

Reading sends requests. With another master on the network, such as a PLC, that can stop the equipment.

1. In **Read**, choose the device and what to read. Glossa shows the address that travels on the network, from 0, and the number that many manuals use, such as 40101.
2. Press **Read: transmits…** and confirm. Glossa listens for 10 seconds, and then the system asks for its own confirmation. If something else asks on the network, nothing is sent, and Glossa goes back to listening and says why.
3. **Values** shows each value with its original content and the time when it was read. Press one to see it whole. It cannot be edited.

**Repeat** reads again every second or slower. It stops after an error or when you leave the page. **Go back to only listening** closes the port that can send.

A register has a name and a unit only if a map says so. **Add a map…** copies [a file like this one](protocols/modbus-example.toml) to `~/.local/share/glossa/modbus/`.

## Bluetooth, WiFi and network

They use the radios and the network of the computer, so they need no bridge. They are on the first page.

### Bluetooth LE

1. Press **Look for devices**. **Filter the list** hides the weakest ones or looks for a name, and says how many are hidden.
2. Press a device to connect to it. Each service shows what it has.
3. **Read** shows the value as it arrives, in bytes. **Receive notifications** writes in the device to turn them on. They appear under **Notifications**.

There is no way to write a value. If the device disconnects, press **Connect**: nothing is subscribed again by itself. Leaving the page disconnects it.

**Record the traffic…** saves everything that the device and this computer say to each other, to find out why it fails. It has to be [turned on first](protocols/ble.md#record-the-traffic-of-a-device). The file can have personal data, so ask whoever owns the device. While it records, a line at the top says it and has the button that stops it. It also stops after 15 minutes or when you leave the page.

### WiFi

**Look for networks** lists the access points, also those with the same name, and does not change the connection. Press one to follow its signal while you walk. The units are explained in [WiFi](protocols/wifi.md): Glossa never turns a percentage into dBm.

### UDP, TCP

1. In **What to do**, choose to receive UDP messages, wait for connections, or connect to a device.
2. Write the port or the address, and press **Open**. If you wait, the page says at which addresses this computer can be reached.
3. **Text** and **Hexadecimal** change how the messages are shown. To answer, write below and press **Send**. The system asks for its confirmation, as in any other write. Sent does not mean that it arrived.

The port closes when you leave the page. More about [UDP and TCP](protocols/network.md).

### Modbus TCP

It reads a device of the network, and opens without connecting to anything. **It cannot listen first**, and it does not know who else uses the device: read [what to ask before](protocols/modbus.md#read-over-the-network). The flag `modbus_read` must be on.

1. Write the address of the device. **Unit** is 255 if it is directly on the network, or the number of the one behind a gateway.
2. Choose what to read, as on [a serial line](#read-registers). The maps are the same.
3. Press **Read: transmits…**. Glossa shows the device, the registers and what can happen. Then the system asks for its own confirmation.

The top of the page always says whether it is connected, to which device and, with **Repeat**, how often it asks. **Disconnect** or leaving the page closes the connection. It also closes after an error, except if the device answered with a refusal. Another device needs another confirmation.

## Remote access

Somebody in another computer can look at what you capture. They cannot operate anything. It has to be [turned on first](remote-access.md#turn-it-on).

To share yours:

1. Open **Remote access** and choose the network of the other person. If they are somewhere else, start a tunnel first and choose it.
2. Choose for how long, and press **Share…**.
3. Send the code in a private message, or let them read the QR.

A notice at the top says that the computer is shared while it is, in every page. **Remote access** says who is looking and since when. **Revoke** cuts one off at once, and **Stop sharing** all of them.

To look at another computer, press **Look at another computer** and paste its code. The page always has the name of that computer and **read only**. If the connection drops, it says since when, tries again, and marks what you did not receive.

## Sessions

**Sessions**, on the first page, has [everything that was recorded](sessions.md), from the newest.

- **Start a session…** gives the next work a name, such as the client and the machine. Without it, the first operation starts an automatic one.
- Write part of a name, a note or a number to find a session. **More filters** also looks for a bridge, a bus or some days.
- `⚠` marks a session with missing data, interrupted or damaged. Open it to see why.

To give a session to a client:

1. Open it, and check the summary, the writes and the problems.
2. Write **your notes** if you want. They are kept apart from what was recorded.
3. Press **Close the session** if it is still being recorded, and then **Export…**. Choose where to save it.
4. Glossa checks the file that it wrote and shows its SHA-256. Send that number by another way, so that the client can [check the file](sessions.md#export-a-session).
5. **Copy the file** lets you paste it in an e-mail or a folder, and **Open its folder** shows it in the file manager.

**Equipment and settings** says with what it was recorded: computer, versions, bridges with their serial numbers, and settings of each bus. `Not recorded` means that the session does not say it, as in those of older versions.

The file can contain passwords and other data of the client. Nothing is removed from it.

**Report for a client…** makes a [readable report](sessions.md#report-for-a-client) of the same session. Write your conclusions, choose what to leave out, and look at the preview in the browser before you save it.

## Scripts

A [script](scripts.md) repeats the same operations, such as a check on ten boards. They are in **Scripts**, on the first page.

- **New script…** makes an empty one. **Save as a script…**, in the page of an I2C bus, makes one with what you just did there.
- Glossa saves it while you write, and says how many steps and writes it has, or the line and column of each error.
- **Run** shows each step with its result, and stops at the first failure. A script that writes first lists every write and asks. **Stop** ends it before the next step.
- If there are several bridges, choose the bus before you run it.

The files are in `~/.local/share/glossa/scripts`. The command below the button runs the same file in a terminal.

The forms of I2C and Modbus also show **the same in a terminal**, with a button to copy it. A Modbus command appears when no map is chosen.

## Settings

**Settings** is in the main menu.

- **Usual voltage** is the one that the dialog offers first. You still have to measure and confirm it for each circuit, and nothing is declared before that.
- **How to draw** chooses what draws the window, from the next start. It says which one is in use. If Glossa did not manage to draw with it, the next start uses the automatic one and says so.
- **Functions of Interpres** shows what is on, what is off and what this build does not include. Open one to see its purpose, its risk, the line for `/etc/interpres/flags.toml` and the command that restarts the service. Glossa does not change them, because turning on CAN or Modbus is a decision of whoever manages the computer.
- **Network** says whether this computer is shared with another one, and where. Nothing listens on the network until you ask for it.

Your preferences are in `~/.config/glossa/preferences.ini`.

## USB power

If the computer reports too much current in a USB port, a notice at the top says the port, the time and which bridges may be affected. Disconnect the circuit and use a hub with its own power. **Hide** closes it until there is another. More about [USB power](bridges.md#usb-power).

## Errors

An error says what failed, on which bus and what to do. **Technical details** shows the exact text of the daemon in English, with the [error code](errors.md) and the kernel's error number, to look for it or report it.

## Accessibility

- **Keyboard:** Tab goes from one group to the next, the arrows move inside a list, and Enter or Space activates.
- **Screen reader:** every control has a name. Glossa announces errors with their bus, changes of state, results and losses, but never each record. With many losses it says the newest one, at most every ten seconds.
- **Large text:** everything fits in a window of 360 pixels with text at 200 percent. Open the page again after you change the size of the text.
- **High contrast:** no state depends only on a color. It always has a word or a symbol.

Nobody has reviewed it with a screen reader or on a phone yet.

## Language and graphics

The language is that of the system: Spanish, or English for any other. The notes that come from the daemon, such as the origin of a reference, are always in English.

If the window is empty or has drawing errors, right-click the launcher and choose **Open without graphics acceleration**, or run `glossa --renderer cairo`. `gl` and `vulkan` are the other options, and they win over the one in [Settings](#settings). On the development laptop the three start.
