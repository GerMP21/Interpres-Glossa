# Interpres y Glossa

[English](README.md) | **Español**

Averigua qué dice un circuito, una máquina o un dispositivo, desde una laptop con Linux. Conecta una [Raspberry Pi Pico H](#empieza-con-una-raspberry-pi-pico-h) u otro adaptador USB, lee I2C, SPI, puerto serie, CAN o Modbus, y entrégale a tu cliente un informe de lo que viste.

> **Todavía no se aceptó nada en hardware real.** Todo se probó con dispositivos simulados, y una parte en una máquina virtual. Lee [qué se probó](docs/guide/what-was-tested.md) antes de confiar en la herramienta.

![Glossa con las fallas de una máquina simulada](crates/glossa/tests/screenshots/sesiones-can-faults-1200.png)

<details>
<summary>Más pantallas, también con dispositivos simulados</summary>

![La primera página de Glossa, con los adaptadores a la izquierda](crates/glossa/tests/screenshots/sesiones-home-1200.png)

![Señales del analizador lógico en Glossa](crates/glossa/tests/screenshots/sesiones-logic-decoded-1200.png)

</details>

- [Instalación](#instalación)
- [Empieza con una Raspberry Pi Pico H](#empieza-con-una-raspberry-pi-pico-h)
- [Pruébalo sin hardware, o solo con un cable USB](#pruébalo-sin-hardware-o-solo-con-un-cable-usb)
- [Qué necesitas para cada tarea](#qué-necesitas-para-cada-tarea)
- [Cómo se hace](#cómo-se-hace)
- [Seguridad](#seguridad)
- [Qué no puede hacer](#qué-no-puede-hacer)
- [Cómo funciona](#cómo-funciona)
- [Ayuda](#ayuda)
- [Desarrollo](#desarrollo)
- [Licencias](#licencias)

Todo lo demás está en la [wiki](https://github.com/GerMP21/Interpres-Glossa/wiki), que se genera a partir del [manual](docs/README.md) de este repositorio. **La wiki, el manual y los textos de la terminal están en inglés.**

## Qué es

| Programa | Para qué sirve |
|---|---|
| **Interpres** | El servicio que usa el hardware. Aplica todas las reglas de seguridad. |
| **Glossa** | La aplicación con ventanas, en español y en inglés. |
| **`interpres-cli`** | Lo mismo para terminales, SSH y scripts. |

Es para técnicos que diagnostican placas, sensores, maquinaria o redes industriales, y después tienen que mostrar lo que vieron. Debes saber usar un multímetro.

- **Usa adaptadores USB comunes** y los controladores que Linux ya tiene.
- **Registra cada operación**, y cuenta lo que se perdió.
- **Dice lo que no sabe**, en lugar de adivinar.
- **Funciona sin Internet**, sin cuentas y sin enviar estadísticas.

## Instalación

Para Arch Linux, CachyOS y otros con pacman. Todavía no hay paquetes para descargar, así que hay que compilarlos. Necesitas Git, Docker, unos 10 GB de disco y conexión a Internet.

**1. Compila.** Se hace en un contenedor limpio:

```bash
git clone https://github.com/GerMP21/Interpres-Glossa.git
cd Interpres-Glossa
packaging/arch/build
```

**2. Instala e inicia el servicio:**

```bash
sudo pacman -U target/packages/interpres-0*.pkg.tar.zst target/packages/interpres-cli-*.pkg.tar.zst target/packages/glossa-*.pkg.tar.zst
sudo systemctl enable --now interpres
```

**3. Compruébalo.** Si ya había un adaptador conectado, primero desconéctalo y vuelve a conectarlo.

```bash
interpres-cli status    # el servicio funciona
interpres-cli bridges   # los adaptadores que encontró
glossa                  # la aplicación
```

**4. Activa solo lo que necesites.** CAN y Modbus vienen desactivados. Para usarlos, pon estas líneas en `/etc/interpres/flags.toml` y ejecuta `sudo systemctl restart interpres`:

```toml
can_listen = true
modbus_read = true
```

[La guía completa](docs/installation-pc.md) explica los programas opcionales, cómo actualizar y cómo desinstalar. En una computadora sin pantalla, usa `packaging/arch/build --without-glossa`. El OnePlus 6 está [planeado](docs/installation-phone.md).

## Empieza con una Raspberry Pi Pico H

Una placa barata y su [firmware](https://github.com/GerMP21/pico-io-bridge) dan casi todo lo que necesita un circuito de 3,3 V. **Es la forma de empezar que proponemos.**

> Es experimental, y viene desactivada. Solo se probó con un emulador: **todavía nadie usó una real con Interpres.** El firmware aún no tiene una versión publicada para descargar, así que hay que compilarlo o tomar el último que se compiló.

Solo con la placa, su cable y algunos cables sueltos, puedes:

- encender su LED, y enviar bytes de uno de sus pines a otro, para aprender cada bus sin arriesgar un circuito;
- contar los pulsos de una señal, y generar una;
- medir de 0 a 3,3 V;
- ver 16 señales a la vez con su analizador lógico, y decodificarlas.

Agrega un sensor, un termómetro, un servo, una memoria flash o la consola serie de otra placa, y los lee, los mueve o los copia.

1. [Prepara la placa](docs/pico.md#prepare-it): su firmware, su regla y su módulo del kernel.
2. Pon `pico = true` en `/etc/interpres/flags.toml` y ejecuta `sudo systemctl restart interpres`.
3. Conéctala sin nada en sus pines, y mírala con `interpres-cli bridges`.

- **Todos sus pines son de 3,3 V. 5 V la destruyen.** Mide antes tu circuito.
- **No sirve para CAN, RS-232, RS-485 ni máquinas.** No tiene aislamiento.
- **No sirve una Pico 2**, que tiene otro chip.

[Todo lo que funciona solo con una Raspberry Pi Pico H](docs/guide/with-a-raspberry-pi-pico.md)

## Pruébalo sin hardware, o solo con un cable USB

### Sin nada conectado

El repositorio tiene grabaciones de ejemplo. Desde su raíz, esto muestra las fallas de una máquina simulada:

```console
$ interpres-cli j1939 monitor --file tests/data/machine.log --changes --pgn 65226
    0.400000  00     65226   no active faults
    6.400000  00     65226   1 active fault, amber warning lamp on
    6.400000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), once
    8.500000  00     65226   2 active faults, red stop lamp on, amber warning lamp on
    8.500000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), 2 times
    8.500000  00     65226     SPN 100 FMI 1: Engine oil pressure, below normal (most severe), once
```

Y esto decodifica una captura de un bus I2C:

```console
$ interpres-cli logic decode tests/data/captures/i2c.sr i2c --scl SCL --sda SDA
0.0000350 s  start, 0x76 write, ack, 0xd0, ack, restart, 0x76 read, ack, 0x60, nack, stop
0.0004975 s  start, 0x42 write, nack NO ANSWER, stop
Problems:
  samples 1175 to 1184: nack NO ANSWER
15 results in 1225 samples at 2 MHz.
```

También puedes usar las radios y la red de la computadora:

| Qué | Comando |
|---|---|
| Ver qué redes WiFi llegan a este lugar | `interpres-cli wifi scan` |
| Buscar sensores Bluetooth LE | `interpres-cli ble scan` |
| Recibir lo que una placa envía por UDP | `interpres-cli net udp listen 5005` |
| Conectarte a un dispositivo por TCP | `interpres-cli net tcp connect 192.168.1.40:80` |

[Todo lo que funciona sin nada conectado](docs/guide/with-nothing-connected.md)

### Solo con un cable USB

Si tu placa tiene un chip de USB a serie, el cable alcanza para usar su **consola serie**. Lo tienen muchas placas con ESP32 o ESP8266, y muchas copias de Arduino. Puedes:

- leer lo que dice la placa mientras arranca, y encontrar su velocidad;
- enviarle comandos, con tu permiso;
- grabarlo y hacer un informe.

Funciona con los chips CP210x, CH340, FTDI y algunos de MaxLinear. `interpres-cli bridges` muestra la placa si conoce su chip.

- **Un cable solo no da I2C, SPI, GPIO ni CAN.** Para eso hace falta un adaptador.
- **Un Arduino Uno original, y una Raspberry Pi Pico con otro programa que no sea [este firmware](docs/pico.md), no aparecen**, porque tienen otro tipo de USB.
- **Abrir el puerto puede reiniciar la placa.**

[Todo lo que funciona con un cable USB](docs/guide/with-a-usb-cable.md)

## Qué necesitas para cada tarea

| Para trabajar con | Necesitas | Probado |
|---|---|---|
| Consolas serie, UART y RS-232 | Un adaptador FTDI, CP210x, CH340, MaxLinear o MCP2221, del voltaje correcto, o una [Raspberry Pi Pico](docs/pico.md) a 3,3 V | Simulado; con la Pico también en máquina virtual |
| Sensores y memorias I2C | MCP2221, CP2112 o una [Raspberry Pi Pico](docs/pico.md) | Simulado y en máquina virtual |
| GPIO | MCP2221, CP2112 o una [Raspberry Pi Pico](docs/pico.md), la única que avisa de los flancos | Simulado y en máquina virtual |
| Entradas analógicas | MCP2221 o una [Raspberry Pi Pico](docs/pico.md) | Simulado; con la Pico también en máquina virtual |
| Sensores de 4 a 20 mA | Una resistencia y un MCP2221, solo o con un ADS1115. [Lee primero cómo conectarlo](docs/protocols/current-loop.md) | Simulado |
| SPI y copias de memorias flash | CH341A. Algunos entregan 5 V: [mídelo primero](docs/protocols/spi.md#ch341a). O una [Raspberry Pi Pico](docs/pico.md), a 3,3 V | Simulado; con la Pico también en máquina virtual |
| CAN, J1939 e ISOBUS (desactivado) | Un adaptador aislado con firmware candleLight o CANnectivity | Simulado; CAN también en máquina virtual |
| Modbus RTU (desactivado) | Un adaptador RS-485 aislado con uno de los chips serie | Simulado |
| Termómetros DS18B20, por 1-Wire | Una [Raspberry Pi Pico](docs/pico.md) y una [resistencia](docs/guide/read-a-thermometer.md) | Simulado y en máquina virtual |
| Señales PWM, para un servo o un LED | Una [Raspberry Pi Pico](docs/pico.md), y Linux 6.17 o posterior. [Nunca en una máquina](docs/protocols/pwm.md) | Simulado y en máquina virtual |
| Señales en el tiempo | Un analizador lógico FX2 o una [Raspberry Pi Pico](docs/pico.md), y `sigrok-cli` | Simulado; con la Pico también en máquina virtual |
| Modbus TCP (desactivado) | La red de la computadora | Simulado |
| Espectro de radio (desactivado) | Un receptor RTL-SDR, y el paquete `rtl-sdr` | Simulado, y probado una vez con un receptor real |
| Sensores de radio de 433 y 915 MHz (desactivado) | El mismo receptor, y también el paquete `rtl_433` | Simulado. Un receptor real todavía no escuchó ninguno |
| Sensores de una malla Meshtastic, por LoRa (desactivado) | Una placa con ese firmware, como la Heltec WiFi LoRa 32 V3, su antena, y el paquete `interpres-lora-reader`. [La placa transmite por su cuenta](docs/protocols/lora.md#your-board-can-transmit) | Simulado |
| Bluetooth LE | El Bluetooth de la computadora | Simulado y en máquina virtual |
| WiFi, UDP y TCP | La red de la computadora | Simulado |

El CH347, la [Raspberry Pi Pico](docs/pico.md) con su firmware y el infrarrojo son experimentales y vienen desactivados. Antes de comprar, lee [qué comprar](docs/guide/what-to-buy.md) y [qué da cada adaptador](docs/guide/with-each-adapter.md).

## Cómo se hace

Los nombres de los adaptadores, como `mcp2221-0001`, son ejemplos. `interpres-cli bridges` muestra los tuyos. Cada guía explica también cómo hacerlo con Glossa.

### Encontrar un sensor I2C

Primero mide: el adaptador y el sensor deben usar el mismo voltaje. Une GND, SDA y SCL, y después:

```bash
interpres-cli i2c scan mcp2221-0001/i2c
interpres-cli i2c profile mcp2221-0001/i2c 0x76 bme280 --voltage 3.3
```

El segundo comando muestra la temperatura, la presión y la humedad de un BME280. También conoce el [INA219, el ADS1115, el SHT31 y el DS3231](docs/chip-profiles.md). Explorar envía un mensaje corto a cada dirección, así que no lo hagas en un circuito que no conoces. [Guía completa](docs/guide/find-an-i2c-sensor.md)

### Leer una consola serie

Une GND con GND, y el TX de la placa con el RX del adaptador. Si usas solo un cable USB, sáltate esto. Reinicia la placa mientras el primer comando busca la velocidad:

```bash
interpres-cli uart detect mcp2221-0001/uart0
interpres-cli uart monitor mcp2221-0001/uart0 --baud 115200
```

Una línea con voltaje negativo es RS-232, y destruye un adaptador de 3,3 V o 5 V. [Guía completa](docs/guide/read-a-serial-console.md)

### Ver las fallas de una máquina

> Lee primero [Seguridad con maquinaria](docs/safety.md). Necesitas la autorización del dueño por escrito, y un adaptador aislado.

Funciona con máquinas que hablan J1939, como muchos tractores, cosechadoras y camiones. Solo escucha:

```bash
interpres-cli can monitor candlelight-0001/can0 --bitrate 250000
interpres-cli j1939 monitor candlelight-0001/can0 --changes --pgn 65226
```

Guías: [escuchar CAN](docs/guide/listen-to-can.md) y [ver las fallas](docs/guide/see-machine-faults.md)

### Leer Modbus

> Lee primero [Seguridad con maquinaria](docs/safety.md). Leer envía solicitudes, y en una red que ya tiene un maestro eso puede detener una bomba o un inversor.

Primero escucha, que no envía nada. Lee solo si nadie más pregunta en esa red:

```bash
interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600
interpres-cli modbus read ftdi-A50285BI/uart0 holding 100 2 --baud 9600 --device 5 --voltage rs485
```

Un dispositivo de la red no necesita adaptador. No se puede escuchar antes, así que pregunta quién más lo usa:

```bash
interpres-cli modbus tcp read 192.168.1.50 holding 100 2
```

[Guía completa](docs/guide/read-modbus.md)

### Hacer un informe para un cliente

```bash
interpres-cli session open "Bomba 2, cliente A"
# Haz el trabajo, y después:
interpres-cli session close
interpres-cli session list
interpres-cli session report 20261225-093000 --technician "Tu nombre" --client "Cliente A" --equipment "Bomba 2" --language es
```

El informe se abre en cualquier navegador. Sin `--language es`, sale en inglés. Léelo antes de enviarlo, porque puede tener contraseñas o datos privados. [Guía completa](docs/guide/deliver-a-report.md)

### Más

- [Copiar una memoria flash](docs/guide/copy-a-flash-memory.md)
- [Mirar una señal](docs/guide/look-at-a-signal.md)
- [Guiar a alguien a distancia](docs/guide/guide-somebody-remotely.md)

## Seguridad

Ningún ajuste cambia estas reglas:

- **CAN solo escucha.** El código para enviar no existe, y un adaptador que no confirma su modo de solo escucha no se usa.
- **Modbus nunca escribe.** Lee solo con tu contraseña, y en una línea serie escucha antes.
- **Las memorias flash solo se leen.** No se pueden borrar ni programar.
- **Cada escritura en un circuito necesita un voltaje y un permiso**, y se registra antes de hacerse. Nunca se repite sola.
- **Los buses internos de la computadora no se tocan.**
- **El acceso remoto viene desactivado**, y solo permite mirar.

Tres cosas dependen de ti: el voltaje, el aislamiento del adaptador y la autorización del dueño. **Todavía nadie comprobó con instrumentos que un adaptador se mantenga en silencio en CAN**, así que no lo uses en una máquina que importe. [Todas las reglas](docs/guide/the-safety-rules.md)

## Qué no puede hacer

- Enviar en CAN, borrar las fallas de una máquina ni escribir en sus registros.
- Medir el voltaje de un circuito antes de que lo conectes.
- Trabajar con circuitos de 1,8 V.
- Decir qué pieza está rota. Muestra lo que se observó, y la conclusión es tuya.
- CAN FD, OBD-II, LIN, JTAG ni SWD, por ahora.
- Funcionar en Windows, macOS, Android o iPhone.

[La lista completa, y por qué](docs/guide/what-it-cannot-do.md)

## Cómo funciona

```text
 Glossa ----------+     +------------+     +---------------+     +-----------+
                  +---> | Interpres  | --> | controladores | --> | adaptador | --> circuito
 interpres-cli ---+     | (servicio) |     | de Linux      |     | USB       |
                        +------------+     +---------------+     +-----------+
                              |
                              v
                      sesiones en el disco
```

Solo Interpres abre los adaptadores, así que sus reglas de seguridad valen también para cualquier otro programa que lo use. Hay dos excepciones a los controladores: el analizador lógico, que maneja `sigrok-cli`, y el receptor de radio, que manejan `rtl_power` y `rtl_433`. [Más sobre las partes](docs/guide/the-parts.md)

## Ayuda

| Ves | Haz esto |
|---|---|
| Interpres no está en marcha | `sudo systemctl start interpres`. Si se detiene otra vez, `journalctl -u interpres -n 50` dice por qué. |
| `No bridges connected` | Mira si `lsusb` muestra el adaptador. Si no, cambia el cable: muchos solo cargan. |
| `permission_denied` en una escritura | Nada pudo pedirte la contraseña. [Instala un agente](docs/security.md#who-asks-for-the-password). |
| `unsupported` | El adaptador no puede hacerlo, o [la función está desactivada](docs/installation-pc.md#turn-on-what-is-off). |
| `no_response` | Revisa la dirección, la alimentación, el cable y la velocidad. No significa que el dispositivo esté roto. |

Hay más en [solución de problemas](docs/guide/troubleshooting.md) y en [preguntas](docs/guide/questions.md).

Para informar un problema, [abre un issue](https://github.com/GerMP21/Interpres-Glossa/issues) con lo que hiciste, lo que viste, el modelo del adaptador y lo que dice `interpres-cli status`. **No adjuntes una sesión** sin mirarla antes, porque puede tener datos privados. Si pruebas un adaptador real, cuéntanos también si funciona.

## Desarrollo

Los requisitos y los comandos están en el [README en inglés](README.md#development). Lee también [cómo contribuir](CONTRIBUTING.md), el [plan](docs/roadmap.md) y las [decisiones de diseño](docs/adr/README.md).

## Licencias

Todo lo que escribimos para Interpres y Glossa está bajo una de estas licencias, a tu elección: [MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE).

`kernel/` es GPL-2.0-only, `docs/session-format/` es CC-BY-4.0, `tests/data/` es CC0-1.0 y `helpers/lora-reader/`, el lector de las placas LoRa, es GPL-3.0-only: es un programa aparte y opcional. Los detalles, y las condiciones de las contribuciones, están en el [README en inglés](README.md#licenses), que es el texto que vale.

Meshtastic® es una marca registrada de Meshtastic LLC. Este proyecto no está afiliado a ella ni tiene su respaldo.
