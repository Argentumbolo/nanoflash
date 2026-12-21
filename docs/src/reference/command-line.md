# Command line

The `nanoflash` command checks and writes layouts, flashes boards, builds flash images and shows
the serial output of a board. It has these subcommands:

```text
nanoflash layout check [<layout>] [--image <partition>=<file>]... [--manifest <manifest>] [--board-identifier <identifier>] [--flash-size <size>] [--json]
nanoflash layout write <layout> --format espressif|mbr|linker|constants --output <file> [--flash-size <size>] [--json]
nanoflash flash [--board <manifest>] [--port <port>] [--volume <directory>] [--usb-device <device>] [--board-identifier <identifier>] [--erase-all] [--no-verify] [--baud-rate <rate>] [--progress <format>] [--json]
nanoflash read [--board <manifest>] [--port <port>] [--usb-device <device>] [--board-identifier <identifier>] [--partition <name> | --address <offset> --size <size>] --output <file> [--force] [--baud-rate <rate>] [--no-stub] [--progress <format>] [--json]
nanoflash detect [--port <port> | --usb-device <device>] [--protocol <protocol>] [--progress <format>] [--json]
nanoflash image build [--board <manifest>] [--board-identifier <identifier>] --output <file> [--format binary|uf2] [--fill] [--flash-size <size>] [--json]
nanoflash monitor [--port <port>] [--board <manifest>] [--board-identifier <identifier>] [--baud-rate <rate>] [--raw] [--reset] [--elf <file>] [--progress <format>] [--json]
nanoflash run <image> [--board <manifest>] [--board-identifier <identifier>] [--port <port>] [--erase-all] [--no-verify] [--baud-rate <rate>] [--flash-baud-rate <rate>] [--no-monitor] [--raw] [--progress <format>] [--json]
nanoflash run --remote <address> --target <name> <image> [--until <text>] [--fail-on <text>]... [--timeout <duration>] [--queue-wait <duration>] [--json]
nanoflash run --remote <address> --list-targets [--json]
```

`nanoflash --help` and `nanoflash <subcommand> --help` print the options. `nanoflash --version`
prints the version.

## Common behaviour

- **No prompts.** `--port` is required when more than one candidate port exists.
- **Errors** go to standard error: each line of the message is printed as `error: <line>`, and the
  message has a hint when one helps. Every error message names the partitions and the addresses
  involved, in `0x` hexadecimal.
- **`--json`** prints one JSON document on standard output (one JSON object per line for
  `monitor` and `run`; `run --remote --list-targets` prints one document). A bad option with
  `--json` prints the bare error as JSON.
- **`--progress human|json|quiet`** reports progress on standard error: one line per stage, one
  JSON object per event, or nothing. It is quiet with `--json` unless given.
- **Sizes** such as `--flash-size` take an integer, hexadecimal or a number with a binary unit
  (`"16 MiB"`).
