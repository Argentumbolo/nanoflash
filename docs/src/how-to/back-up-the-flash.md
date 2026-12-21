# Back up the flash

`nanoflash read` copies the flash of a device into a file. Use it before you flash a board, to keep
what the board holds now.

## Read the whole flash

```console
$ nanoflash read --board boards/uno.toml --output backup.bin
connecting
reading 0x0..0x8000
resetting
read flash 0x0..0x8000 (32 KiB) of arduino-uno-r3 (atmega328p) to backup.bin
```

nanoflash connects to the bootloader, reads the flash, and resets the board into its application.
The bootloader area is part of the flash, so it is part of the file.

- **File.** `--output` is required. nanoflash writes the bytes to a temporary file in the same
  directory and renames it when the read is complete. A failed or interrupted read leaves no file.
  A process that is killed without a chance to clean up (`SIGKILL`, or a closed console window
  on Windows) can leave a hidden file `.nanoflash-read-*` next to the output. Delete it.
  nanoflash checks the output before it connects. It refuses a directory, also with `--force`. It
  refuses a file, or a symbolic link, that exists, also one that points nowhere. Pass `--force`
  to replace a file or a link. A link is replaced by the new file, not followed.
- **Interruption.** Ctrl-C, or a termination signal, stops the read at the next chunk (one page,
  one block of 4 KiB, or on an Espressif chip one chunk: 64 KiB through the ROM loader, which
  takes about 10 seconds at 115200 baud, or 256 KiB through the flasher stub, which takes about
  23 seconds at 115200 baud and 6 seconds at 460800 baud; a chunk takes more with an FTDI bridge
  or after a retry), removes the temporary file and exits with the code 6.
- **Port and board.** The options are those of [`flash`](flash-a-board.md): `--port`, `--board`,
  `--board-identifier` and `--baud-rate`. `read` uses the baud rate that `flash` uses: on an
  Espressif chip, 460800 baud through a UART bridge, and 115200 baud on USB-Serial-JTAG and on the
  ESP32-C2. `--no-stub` reads an Espressif chip through its ROM loader, without the flasher stub
  (see [Speed](#speed)). The other protocols ignore it.
- **Reset.** After a complete read, nanoflash resets the board into its application. When the reset
  fails, the file is kept, the exit code is 0 and nanoflash prints the warning `reset-failed`
  ("the board did not leave its bootloader"). Press the reset button of the board. The bytes are
  complete: only the board stays in its bootloader.
- **Scripts.** `--json` prints one JSON document. The exit code is 0 on success, 1 for an input
  error (also a protocol that cannot read), 2 for a device or connection error, 3 when the
  device contradicts its own checksum and 6 when a signal stopped the read.

## Read a part of the flash

Read one partition of the layout of the board:

```console
$ nanoflash read --board boards/uno.toml --partition bootloader --output bootloader.bin
```

Or read a range:

```console
$ nanoflash read --board boards/uno.toml --address 0x7e00 --size 512 --output bootloader.bin
```

`--partition` and `--address` exclude each other. `--address` needs `--size`, and `--size` needs
`--address`. A layout with `size = "detect"` is placed for the flash that the chip reports before
nanoflash reads a partition. A range must end at or before the end of the flash. On AVR, a range
needs no alignment: nanoflash reads whole pages and keeps the bytes that you asked for.

## What each protocol reads

| Protocol | Reads | How |
| --- | --- | --- |
| `stk500v1`, `stk500v2`, `avr109` | The whole flash, the bootloader included. | One read command for each page. |
| `jtag2updi` | The whole flash (the Nano Every has no bootloader). | One `CMND_READ_MEMORY` for each page. |
| `samba`, SAMD21 chips | The whole flash, the bootloader included. | The `R` command, 63 bytes at a time. A CRC-16 (`Z`) of every block of 4 KiB checks the bytes. |
| `samba`, `nrf52840` (Nano 33 BLE) | Nothing. | The bootloader has no command that reads the flash, as far as its binary shows (see below). Read it with a debug probe. |
| `espressif` | The whole flash, the bootloader included. Nothing in secure download mode. | Through Espressif's flasher stub, which nanoflash loads into the RAM of the chip: the stub command `READ_FLASH`, in frames of 4096 bytes, at most 256 KiB for each command. The stub sends the MD5 digest of the data of each command, and nanoflash compares it with its own digest. With `--no-stub`, on the ESP32-P4, and when the stub does not start: the ROM command `READ_FLASH_SLOW`, 64 bytes at a time. An MD5 digest (`SPI_FLASH_MD5`) of every chunk of 64 KiB checks the bytes. |

The command refuses a protocol that cannot read with the error kind `read-not-supported`. When the
board of the manifest already tells (a board whose chip is an nRF52840), the refusal comes before
the connection: the board is not reset into its bootloader. This is the case when every board that
suits the device has an nRF52840. When the boards that suit the device do not all have one,
nanoflash connects, finds the chip, and then refuses; it resets the board into its application.
An Espressif chip in secure download mode is refused after the connection, because the chip tells
its mode only then. Such a chip does not report its flash size: a read of the whole flash or of an
address range on a board without a layout gets this refusal, not `unknown-flash-size`. A partition
read needs a layout: when only one board suits the device and it has no layout, nanoflash refuses
for that reason before the connection.
No tool can read the flash of such a chip through the serial port.

### Why the Nano 33 BLE cannot read

The claim rests on one disassembly, not on a test with a board. The binary is
`bootloaders/nano33ble/bootloader.bin` of the repository `arduino/ArduinoCore-nRF528x-mbedos`,
commit `d29121b43ea4cdf4108f5bf41dc71135d805432c` (35768 bytes, SHA-256
`e9797f7ffc43a0dcfa856f0445bebbc16c6d4519216da8d5b6822b37521a4f7a`). Its version line is
`Arduino Bootloader (SAM-BA extended) 2.0 [Arduino:IKXYZ]`. In `main`, after a `#`, the first byte of
the command minus `I` indexes a table of 18 entries for the letters `I` to `Z`. Only `I`, `K`, `N`,
`S`, `V`, `X`, `Y` and `Z` have a handler. `R` and every other letter drop the command without an
answer, and a lowercase letter is out of the table. The version line does not prove it: it lists
only the extensions of Arduino. This was **not checked on a real board**, and a board can carry
another version of the bootloader. If you have one that answers `R`, report it.

### Speed

The speed depends on the number of commands, because each command waits for its answer.

- **Espressif, through the flasher stub (the default).** nanoflash loads the flasher stub of
  Espressif (esp-flasher-stub v1.4.1) into the RAM of the chip at 115200 baud, which takes about
  1 second, and then asks the stub to change the baud rate. The stub sends the flash in frames of
  4096 bytes. nanoflash acknowledges each frame, and the stub waits for the acknowledgement before
  it sends the next frame. So 4 MiB need 1024 frames, and each frame has about 4140 bytes on the
  wire with its acknowledgement. The times below are computed, not measured on a board: they assume
  10 bits on the wire for each byte, and they add 1 ms or 16 ms for each frame for the delay of the
  bridge and of the host. The load of the stub is not in the times.

  | Baud rate | Wire time for 4 MiB | With 1 ms for each frame | With 16 ms for each frame |
  | --- | --- | --- | --- |
  | 115200 | 6.1 minutes | 6.2 minutes | 6.4 minutes |
  | 460800 | 1.5 minutes | 1.6 minutes | 1.8 minutes |
  | 921600 | 46 seconds | 47 seconds | 62 seconds |

  At the same baud rate and delay, that is 1.5 times faster than the ROM loader on the wire, and
  1.7 to 18 times faster with a delay: the ROM loader waits for an answer after every 64 bytes,
  and the stub waits after every 4096 bytes. The speed of the stub through USB-Serial-JTAG was not
  measured.

  The stub does not run in some cases. Then nanoflash reads through the ROM loader.

  - On the ESP32-P4, nanoflash does not load a stub: the chip has two stubs, one for each revision
    of the chip, and nanoflash does not read the revision.
  - In secure download mode, the ROM loader refuses to load a stub, and it has no read command at
    all: nanoflash refuses the read (see above).
  - On an ESP32-S3 with secure boot, a bug of the ROM stops the stub. nanoflash reads the flag
    of secure boot when it connects, prints a note and reads through the ROM loader. esptool
    works around the bug with a pointer in the RAM of the ROM. nanoflash does not.
  - When the stub does not start, nanoflash prints a note with the reason, resets the board into
    download mode, connects again (with the same attempts as for a first connection) and reads
    through the ROM loader. This needs a reset sequence with lines: with the reset `none`, the
    chip stays in the stub. The stub answers `SYNC` with a status of 2 bytes, and nanoflash,
    which expects the status of 4 bytes of the ROM loader, refuses the answer: the read fails
    with the error `no-sync`.
  - With `--no-stub`, nanoflash does not load the stub.

  The load of the stub uses blocks of 6144 bytes. On an ESP32-S2 or ESP32-S3 that is connected
  through its USB-OTG device, and on a port without a USB identity, nanoflash uses blocks of 2048
  bytes, as esptool does: the ROM loader cannot take the large blocks over USB-OTG.

  The stub of this version cannot restart the chip when it is asked to. A board with the reset
  `espressif-classic` or `espressif-usb-serial-jtag` leaves the stub when nanoflash resets it into
  its application. A board with the reset `none` or `custom` has no line for that: the chip keeps
  running the stub, and the reset into the application fails. After a complete read, the file is
  kept and nanoflash prints the warning `reset-failed`: press the reset button of the board. For
  such a board, `--no-stub` leaves the chip in the ROM loader, which starts the application at the
  end. The reset after a read through the stub was tested in replays, and with USB-Serial-JTAG on
  no board.

- **Espressif, through the ROM loader (`--no-stub`).** One `READ_FLASH_SLOW` command reads 64
  bytes, so the 4 MiB of a common flash need 65536 commands. Each command and its answer have 96
  bytes on the wire. The times below are computed, not measured on a board: they assume 10 bits on
  the wire for each byte, and they add 1 ms for each command as the delay of a UART bridge (CP210x
  or CH340) and of the host. The `SPI_FLASH_MD5` checks add a few seconds in all.

  | Baud rate | Wire time for 4 MiB | With 1 ms for each command | With 16 ms for each command |
  | --- | --- | --- | --- |
  | 115200 | 9.1 minutes | 10.2 minutes | 27 minutes |
  | 460800 | 2.3 minutes | 3.4 minutes | 20 minutes |
  | 921600 | 1.1 minutes | 2.2 minutes | 19 minutes |

  An FTDI bridge with its default latency timer of 16 ms is in the last column. To save time,
  read a partition or a range instead of the whole flash. The browser package has no read.

- **AVR.** One command reads one page: 128 bytes on an Uno and on a Leonardo, 256 bytes on a Mega 2560. The whole flash of an Uno takes 256 reads.
- **SAMD21.** One `R` command reads at most 63 bytes. A comment in the source of bossac says that
  the SAMD-based Arduino bootloaders corrupt a read of 64 bytes or more over USB. 63 is below that. A SAMD21G18A with 256 KiB of flash takes about 4200 `R` commands and 64 `Z`
  commands.

These are counts of commands. No throughput was measured on a real board. The tests run against
emulated bootloaders (see [Run the hardware tests](run-hardware-tests.md)), and a real board
answers at the speed of its serial link.

### The check of Espressif

The ROM command `READ_FLASH_SLOW` has no checksum, and SLIP has none. For every chunk of 64 KiB,
nanoflash asks the ROM loader for the MD5 digest (`SPI_FLASH_MD5`) of the same range and compares
it with the MD5 digest of the bytes that it received. nanoflash gives a chunk to the output only
after this check. A chunk with a different digest is read again, at most 3 times. When the digest
still differs, nanoflash stops with the error kind `read-checksum-mismatch`, it does not write the
chunk, and leaves no file. Try again, and check the cable and the power supply.

The ROM loader reads whole words, so nanoflash reads from the start of the word that holds the
first byte to the end of the word that holds the last byte, and keeps the bytes that you asked
for.

- **Flash encryption.** When the flash encryption of the chip is on, the bytes are the encrypted
  content. A backup of it is valid for the same chip only.
- **Chips.** Every chip that nanoflash supports has the command (ESP32, ESP32-S2, ESP32-S3,
  ESP32-C2, ESP32-C3, ESP32-C5, ESP32-C6, ESP32-H2 and ESP32-P4). This comes from the host code
  of esptool, esp-serial-flasher and espflash. Espressif's protocol document does not list the
  command. The tests ran against the ROM loaders of the ESP32 and of the ESP32-C3 in Espressif's
  QEMU. They ran on no board. The ESP8266 is not supported.

### The check of the SAMD21

The bootloader of the SAMD21 can answer a read with bytes that are not its flash, for example when
it is protected. After every block of 4 KiB, nanoflash asks the bootloader for the CRC-16 of the
same range and compares it with the CRC-16 of the bytes that it received. When they differ, it
stops with the error kind `read-checksum-mismatch`, nothing of that block is written, and no file
is left. Try again and check the cable.