- Hidden options record and replay transcripts for the test suite: `--record <file>` on `flash`,
  `read` and `detect` records the session with real hardware, and `--replay <file>` replays one. With
  [end conditions](#end-conditions), a replayed session that is used up counts as the end of the
  time, and the result says that the replay ended, not that the time limit passed. This holds for
  a replay only. A replay that a run leaves unread is an error, shown instead of the result.
- An argument that is not Unicode text is an input error on every platform but Unix, where
  arguments are bytes, as for a path.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. A run with `--until` that found its text, or with `--timeout` and no `--until` that reached the limit with a device, also exits with 0. Ctrl-C in `monitor` and `run` without end conditions also exits with 0. |
| 1 | Input error: an option, a file, a layout, a manifest, an image. |
| 2 | Device or connection error. A device that does not come back to `monitor` within 30 s, or before the `--timeout` passes. |
| 3 | Verification failure: the flash does not read back as written. |
| 4 | A line of output contained a `--fail-on` text. Only `monitor` and `run` give it. |
| 5 | The `--timeout` passed before the `--until` text appeared. Only `monitor` and `run` give it. |
| 6 | A signal, Ctrl-C or a closed standard output stopped a run that had `--until`, `--fail-on` or `--timeout`, before the run was complete. Also a signal that stopped `read`: it removed its temporary file and wrote no output. Only `monitor`, `run` and `read` give it. |

`nanoflash run --remote` has more exit codes: see [Exit codes of the remote
mode](#exit-codes-of-the-remote-mode).

### The board of the Cargo package

`--board` is optional on `flash`, `read`, `image build`, `monitor` and `run`. Without it, the board is the
one that `[package.metadata.nanoflash]` of the `Cargo.toml` of the package names, and
`--board-identifier` replaces its `board-identifier`. `layout check` without a layout file checks
the layout of that board. See [Build and cargo features](build-and-cargo.md#the-board-of-the-package)
for the keys and how the `Cargo.toml` is found. `monitor` works without a board: a `Cargo.toml`
with no metadata is not an error there, unless `--board-identifier` is given.

## `nanoflash layout check`

Checks a layout and prints the offset, size and headroom of every partition.

| Option | Meaning |
| --- | --- |
| `<layout>` | The layout file. By default the layout of the board of the Cargo package, or of `--manifest`. |
| `--image <partition>=<file>` | An image written to a partition (binary, Intel HEX or ELF), to show its headroom. Repeatable. Conflicts with `--manifest`. |
| `--manifest <manifest>` | A board manifest: check the images that it writes. Without a layout file, check the layout of its board. `layout check` warns when a manifest image of the partition table differs from the generated table. |
| `--board-identifier <identifier>` | The board of the manifest, when several boards use different layouts. With a layout file, it needs `--manifest`: without it, the command fails with an input error. |
| `--flash-size <size>` | Resolve a `detect` layout for this flash size. Refused for a fixed layout and below the minimum. Images are still checked against the partition sizes on the minimum flash, as `flash` does, so this option changes only the offsets, sizes and headroom shown. |
| `--json` | Print one JSON document instead of the table. |

```console
$ nanoflash layout check layouts/esp32-s3-8mb.toml
flash 8 MiB (0x800000), unallocated 4 KiB
name             role             offset    end       size      image  headroom
bootloader       bootloader       0x0       0x8000    32 KiB    -      -
partition-table  partition-table  0x8000    0x9000    4 KiB     -      -
nvs              custom           0x9000    0xf000    24 KiB    -      -
application      firmware         0x10000   0x310000  3 MiB     -      -
storage          storage          0x310000  0x800000  5056 KiB  -      -
```

For a `detect` layout, the report shows the minimum, adds the `minimum` and `growth` columns when
a partition grows, and a line that names the partitions that move with the flash size:

```console
$ nanoflash layout check layouts/esp32-s3-detect.toml --flash-size "8 MiB"
flash 8 MiB (0x800000), minimum 4 MiB (0x400000), unallocated 60 KiB
name             role             offset    end       size      minimum  growth     image  headroom
...
storage          storage          0x320000  0x800000  4992 KiB  0 B      +4992 KiB  -      -
```

## `nanoflash layout write`

Writes a partition table, linker regions or Rust constants for a layout.

| Option | Meaning |
| --- | --- |
| `<layout>` | The layout file. |
| `--format <format>` | `espressif` (binary partition table), `mbr` (binary master boot record), `linker` (linker memory regions, text) or `constants` (Rust constants, text). |
| `--output <file>` | The file to write. |
| `--flash-size <size>` | Resolve a `detect` layout for this flash size. The `linker` and `constants` formats refuse any size but the minimum. |
| `--json` | Print one JSON document instead of a sentence. |

See [Layout file](layout-file.md#table-writers) for the formats.

## `nanoflash flash`

Writes the images of a board to the device on a serial port.

| Option | Meaning |
| --- | --- |
| `--board <manifest>` | The board manifest (TOML or JSON). By default the board of the Cargo package. |
| `--port <port>` | The serial port. By default the only one that suits the board. For a UF2 board with the reset `uf2-touch-1200`, the port to touch at 1200 baud. |
| `--volume <directory>` | The directory where the system mounted the drive of a UF2 bootloader. It makes `flash` write the images as one UF2 file to that drive. By default, for a manifest whose boards all have the protocol `uf2`, the FAT drive that has `INFO_UF2.TXT`. |
| `--usb-device <device>` | The USB device of a board with the protocol `dfu`, as `VENDOR:PRODUCT` or `VENDOR:PRODUCT:SERIAL` with the numbers in hexadecimal, such as `0483:df11`. By default the only USB device that the board lists. When none matches, the error lists the USB devices that the host found. Excludes `--port` and `--volume`. |
| `--board-identifier <identifier>` | The board of the manifest to flash, when the device cannot tell. By default the one that the Cargo package names. |
| `--erase-all` | Erase the whole flash first, from the lowest offset that the bootloader writes to the end. A protected bootloader stays. On AVR, pages are programmed with `0xFF` up to where the bootloader starts. |
| `--no-verify` | Do not check what was written (MD5, CRC-16 or read-back). |
| `--baud-rate <rate>` | The baud rate to flash at. Default 460800 through a UART bridge on an Espressif board. USB-Serial-JTAG and the ESP32-C2 stay at 115200 baud whatever the value ([Espressif](supported-boards.md#espressif)). On STK500 it is the rate of the bootloader: STK500v1 tries 115200, then 57600; STK500v2 uses 115200 only. SAM-BA and AVR109 ignore it. |
| `--progress <format>` | `human`, `json` or `quiet`. |
| `--json` | Print one JSON document instead of sentences. |

```console
$ nanoflash flash --board boards/esp32-s3.toml
connecting
writing at 0x0
writing at 0x8000
writing at 0x10000
verifying
resetting
flashed esp32-s3-devkitc (esp32-s3, 8 MiB)
  0x0  bootloader  21 KiB
  0x8000  partition-table  3 KiB
  0x10000  application  812 KiB
verified
```

With a layout whose flash size is detected, the warnings come before the report:

```console
$ nanoflash flash --board boards/esp32-s3-detect.toml
...
warning: the chip has 0x800000 bytes of flash, more than the minimum of 0x400000 of the layout, so partitions grew: "storage" from 0xe0000 to 0x4e0000 bytes; the bootloader image must be built for this flash size or with flash size detection
flashed esp32-s3-devkitc-detect (esp32-s3, 8 MiB)
```

On a UF2 board, `flash` copies the file `NANOFLASH.UF2` to the drive and waits up to 10 seconds
for the drive to go away. It prints `accepted by the bootloader` in place of `verified`, because a
UF2 bootloader cannot be read back. `--erase-all` and `--no-verify` do not apply, and `--erase-all`
is refused. When the reset is `uf2-touch-1200` and the board is known, `flash` checks the images
before it touches the port. `read` and `run` refuse a board with the protocol `uf2`, because it
has no serial protocol. See [Flash a UF2 board](../how-to/flash-a-uf2-board.md).

On a DFU board, `flash` writes through the USB device: it erases the pages of each image, writes
the blocks, reads the flash back to verify when the device can upload, and sends the leave command.
A device that cannot be read back gives the warning `not-verified-dfu`, and the report says `not
verified (the device cannot send its flash back)`. `--erase-all` erases the first stretch of
writable pages. After the connection, `flash` refuses a layout in which writing an image would
erase the start of another partition in the same page. `run` refuses a board with the protocol
`dfu`. `flash` refuses `--baud-rate` for a DFU board, and `read` refuses `--baud-rate` and
`--no-stub` for a DFU board. When the manifest has a DFU board and other boards, `flash` and
`read` ask for `--board-identifier`, unless `--port` or a serial transcript says that the device
is a serial port. `--replay` checks the kind of the transcript: a USB transcript for a serial
board, and a serial transcript for a DFU board, are refused with a message that says so. See
[Flash a DFU board](../how-to/flash-a-dfu-board.md).

## `nanoflash read`

Reads the flash of the device on a serial port into a file. [Back up the
flash](../how-to/back-up-the-flash.md) tells which protocols can read.

| Option | Meaning |
| --- | --- |
| `--board <manifest>` | The board manifest (TOML or JSON). By default the board of the Cargo package. |
| `--port <port>` | The serial port. By default the only one that suits the board. |
| `--usb-device <device>` | The USB device of a board with the protocol `dfu`, as for `flash`. Excludes `--port`. |
| `--board-identifier <identifier>` | The board of the manifest to read, when the device cannot tell. By default the one that the Cargo package names. |
| `--partition <name>` | Read this partition of the layout of the board, placed for the flash of the chip. Excludes `--address`. |
| `--address <offset>` | The flash offset to start at, such as `0x7e00`. Needs `--size`. |
| `--size <size>` | The number of bytes to read, such as `4096` or `"32 KiB"`. Needs `--address`. |
| `--output <file>` | The file to write. Required. |
| `--force` | Replace the output file when it exists. |
| `--baud-rate <rate>` | The baud rate, as for `flash`. On Espressif, the rate that the flasher stub uses. |
| `--no-stub` | On Espressif, read through the ROM loader and do not load the flasher stub. The ROM read is slower. See [Back up the flash](../how-to/back-up-the-flash.md#speed). Other protocols ignore it. |
| `--progress <format>` | `human`, `json` or `quiet`. |
| `--json` | Print one JSON document instead of sentences. |

Without `--partition` and `--address`, the command reads the whole flash. nanoflash writes the
bytes to a temporary file in the directory of the output file and renames it at the end, so a
failed or interrupted read leaves no file (a killed process can leave a hidden
`.nanoflash-read-*` file). nanoflash checks the output before it touches the
device: a directory is refused, also with `--force`, and so is an existing file or symbolic link
(also one that points nowhere), unless `--force` is given. When the read is complete and the reset
into the application fails, the file stays, the exit code is 0 and the warning `reset-failed`
tells to press the reset button. A read that the manifest already refuses (an nRF52840)
does not connect. The bootloader area can be read. The board is reset into its application at
the end, also after a failure.

```console
$ nanoflash read --board boards/uno.toml --partition bootloader --output bootloader.bin
connecting
reading 0x7e00..0x8000
resetting
read partition "bootloader" 0x7e00..0x8000 (512 B) of arduino-uno-r3 (atmega328p) to bootloader.bin
```

With `--json`, the document is `{"ok": true, "report": {...}}`. The report has `board`, `chip`,
`partition` (`null` for a range), `offset`, `size`, `warnings` and `output`.

## `nanoflash detect`

Connects to a device and tells what chip it is.

| Option | Meaning |
| --- | --- |
| `--port <port>` | The serial port. Required, unless `--usb-device`, `--protocol dfu` or `--replay` is given. |
| `--usb-device <device>` | The USB device of the protocol `dfu`, as for `flash`. By default `--protocol dfu` looks for the only device `0483:df11`. |
| `--protocol <protocol>` | `espressif`, `samba`, `stk500v1` (alias `arduino`), `stk500v2` (alias `wiring`), `avr109`, `jtag2updi` or `dfu`, when the USB identity of the device does not tell. `dfu` makes `detect` look for a USB device, not a serial port. `--replay` of a USB transcript also takes the USB path, without `--protocol dfu`. |
| `--progress <format>` | `human`, `json` or `quiet`. |
| `--json` | Print one JSON document instead of sentences. |

```console
$ nanoflash detect --port /dev/ttyACM0
protocol espressif
chip esp32-s3
flash 8 MiB
usb 303a:1001
secure download mode no
```

On SAM-BA and AVR boards, the output also has the lines `writable from <offset>` and `writable to
<offset>`, before the `usb` line. `detect` resets the board into its application at the end. On a
device of the protocol `dfu` the chip is `stm32`: DFU does not tell the chip, and the flash size is
the size of the memory named `Flash`. There is no line `secure download mode`. `detect` resets a
DFU device into its application only when it detached the application to identify it: a board in
the DFU mode stays in the DFU mode.

## `nanoflash image build`

Merges the images of a board into one flash image, `0xFF` between them.

| Option | Meaning |
| --- | --- |
| `--board <manifest>` | The board manifest. By default the board of the Cargo package. |
| `--board-identifier <identifier>` | The board of the manifest, when it has several. |
| `--output <file>` | The file to write. |
| `--format <format>` | `binary` (the default) writes the flash image. `uf2` writes a UF2 file: blocks of 256 bytes at the addresses of the memory map (the base address of the flash plus the offset of each image), with the UF2 family of the chip of the board. For the Espressif families (TinyUF2) the file starts at address 0 and holds one image. An erase entry becomes blocks of `0xFF`. Copy the file to the drive of a UF2 bootloader. `--fill` does not apply to it. |
| `--fill` | Pad the image to the flash size of the layout: the minimum of a `detect` layout, or `--flash-size`. |
| `--flash-size <size>` | Build a `detect` layout for this flash size: the partition table is generated for it and the images go where their partitions then are. By default the minimum, because a merged image cannot follow the chip. |
| `--json` | Print one JSON document instead of a sentence. |

```console
$ nanoflash image build --board boards/esp32-s3.toml --fill --output flash.bin
wrote 8388608 bytes to flash.bin
```

## `nanoflash monitor`

Shows what a board writes to its serial port and sends what you type.

| Option | Meaning |
| --- | --- |
| `--port <port>` | The serial port. By default the only one that suits the board, else the only USB serial port. |
| `--board <manifest>` | The board manifest: its USB identities find the port, and `--reset` uses its protocol and reset sequence. By default the board of the Cargo package, if it names one. |
| `--board-identifier <identifier>` | The board of the manifest, when it has several. |
| `--baud-rate <rate>` | The baud rate of the serial output. Default 115200. `1200` is refused for a board whose reset is a 1200-baud touch. |
| `--raw` | Send each key as the terminal encodes it, without waiting for the end of the line. The terminal goes back to its state when the command ends. When standard input is not a terminal, the command does not put a terminal in raw mode: it sends the bytes of standard input to the device unchanged, as it reads them. It does not split lines, does not change line endings, and does not quit on the byte `0x03`. A signal still ends the command. When standard input ends, or a read of it fails, the command goes on without input. With `--json`, a part of a line that waits is given out as a record with `"complete": false` after 100 ms without a byte of the device, or 200 ms after its first byte: see [Partial lines](#partial-lines). |
| `--reset` | Reset the board into its application first, through its bootloader. It needs the protocol of the board: pass `--board`, or use a port with a known USB identity. |
| `--elf <file>` | Decode the defmt frames of this ELF file in the output. A file with no defmt table, or with the `raw` encoding, is an input error. |
| `--progress <format>` | How to report the progress of `--reset`. |
| `--until <text>` | End the run, and pass, when a line of output contains this text. See [End conditions](#end-conditions). |
| `--fail-on <text>` | End the run, and fail with exit code 4, when a line of output contains this text. Repeatable. |
| `--timeout <duration>` | The time limit of the run, such as `30s`, `2m` or `1h`. |
| `--json` | Print one JSON object per line of output, with its time. |

Behaviour:

- Notes go to standard error. The output of the board goes to standard output, byte for byte.
- In line mode (the default), each line of standard input goes to the board with `\n` at its end.
  When standard input ends, the monitor goes on showing the output.
- Ctrl-C quits in both modes, and so does a signal, with exit code 0. With `--until`, `--fail-on`
  or `--timeout`, the exit code is 6, because the run was not complete.
- After it opens a port, the monitor clears DTR and RTS for an Espressif board and for a port
  with an unknown USB identity (a UART bridge), and sets DTR for a board with a known AVR or SAM-BA
  identity.
- When the device leaves, the monitor waits up to 30 s for the same device and opens it again.
- While no port is open (at the start, before the device is there, and after the device left),
  the monitor keeps the input that it reads, up to 64 KiB, and sends it when the port is open.
  When the input that waits would pass this limit, the monitor drops all the input until the port
  is open, and prints one note for each wait.

```console
$ nanoflash monitor --board hardware/nano33ble/manifest.toml
monitoring /dev/ttyACM0 at 115200 baud; Ctrl-C quits
connected to /dev/ttyACM0
boot
```

### JSON lines

With `--json`, standard output has one compact JSON object per line. Each has a `timestamp`
(RFC 3339, UTC, milliseconds).

| Record | Fields |
| --- | --- |
| A line of output | `line`. `"complete": false` is added for a part of a line without its line feed: the output ended or was cut, or, with `--raw`, the device sent no byte for 100 ms, or the part waited 200 ms. See [Partial lines](#partial-lines). |
| `connected` event | `event`, `port`. |
| `disconnected` event | `event`. |
| `error` event | `event`, `errors`. A failure is the last line. |
| `result` event | `event`, `result`, and `matched` and `line` when a line decided. The last line of a run with end conditions. See [End conditions](#end-conditions). |
| A defmt frame | `defmt`: `level`, `message`, `device_timestamp`, `location` (`file`, `line`, `module`, or `null` without debug information). |
| `malformed_defmt_frame` event | `event`. |

```console
$ nanoflash monitor --port /dev/ttyACM0 --json
{"timestamp":"2026-11-24T09:30:01.250Z","event":"connected","port":"/dev/ttyACM0"}
{"timestamp":"2026-11-24T09:30:01.412Z","line":"boot"}
{"timestamp":"2026-11-24T09:30:09.870Z","event":"disconnected"}
```

#### Partial lines

A record `line` has `"complete": false` when it holds a part of a line. Four cases give one:

- the output ended before a line feed (the end of the run, or the device left);
- the line is longer than 64 KiB and the monitor cut it;
- a defmt frame interrupted the line;
- with `--json` and `--raw` together, a part of a line waited and the device sent no byte for
  100 ms, or the first byte of the part came 200 ms ago. The second limit gives out a part of a
  device that sends a byte every 50 ms and never pauses. The monitor gives out the part and
  clears it. The next bytes start a new record. A part that ends inside a character of several
  bytes keeps the bytes of that character for the next part.

The last case shows a prompt, such as `$ `, and the echo of typed keys before the line feed of the
device. A record of this case carries the exact text of its bytes, also a carriage return at its
end. The record that ends the line has no `complete` and holds only the bytes after the previous
part. A program that needs the whole line joins the records of a line. The line ends with the
first record that has no `complete`, and with any record that is not a `line` record, such as a
`defmt` record or the event `disconnected`: a part before such a record is never continued.
Without `--raw`, or without `--json`, nothing changes: the output of a line has one record, and
the human output shows every byte at once. A record that is cut at 64 KiB looks like a part, so a
joined line can be longer than the line that the end conditions check: they treat the cut as a
line end. The `--until` and `--fail-on` texts see the whole line: see [End
conditions](#end-conditions).

A replayed session (`--replay`) has no pauses. It gives out the waiting part when its transcript
waits for input or reaches a `! timeout` step, so the records do not depend on the speed of the
reads.

### defmt frames

A frame is shown on its own line as `[INFO ] message (file:line)`. The location is shown only when
the ELF file has debug information for the statement. The timestamp of the firmware, if it defines
one, comes first. A frame that cannot be decoded is shown as `[MALFORMED defmt frame]`. See
[Decode defmt logs](../how-to/decode-defmt.md) and [The serial monitor and
defmt](../explanation/monitor.md#the-defmt-decoder).

## `nanoflash run`

Flashes an application, then shows what it writes to its serial port: a runner for Cargo.

| Option | Meaning |
| --- | --- |
| `<image>` | The firmware to flash: the ELF file that Cargo builds, or a binary or Intel HEX image. Options may come before or after it. |
| `--board <manifest>` | The board manifest. The image replaces the one of its `firmware` partition. By default the board of the Cargo package. |
| `--board-identifier <identifier>` | The board of the manifest, when it has several. |
| `--port <port>` | The serial port. By default the only one that suits the board. |
| `--erase-all` | As for `flash`. |
| `--no-verify` | As for `flash`. |
| `--baud-rate <rate>` | The baud rate of the serial output. Default 115200. |
| `--flash-baud-rate <rate>` | The baud rate to flash at, as `--baud-rate` of `flash`, with the same exceptions. |
| `--no-monitor` | Only flash. The output is then the output of `flash`. |
| `--raw` | As for `monitor`. With `--remote`, standard input can also be a terminal or a pipe: see "Raw input" in [Remote mode](#remote-mode). Conflicts with `--no-monitor`. The command flashes first and sends the input after that. |
| `--progress <format>` | How to report the progress of flashing. |
| `--until <text>` | End the run, and pass, when a line of output contains this text. See [End conditions](#end-conditions). Conflicts with `--no-monitor`. |
| `--fail-on <text>` | End the run, and fail with exit code 4, when a line of output contains this text. Repeatable. Conflicts with `--no-monitor`. |
| `--timeout <duration>` | The time limit of the monitor, counted from the end of flashing, such as `30s`, `2m` or `1h`. Conflicts with `--no-monitor`. |
| `--json` | One JSON document with `--no-monitor`, else one JSON object per line. The first line is the event `flashed` with the report of `flash --json`. |

Behaviour:

- The image replaces the application image of the board. With a layout, this is the image of the
  one partition with the role `firmware` (by name or by offset); the image is added when the
  manifest has none. Without a layout, it is the only image of the board. The new image targets
  the partition by name, has the absolute path of the file and has no digest, because the file
  changes at every build.
- A layout with no `firmware` partition or with several, a manifest with several images for the
  `firmware` partition, and a board without layout that lists no image or several images, are
  input errors that name the board, the partitions and the offsets.
- `flash` resets the board into its application, so the monitor does not reset it again. It opens
  the `application-devices` of the board, else the exact USB identity that the port had before
  flashing, else the path of the port when it has no USB identity, and waits up to 30 s.
- When the board starts in its bootloader and lists no `application-devices`, the identity is the
  one of the bootloader, and the application never matches it: the monitor waits 30 s and fails.
  List the `application-devices` of the board to avoid it.
- When the image is an ELF file with a defmt table, the monitor decodes the defmt frames. When the
  table cannot be used, `run` writes a note on standard error and does not decode.

```console
$ nanoflash run firmware.elf --board boards/nano33ble.toml --json
{"timestamp":"2026-11-30T09:30:01.250Z","event":"flashed","report":{"board":"arduino-nano-33-ble",...}}
{"timestamp":"2026-11-30T09:30:03.011Z","event":"connected","port":"/dev/ttyACM0"}
{"timestamp":"2026-11-30T09:30:03.412Z","line":"hello from the sketch"}
```

### End conditions

`monitor` and `run` can end by themselves, so that a run on a device passes or fails like a test.
A board on a serial bootloader has no exit signal, so the end of a run comes from the output and
from a time limit.

```console
$ nanoflash run firmware.elf --until "all tests passed" --fail-on "panicked" --timeout 60s
...
result: passed, found "all tests passed"
$ echo $?
0
```

- A line is a line of text that the device wrote, or a defmt record as `[INFO ] message`: the
  level in capital letters, then the message. The level is padded to 5 characters, so `--fail-on
  "[WARN]"` never matches: write `"[WARN ]"`, or just `WARN`. The timestamp of the device and the
  location of the statement are not part of the line. A text is a plain substring, not a pattern,
  and it is case sensitive. An empty text is an input error.
- A line is checked when it is complete. A text that a read splits between two chunks is found.
  A text that the records of `--json` with `--raw` split (see [Partial
  lines](#partial-lines)) is found too: the check sees the whole line, up to 64 KiB, when it
  ends, and not the parts. The unfinished line is checked when the run ends, so a last line
  without a line feed counts at the end only: an `--until` text on such a line does not end the
  run before that, also when a pause of the device gave out a part of it. A line that is longer
  than 64 KiB is cut, and a text that spans the cut is not found.
- For each line, `--fail-on` is checked before `--until`, and the `--fail-on` texts in the order
  given. The first line that matches ends the run. A line after it is not used.
- `--timeout` takes an integer and a unit: `ms`, `s`, `m` or `h`, such as `30s`. A space between
  them is allowed. A fraction such as `1.5s` is refused. It must not be zero and must not be
  longer than 7 days. It starts when the monitor starts, which is the end of flashing for `run`.
  While a port is open, every read waits at most 20 ms, so the limit passes with that precision,
  and the monitor reads at least once before it checks the limit. While the monitor waits for a
  device, it checks the limit between two tries, 250 ms apart, so the limit passes with that
  precision plus the time of an open.
- With `--until`, the limit failing the run is exit code 5. Without `--until`, the limit ends the
  run and it passes if a device was open all the time: this is a smoke run, for example
  `--fail-on panicked --timeout 10s`.
- A pass needs evidence: an `--until` line, or the whole time limit with a device. The limit that
  passes while no port is open is never a pass. It is the error of the wait for the device, exit
  code 2 with the target in the message, with or without `--until`. A firmware that crashes and
  drops its USB device therefore fails.
- Ctrl-C, a signal (`SIGINT`, `SIGTERM` or `SIGHUP`) or a closed standard output before the run
  is complete gives exit code 6, whatever the end conditions are, because a supervisor that kills
  the command, a dropped terminal and a closed pipe look like a quit and prove nothing. A run
  with only `--fail-on` has no end of its own: set `--timeout` to give it one.
- `--until` without `--timeout` waits for ever on a device that stays silent. A CI job must always
  set `--timeout`.
- A device that leaves and does not come back within 30 s is the error of exit code 2, as without
  end conditions. The last line is then the event `error`, not `result`.
- The end conditions start with the monitor, after the flash for `run`. A signal during the flash
  is not a quit of the monitor: it ends the command as it ends `flash`, and the exit code is not
  6. `SIGKILL` cannot be caught, so the command ends without a result.
- Without any of the three options, nothing changes: the monitor runs until the user quits, and
  no result is printed.
- The end conditions need no terminal. In line mode, standard input is read by a thread and is
  forwarded to the device. When it is closed, empty or `/dev/null`, the monitor goes on and the
  end conditions end the run. `--raw` needs no terminal either: see `--raw` of `monitor`.

| Result | Exit code | When |
| --- | --- | --- |
| `passed` | 0 | A line contains the `--until` text. Or the limit passed with a device open and there is no `--until`. |
| `failed` | 4 | A line contains a `--fail-on` text. |
| `timed-out` | 5 | The limit passed and the `--until` text did not appear. |
| `interrupted` | 6 | Ctrl-C, a signal or a closed pipe stopped the run before it was complete. |

The result is the last output. With `--json`, it is the last line, the event `result`, with the
fields `result` (`passed`, `failed`, `timed-out` or `interrupted`), and `matched` (the text) and
`line` (the line) when a line decided. Without `--json`, it is one line on standard error that
begins with `result:`.

```console
$ nanoflash run firmware.elf --until "all tests passed" --fail-on panicked --timeout 60s --json
...
{"timestamp":"2026-12-07T09:30:04.100Z","line":"thread main panicked at src/main.rs:12"}
{"timestamp":"2026-12-07T09:30:04.100Z","event":"result","result":"failed","matched":"panicked","line":"thread main panicked at src/main.rs:12"}
```

### Remote mode

`nanoflash run --remote <address> --target <name> <image>` does not use a board on this machine.
It sends the image to a hardware test server, which flashes a board and watches it, and it prints
what the server streams as if the board were local. The server keeps the run as a resource, so the
command can read the output again after a cut, forward its standard input to the run and cancel
the run. [Run a hardware test
server](../how-to/run-a-hardware-test-server.md) describes the server, and [Flash and monitor with
cargo run](../how-to/use-the-cargo-runner.md#run-on-a-board-of-a-hardware-test-server) shows how to
use the mode as a Cargo runner.

| Option | Meaning |
| --- | --- |
| `--remote <address>` | The address of the server: `http://` or `https://`, with a host and optionally a port and a path prefix, such as `https://tests.example.com`. The command adds `/targets/<name>/runs` and `/runs/<identifier>` to it. |
| `--target <name>` | The target of the server that runs the image. Required, except with `--list-targets`. The name has letters, digits, `.`, `_` and `-`, and is not `.` or `..`: the name is a segment of the path, and a proxy that normalises paths must not send the request to another path. Any other name is an input error with no request. |
| `--list-targets` | Print the targets of the server, with `busy` or `free` for each, and stop. The command takes no image, no `--target` and no end condition, `--queue-wait` or `--raw` then, and refuses them with exit code 1. With `--json`, one document: `{"ok":true,"targets":[{"name":"...","busy":false}]}`. |
| `--until <text>`, `--fail-on <text>`, `--timeout <duration>` | The end conditions of the run, with the rules of [End conditions](#end-conditions). The server checks them. The command checks the three values before it connects, and it refuses a bad value with exit code 1 and no request. It sends the limit as a whole number of seconds, or of milliseconds when the limit is not a whole number of seconds. |
| `--queue-wait <duration>` | The longest total time to wait for a place when the queue of the server is full, so that the server cannot create the run. The duration has the form of `--timeout` and cannot be zero. Without the option, the command does not send again. The option does not limit the time that a created run waits for its board: the `queue-wait` of the server does. |
| `--json` | Print the lines of the server unchanged, one JSON object per line. |

The mode uses the environment variable `NANOFLASH_TOKEN`: the command sends its value in the
header `Authorization: Bearer <token>` of every request. The command has no option for the token,
because the arguments of a command are visible to the other users of the machine. A missing or
empty variable is an input error, and the command sends nothing. The command never prints the
token. With an `http://` address, the token and the image cross the network without encryption: use
`https://` for a network that you do not control.

`--remote` refuses the options of a local board: `--board`, `--board-identifier`, `--port`,
`--erase-all`, `--no-verify`, `--flash-baud-rate`, `--no-monitor` and `--progress`. The
server chooses the board, the baud rate and the flash options, so the command ignores
`--baud-rate`. `--raw` works with `--remote`: see "Raw input" below. `--list-targets` refuses it.
The options `--target`, `--list-targets`, `--until`, `--fail-on`, `--timeout` and
`--queue-wait` need `--remote`. `--until`, `--fail-on` and `--timeout` work with and without it.

Behaviour:

- **The request.** `POST <address>/targets/<name>/runs` with the file as the body
  (`application/octet-stream`). The command writes the end conditions as query parameters, with
  every byte except `A-Z a-z 0-9 - . _ ~` percent-encoded: `until`, `fail-on` (once for each
  `--fail-on`), `timeout` and `raw` (`raw=true`, only with `--raw`: without `--raw`, the command
  sends no `raw` parameter, so that a server of an older version works). The command reads the
  whole image before it connects, so a file that
  cannot be read is an input error with no request. The server answers `201` with the run, a JSON
  object with the member `identifier`. The command uses only that member to build the addresses
  of the next requests: `<address>/runs/<identifier>`, and `/output`, `/input` and `/cancel`
  below it. The server creates the run when it holds the whole image. A run waits in the queue of
  its target until the board is free.
- **The output.** `GET <address>/runs/<identifier>/output?from=<n>&follow=true`. The server
  streams one JSON record per line (`application/x-ndjson`), also while the run waits in the
  queue. An empty line is a keep-alive line of the server: the command skips it. Without
  `--json`, the command prints the records of `nanoflash run --json` as the local command prints
  them: the device lines on standard output, a defmt frame on its own line as in the local
  monitor, the report of the flash as the sentences of `flash`, and the notes `connected to ...`
  and `the device left` on standard error. The record `server-log` (standard error of the remote
  command) goes to standard error. A record that the command does not know is left out. With
  `--json`, the command writes each line as the server sent it, the records of the server
  included. A record can have 1 MiB (1048576 bytes) of content, without its line ending. A
  longer record ends the command with exit code 2. A line that is not JSON is not written: it
  ends the command with an `error` record.
- **The result.** The last line is always
  `{"record":"server-result","exit-code":<n>,"stopped-by":<text or null>,"timed-out-by-server":<bool>}`.
  The command exits with `exit-code`. A code that does not fit an exit status, such as a negative
  number, becomes 1. When `stopped-by` is `"deadline"` or `timed-out-by-server` is `true`, the
  command also writes a note on standard error. When `stopped-by` is `"output-limit"` or
  `"storage-failure"`, the command also writes a note on standard error: the output of the run is
  not complete.
  The exit code is then the `exit-code` of the run, which can be the exit code of a command that
  ended by itself. A run that never left the queue has `exit-code: null`.
  The command then fails with exit code 2 and a message for the value of `stopped-by`:
  `queue-wait` (the run waited for the board for the `queue-wait` of the server and did not
  start), `cancel` (the run was cancelled on the server before it started) and `shutdown` (the
  server stopped before the run started).
- **A cut output.** The command counts the complete, non-empty lines that it received. A last
  line without its line ending is not complete: the command drops it and does not count it. When
  the connection fails, or the server ends the response before `server-result`, the command asks
  `GET <address>/runs/<identifier>`:
  - When the run is `finished`, the server holds all its records. The command reads the rest with
    `follow=false` and ends with the exit code of `server-result`. When the output has no
    `server-result` after that, the command ends with the `exit-code` and the `stopped-by` of the
    run. When the output has fewer records than the member `records` of the run, the command
    waits and reads again, as below.
  - When the server answers `404` for the run (the output request can answer it too), the run is
    lost, for example because the server restarted. The command fails with exit code 2 and the
    message `the run is lost: the server no longer has it, it may have restarted`.
  - Otherwise the command waits 1 second, then 2, 4, 8 and 16 seconds, then 30 seconds each
    time. The last wait is shortened, so that the waits add up to 300 seconds and no more. The
    command then asks again `output?from=<count>&follow=true`, so each record is printed once.
    It writes a note on standard error for each wait, but not with `--json`. A response that
    gives at least one line, a record or an empty keep-alive line, starts the waits again from 1
    second. The command gives up with exit code 2 when the waits since that response add up to
    300 seconds. The message names the identifier of the run. The command then cancels the run
    (see "A failure after the creation"), and the run goes on on the server only when the server
    does not confirm the cancel. The status `408`, `429` and the statuses 5xx of the output
    request count as a cut. Any other status, such as `401`, ends the command.
- **Standard input.** After the server has created the run, the command reads the lines of its
  standard input and sends each line with `POST <address>/runs/<identifier>/input`, one request at
  a time, in order. The body is the line with `\n` at its end, whatever its line ending was, as
  the local `run` sends the lines to the device. The server writes the line to the standard input
  of the command of the run, and `nanoflash run` on the server sends it to the board. A line
  without a line end at the end of the input is sent with `\n`. A line of more than 65536 bytes
  goes in several requests. A new run is `queued` until the server has a board for it, and the
  server refuses input to a run that is not `running` with `409` (the problem type
  `run-not-running`). The command then asks for `GET <address>/runs/<identifier>`. While the run
  is `queued`, the command waits (1 second, doubling up to 5 seconds) and sends the same bytes
  again, so that input that comes before the start reaches the run. The `queue-wait` of the
  server ends a run that stays queued, and the forwarding stops with the command. When the run
  is `running`, its command has closed its standard input, unless the run started after the
  refusal: the command sends once more, and a second refusal ends the forwarding. The answer
  `409` with the problem type `run-finished`, a run that is `finished` and the answer `404` end
  the forwarding without a message. The answer `503` means that the pipe of the command is
  full: the command waits for `Retry-After` seconds (at least 1), sends the rest of the line
  that the server did not write, and stops with a note on standard error after 10 tries in a
  row that wrote nothing. A try that wrote bytes does not count. Any other failure, and a
  failure of the connection, stops the forwarding with a note: the server can have the line
  already, and a second copy would reach the board twice. The notes of the forwarding go
  through the same lock and mode as the other notes: with `--json` there is no text note, and
  there is none after the result. The forwarding stops when the command has finished. The output
  does not depend on the input: the run goes on when the forwarding stops. Each request has a
  limit of 30 seconds.
- **Raw input.** With `--raw`, the command sends `raw=true` in the creation request, and the
  server starts the command of the run with `--raw`. The command sends the bytes of its standard
  input unchanged, without waiting for a line end. Each request of input carries all the bytes
  that came since the previous request, at most 65536 bytes, one request at a time. The retry
  after `503`, the wait for a `queued` run and the end of the forwarding are the same as in line
  mode.
  - With a terminal on standard input, the command puts the terminal in raw mode when the
    server has created the run. Until then, Ctrl-C is a signal. The command sends each key as
    the terminal encodes it, as `nanoflash monitor --raw` does. The keys that come together go in
    one request, so a key reaches the board after one HTTP round trip: the latency of a key is
    the latency of the network and of the server. The output of the board shows as it comes: the
    run command on the server gives out a part of a line after 100 ms of silence of the board, or
    200 ms after its first byte (see [Partial lines](#partial-lines)), so a prompt or the echo of
    a key shows before the line feed, and the command prints it without a line feed. Ctrl-C
    cancels the run. The exit code is 6 when an end condition is set, else 0. The command puts
    the terminal back in its mode when it ends, after a failure, after a signal and after a
    panic. After an error of the terminal, the command stops sending keys and puts the terminal
    back in its mode: Ctrl-C is then a signal again. While the terminal is in raw mode, the
    command writes a carriage return before each line feed that it writes to a terminal, also
    with `--json`, and its notes end with a carriage return and a line feed. When standard output
    is not a terminal, the records of `--json` are as the server sent them.
  - Without a terminal on standard input, the command reads standard input with `read` and sends
    the bytes unchanged. The byte `0x03` is a byte like the others, and the end of the input
    ends the forwarding.
  - `--raw` needs a server of this version, and a command on the server that accepts `--raw`
    when its standard input is a pipe. A server of an older version refuses the unknown parameter
    with `400` and the problem type `bad-parameter`: the command ends with exit code 1 and the
    message `the server refused the parameters`.
- **A full queue.** The status 503 with the problem type `queue-full`, without a problem type, or
  with a type that names no problem after `#` (such as `about:blank` of a proxy), means the queue of
  the server is full. A proxy in front of the server can answer 429 (too many requests), and the
  command treats it as a full queue. The status 503 with the type `server-stopping` or
  `server-failure` ends the command at once with exit code 2 and the message
  `the server is stopping` or `the server failed`, followed by the `detail` of the server. A 503
  that names another problem after `#` also ends the command at once, with the message
  `the server is not available`. With `--queue-wait`, the command waits for the seconds of the
  header `Retry-After` (5 seconds when the header is absent or is a date, and at least 1 second,
  also for `Retry-After: 0`), writes a note on standard error and sends the image again. It stops
  when the next wait would pass `--queue-wait`, or after 100 tries, and reports the error of the
  server. This applies to the creation of the run. After the creation, a run that waits for its
  board is a `queued` run: the command waits for the output, and the `queue-wait` of the server ends
  the wait.
- **The time limits.** The connection must open within 10 seconds. Each request of the creation
  and of the output must end within `--timeout` plus 20 minutes, or within 80 minutes without
  `--timeout` (60 minutes plus 20 minutes). The extra 20 minutes cover the queue and the flash,
  which happen before the first device line. After a cut, the next request has a new limit. The
  request for the state of the run has a limit of 30 seconds, a request of input has 30 seconds
  and the cancel has 2 seconds. The default `queue-wait` of the server is 15 minutes. A
  server that has a longer `queue-wait` can keep a run queued for more time than the output
  request of the client allows. The client then reads the output again, as after a cut.
- **Proxies.** For an `https://` address, the command uses the proxy of the environment
  (`ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY`, in capital or small letters). The
  proxy opens a TLS tunnel and does not see the token. For an `http://` address, the command
  never uses a proxy: the proxy would read the token and the image in clear. The command
  connects to the server directly, and `http://` is for a network that you control.
- **A failure after the creation.** When the command cannot follow the output of a run that is
  not finished (its standard output is closed, a record is not valid, the waits reach 300
  seconds, or the server gives a status that ends the command), it sends
  `POST <address>/runs/<identifier>/cancel` once, with a limit of 2 seconds, so that the run does
  not hold the board. The answers `202`, `404` and `409` are a success. When the cancel fails, the
  command writes the same note as for a signal. The exit code is the one of the failure.
- **Signals.** Ctrl-C, `SIGINT`, `SIGTERM` and `SIGHUP` end the command at once, from just before
  the first request on: while it uploads the image, while it reads the stream and while it waits for
  a place in the queue. A signal before that, while the command checks its arguments and reads the
  image, has its usual effect. When the server has created the run, the command first sends
  `POST <address>/runs/<identifier>/cancel` with a limit of 2 seconds: the server stops a running
  run (it kills the command and recovers the board before the next run) and removes a queued run
  from the queue. The answers `202`, `409` (the run is over) and `404` (the server no longer has the
  run) are a success. When the cancel fails, the command writes
  `the server did not confirm the cancel: the run ends at its time limit on the server` on standard
  error, and the run goes on until its time limit on the server. A signal while the command waits
  for a place in a full queue, or while it uploads the image, sends no cancel: the server has no run
  then. A signal after the run has finished sends no cancel either. A record that comes after the
  signal does not end the run, and the command does not print the result of the run after the
  signal: the output holds one result, `interrupted`, and the command exits with 6, not with the
  exit code of the run that it cancelled. The command waits for the handler of the signal before it
  returns. As on a local run, the command with an end condition closes an open line of the device
  with a line feed, writes `result: interrupted, the run was not complete` on standard error (with
  `--json`, the record `result` as the last line of standard output) and exits with 6. Without an
  end condition it exits with 0 and writes nothing. A signal during `--list-targets` has its usual
  effect.
- **Signals and results.** The result is the last output and the only one. When the command has
  written the result of the run (the record `result`) and `server-result` has not come, a signal
  prints nothing more and the command exits at once with the exit code of that result: 0 passed,
  4 failed, 5 timed out, 6 interrupted, 0 for a record without `result` (a run that no end
  condition decided), and 1 for a `result` word that the command does not know. A signal before
  the command has written that result writes `interrupted` and exits with 6. The server sends
  `server-result` after the command of the run ended and its output is read, so the two records
  can be apart. If `server-result` arrives, its `exit-code` is the exit code of the command, as
  always. When the server has sent its `server-result`, a signal changes nothing, and the exit
  code is the one of the server.
- **Signals and a full pipe.** A reader that has stopped reading the output can block the command in
  a write. The signal still ends the command: after 3 seconds the command exits and writes nothing.
  The exit code is the code of the result that the command has written or is writing: the result of
  the run, the result of the server, or the failure that the command reports. When the signal
  handler is writing its own `interrupted` result, or when no result is decided, the code is the one
  of the signal ending (6 with an end condition, else 0). The exit can cut a line that the command
  was writing, so the last line of a `--json` output can be partial. Without a reader that stops,
  this does not happen.
- **Redirects.** The command follows none: it would send the token and the image to an address
  that you did not choose. The error names the `Location` of the server. Give that address to
  `--remote`.
- **TLS.** `https://` addresses work with certificates that chain to the root certificates of
  Mozilla, which the command holds (the `webpki-roots` crate). The TLS provider is `ring`. It
  compiles C and assembly code into the command and links no library of the system. The command
  does not read the certificates of the system, so a server with a private certificate
  authority needs a reverse proxy with a public certificate.
- **Control characters.** The server is not the device. The command replaces some characters
  with U+FFFD in every text that the server writes: the `server-log` notes, the messages of
  errors, the notes of the result, the names of the targets and the names in the report of the
  flash. The characters are the control characters of Unicode (C0, DEL and C1, so the line
  feed and the carriage return too), the separators U+2028 and U+2029, and the controls of the
  direction of the text (U+202A to U+202E and U+2066 to U+2069). The tab stays. An escape
  sequence, such as OSC 52, cannot act on your terminal, and a text of the server cannot start a
  line that looks like a line of the command, such as `result: passed`. A text of several lines
  becomes one line. The lines of the device and the defmt frames are text of the device. They
  stay as the device wrote them, as on a local run. With `--json`, the command writes the lines
  of the server unchanged, and the objects of its own `error` records keep the raw text of the
  server: JSON escapes the control characters.
- **A failure.** The command prints a failure as the other commands do: `error: <message>` on
  standard error, and with `--json` the last JSON line, an `error` event with the same objects as
  `run --json` (and, for `--list-targets --json`, the document `{"ok":false,"errors":[...]}`). For
  an answer of the server, the message has the status and the `detail` text of the problem detail
  that the server sends (the member `error`, when the body has no `detail`), such as
  `the server refused the token (HTTP 401): token not accepted`.
- **An old server.** A server of the interface before the runs, the old
  `POST <address>/targets/<name>/run`, answers the creation with `404` and a JSON body that has the
  member `error` and no `type`. The command then fails with exit code 1 and the message
  `the server is older than this client: update nanoflash-server`. It does not use the old
  endpoint. A new server answers the old endpoint with `410` for a client of version 0.2.0 or
  older. That client prints `the server refused the request (HTTP 410): this server has a new
  interface: update nanoflash to use it`.
- **The feature.** The mode is the default feature `remote` of the crate `nanoflash-cli`. The
  release archives have it. A build with `--no-default-features` refuses `--remote` with an input
  error that names the feature.

#### Exit codes of the remote mode

| Code | Meaning |
| --- | --- |
| The `exit-code` of `server-result` | The run ended on the server. The code is the exit code that `nanoflash run` gives on the machine of the server, so the table of [Exit codes](#exit-codes) applies: 0 passed, 1 input error, 2 device error, 3 verification failure, 4 a `--fail-on` text, 5 the timeout, 6 a signal. When a signal stops the command of the server, the code is 128 plus the number of the signal (137 when the server kills it, because it sends `SIGKILL`). The code is 255 when the server cannot start the command or cannot get its exit status, for example when a command that it killed does not end within 5 seconds. A code that is not between 0 and 255 becomes 1. A code of 1 or 2 from the server can look like the codes below: the command prints no `error:` line for a result of the run, and the last record, `server-result`, tells it. |
| 6 | A signal stopped the command on this machine while an end condition was set. The code is the same as for a signal on the server. See Signals above. |
| 1 | Input error: a bad option, a missing token, an image that cannot be read, a server of the old interface (see An old server), or a refusal of the server before the run (400 bad parameters, 401 and 403 authentication, 404 unknown target, 413 image too large, any other 4xx status except 408 and 429, a redirect). |
| 2 | Failure of the device, the server or the connection: the server cannot be reached, the status is 408 (the server gave up waiting for the request, which can pass), 429 or 503 (the queue is full and the command did not wait or waited in vain, or the server is stopping or failed) or any other 5xx, the status is a success that the command does not expect, the connection does not come back within 300 seconds of waits, or the server has lost the run. A run that never started also gives 2: the `queue-wait` of the server ended its wait, a cancel removed it from the queue, or the server stopped before it started. The message tells which. When the connection does not come back, the command cannot tell whether the run ended. Check the server. |

## `cargo nanoflash`

`cargo-nanoflash` is the same command under the name that Cargo looks for to run a subcommand.
Cargo runs `cargo-nanoflash nanoflash <arguments>`. The binary drops the first argument when it is
exactly `nanoflash`, once, then runs the command. Run directly, without that name, it behaves alike.
The output, the errors and the exit codes are those of `nanoflash`, `--help`, `--version` and a bad
option with `--json` included, because both binaries call the same function. Cargo sets no variable
for a subcommand, so the package is found from the working directory.

`cargo nanoflash flash` only flashes. It does not build the firmware.
