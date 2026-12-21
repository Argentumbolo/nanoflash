# Supported boards and protocols

nanoflash flashes these chips natively and in the browser. Each protocol is one backend and, in the
browser, one WebAssembly module (the four AVR protocols share the `avr` module).

## Summary

| Protocol (`protocol =`) | Chips (`chip =`) | Boards | Verify | Images |
| --- | --- | --- | --- | --- |
| `espressif` | `esp32`, `esp32-s2`, `esp32-s3`, `esp32-c2`, `esp32-c3`, `esp32-c5`, `esp32-c6`, `esp32-h2`, `esp32-p4` | Any board with an Espressif chip, through its ROM loader | MD5 | Binary, Intel HEX, ELF (application image) |
| `samba` | `nrf52840` | Arduino Nano 33 BLE | CRC-16 (`Z`) | Binary, Intel HEX, ELF |
| `samba` | `samd21g18a`, `samd21j18a`, `samd21e18a` | Arduino SAMD21 boards, such as the MKR WiFi 1010 | CRC-16 (`Z`) | Binary, Intel HEX, ELF |
| `stk500v1` (alias `arduino`) | `atmega328p` | Arduino Uno, Nano, Pro Mini (Optiboot, ATmegaBOOT) | Read-back | Binary, Intel HEX, ELF |
| `stk500v2` (alias `wiring`) | `atmega2560` | Arduino Mega 2560 (the wiring bootloader) | Read-back | Binary, Intel HEX, ELF |
| `avr109` | `atmega32u4` | Arduino Leonardo, Micro, Pro Micro (Caterina) | Read-back | Binary, Intel HEX, ELF |
| `jtag2updi` | `atmega4809` | Arduino Nano Every | Read-back | Binary, Intel HEX, ELF |
| `dfu` | `stm32f411` and the other chips whose system bootloader speaks DfuSe (the chip name is the one of the manifest: DFU does not tell it) | STM32 boards in the DFU mode, such as the WeAct Black Pill F411. Checked against a simulator only | Read-back, when the device can upload | Binary, Intel HEX, ELF |
| `uf2` | `rp2040`, `nrf52840`, `nrf52833`, `samd21`, `samd51`, `esp32-s2`, `esp32-s3`, `esp32-s31`, `esp32-p4`, or `uf2:0x<family>` | Boards with a UF2 bootloader: Raspberry Pi Pico, Adafruit Feather nRF52840, boards with an ESP32-S2, ESP32-S3, ESP32-S31 or ESP32-P4 that run TinyUF2 | None: accepted, not verified | Binary, Intel HEX, ELF, UF2 |

The browser package reads binary and Intel HEX images only: its WebAssembly modules do not have
the `elf` feature. The ESP8266 is not supported. CMSIS-DAP (in the command only) and Nordic serial
DFU are planned. The browser package has no `dfu` module yet.

## Espressif

- The board resets into its ROM loader through DTR and RTS (`espressif-classic`, through a UART
  bridge) or through the USB-Serial-JTAG peripheral (`espressif-usb-serial-jtag`, USB identity
  `303a:1001`).
- The default baud rate is 460800 through a UART bridge. USB-Serial-JTAG and the ESP32-C2 stay at
  115200 baud. When the caller asks for another rate on one of them, the flash goes on at 115200
  baud and nanoflash reports a note with the reason. The USB-Serial-JTAG peripheral has no baud
  rate. The ESP32-C2 ROM loader computes its rates for a 40 MHz crystal, which many boards replace
  with a 26 MHz one. A request for 115200 baud gives no note.
- Writes are compressed, except on the ESP32. Writes and erases use the ROM loader: it supports
  compressed writes and MD5. Only reads use a flasher stub (see the last item of this list).
- In secure download mode, the ROM refuses `SPI_FLASH_MD5`, so what was written is not read back
  (`not-verified-in-secure-download-mode`).
- An ELF image goes to a `firmware` or `update` partition at a multiple of `0x10000`. The command
  turns it into an application image with `espflash` 4.7. The library and the browser package
  refuse ELF images on Espressif.
- With a `detect` layout, build the bootloader for the flash size or with flash size detection.
- `nanoflash read` loads a flasher stub into the RAM of the chip and reads with the stub command
  `READ_FLASH`: packets of 4096 bytes, each one acknowledged, then a check of the whole command
  (at most 256 KiB) with the MD5 digest that the stub sends. A wrong digest makes nanoflash read
  the command again, up to 3 times. The stub changes the baud rate itself, after it started at
  115200 baud. The ESP32-P4 has no stub in nanoflash and reads through the ROM loader. If the stub
  does not start, nanoflash says so, resets the board and reads through the ROM loader (this needs
  a reset sequence with lines). An ESP32-S3 with secure boot also reads through the ROM loader: a
  bug of its ROM stops the stub. The option `--no-stub` always reads through the ROM loader: the
  command `READ_FLASH_SLOW`, 64 bytes at a time, with a
  check of every chunk of 64 KiB with `SPI_FLASH_MD5`. A read of 4 MiB takes about 3.4 minutes
  through the ROM loader at 460800 baud, and about 46 seconds through the stub at 921600 baud
  (computed, see [Back up the flash](../how-to/back-up-the-flash.md#speed)). A read is refused in
  secure download mode: the ROM refuses `MEM_BEGIN` and `SPI_FLASH_MD5`. The stub keeps running
  after a read, so the board needs a reset sequence to start the application again (see [Back up
  the flash](../how-to/back-up-the-flash.md)).

## USB DFU (STM32 system bootloader)

The system bootloader of an STM32 shows a USB device (`0483:df11`) that speaks DFU 1.1 with the
DfuSe extension of STMicroelectronics. The guide [Flash a DFU board](../how-to/flash-a-dfu-board.md)
has the steps. The backend is checked against a simulator and transcripts that the simulator made.
It has not run on a real board.

- The device is a USB device, found by its USB identity. The functions are `flash_usb`, `read_usb`
  and `detect_usb` in the library, and `nanoflash flash`, `read` and `detect` call them for a board
  with the protocol `dfu` (`--usb-device`). `run` refuses such a board.
- The layout string of the memory (`@Internal Flash /0x08000000/04*016Kg,...`) tells the pages.
  The backend erases whole pages, one command for each page, and never the command that erases
  the whole chip. It erases the last page of an image whole.
- **Partitions and pages.** After the connection `flash` refuses a layout in which a partition
  starts after the end of an image and in the page that the backend erases for the end of that
  image. The error names both partitions and the page. `--erase-all` skips this check. A DFU 1.1
  device has no pages and no check.
- **Verify.** `DFU_UPLOAD` reads the flash back. A device that cannot upload, or a DFU 1.1 device
  that is not manifestation tolerant, is not verified (`not-verified-dfu`).
- **Read protection.** nanoflash never sends the command that removes it: the chip would erase
  its whole flash.
- **Reset.** The leave command makes the chip start the application. When the board stays in its
  bootloader after a good flash, the warning `reset-failed` tells to press the reset button.
- **Detach.** A board with a run-time interface (protocol `0x01`) can be detached into the DFU
  mode. Windows cannot reset the USB bus, so the error asks for the DFU mode by hand.

## UF2 (Raspberry Pi Pico, Feather nRF52840, TinyUF2)

A UF2 bootloader shows a FAT drive. nanoflash writes one UF2 file to it and the board restarts. The
guide [Flash a UF2 board](../how-to/flash-a-uf2-board.md) has the steps.

- UF2 is not a backend of the `Backend` trait: the bootloader restarts after the last block of one
  file, so there is no sequence of erase, write and verify. The command is `flash_uf2` in the
  library, and `nanoflash flash` calls it for a board with the protocol `uf2`.
- **Not verified.** The bootloader has no read-back. The drive that goes away after the copy is
  the only sign that every block arrived. The report says that the bootloader accepted the file,
  `verified` is `false`, and the warning `not-verified-uf2` tells why.
- **Erase.** There is no erase command. An erase entry of the manifest becomes blocks of `0xFF`.
  `--erase-all` is refused.
- **Blocks.** The file has blocks of 256 bytes at addresses that are multiples of 256, with the
  family number of the chip. A file of the memory map has the base address of the flash plus the
  offset of each image.
- **Families.** The chip of the board selects the family:

  | `chip =` | Family | Addresses |
  | --- | --- | --- |
  | `rp2040` | `0xe48bff56` | Memory map, flash from `0x10000000` |
  | `nrf52840` | `0xada52840` | Memory map |
  | `nrf52833` | `0x621e937a` | Memory map |
  | `samd21` | `0x68ed2b88` | Memory map |
  | `samd51` | `0x55114460` | Memory map |
  | `esp32-s2` | `0xbfdd4eee` | Application: one image from address 0 |
  | `esp32-s3` | `0xc47e5767` | Application: one image from address 0 |
  | `esp32-p4` | `0x3d308e94` | Application: one image from address 0 |
  | `esp32-s31` | `0x3101f7c1` | Application: one image from address 0 |

  The RP2350 is not in the table: nobody checked its families and its erratum for UF2 downloads
  here. `chip = "uf2:0x<family>"` names a family that the table lacks, with addresses of the
  memory map from 0.
- **Application families.** TinyUF2 on an Espressif chip writes every file to the partition
  `ota_0` and ignores the addresses of the blocks: the file holds one image from address 0.
  nanoflash refuses a board of such a family with more than one image or with an erase entry. With
  a layout, the image must be in the partition with the role `update` and the slot 0 (`ota_0`).
- **Erase unit.** The erase unit is 8 KiB on the SAMD51 and 4 KiB on the other families.
  nanoflash refuses an image, a part of a UF2 image or an erase entry whose segment starts
  elsewhere, and an erase entry whose start or size is not a multiple of the unit. A family that
  is not padded (see **Padding**) needs a segment to start on the block of 256 bytes only. A
  family given as a number takes one segment.
- **Padding.** The RP2040 and the SAMD51 lose the bytes around a block, so nanoflash pads each
  segment with `0xFF` to the end of its last erase unit. The RP2040 boot ROM erases the 4 KiB
  sector of a block at the first block of each group of 16 block numbers (`_write_uf2_page` in
  `bootrom/virtual_disk.c`). The SAMD51 bootloader erases a block of 8 KiB at the first row that
  differs (`src/flash_samd51.c`). The other families keep the bytes that the file does not hold,
  and nanoflash does not pad them to the erase unit: the Adafruit bootloader of the nRF52 and
  TinyUF2 patch a block into a cached page (`src/flash_nrf5x.c`,
  `ports/espressif/boards/board_flash.c`), and the SAMD21 bootloader writes one row of 256 bytes
  for each block (`src/flash_samd21.c`). On every family the bootloader writes whole blocks, so
  the rest of the last block of a segment is `0xFF`. With a layout, nanoflash refuses a file whose
  padding or last block reaches another partition. A family given as a number is not padded, and
  nanoflash cannot check what its bootloader erases after the image.
- **Gaps.** A UF2 file that you use as an image can have gaps. Through a UF2 drive nanoflash copies
  only the blocks of the file, so a gap stays as it is on the board, except the padding above and
  the rest of the last block of a segment, which is `0xFF`. For every other protocol the image is
  flat and the gaps are written as `0xFF`.
- **The drive.** `INFO_UF2.TXT` names the board. The start of its `Board-ID` gives the chip
  (`RPI-RP2` is the RP2040, `ESP32S3-` the ESP32-S3), and nanoflash refuses a board of another
  chip with `wrong-chip`. On Linux, macOS and Windows the command looks at the FAT drives that the
  system mounted, or at the directory of `--volume`.
- **Entering the bootloader.** The Pico needs BOOTSEL held while it is plugged in. The Feather
  needs two presses of reset. The reset `uf2-touch-1200` touches the serial port at 1200 baud and
  waits up to 10 seconds for the drive: use it only for firmware that restarts into the bootloader
  at that rate.
- **Browser.** A browser cannot write to the drive. The browser package builds the file
  (`buildUf2`, in the module `uf2`) and offers it as a download.
- **Boards tested.** None on hardware. The manifests of the
  [examples](https://github.com/AlixANNERAUD/nanoflash/tree/main/examples/uf2-boards) are checked
  against a directory that acts as a drive, and the ESP32-S3 with TinyUF2 against the files of its
  release. Hardware steps are in the guide.

## SAM-BA (Arduino Nano 33 BLE, SAMD21)

- A 1200-baud touch on the port of the sketch starts the bootloader, which appears as another USB
  device. The Nano 33 BLE goes from `2341:805a` to `2341:005a`. nanoflash waits up to 15 s for it.
- nanoflash writes and checks the images with CRC-16, then resets into the application.
- The bootloader at the start of flash is never written. `writable_from` is `0x10000` on the Nano
  33 BLE and `0x2000` on the SAMD21 boards.
- The SAMD21 bootloader erases more than it writes. [What `flash` erases](../explanation/checks-before-erase.md#sam-ba) describes it.
- `--baud-rate` is ignored.
- `nanoflash read` reads the flash of the SAMD21 boards with the `R` command and checks every block
  of 4 KiB with `Z`. The bootloader of the Nano 33 BLE has no read command, as the disassembly of
  its binary shows (not checked on a real board, see [Back up the
  flash](../how-to/back-up-the-flash.md#why-the-nano-33-ble-cannot-read)): `read` refuses it.

## AVR (Arduino Uno, Nano, Mega 2560, Leonardo, Nano Every)

- Arduino's AVR boards take the `.hex` file that the Arduino IDE builds.
- **STK500v1** (Uno, Nano, Pro Mini): a pulse on DTR resets the board into Optiboot or the older
  ATmegaBOOT. nanoflash tries 115200 baud, then 57600 (the old Nano bootloader).
- **STK500v2** (Mega 2560): the same pulse resets the board into the wiring bootloader, at 115200
  baud only. It never erases above `0x3BFFF`, so the application ends at `0x3C000`, and its erase
  order limits the order of the images ([What `flash` erases](../explanation/checks-before-erase.md#avr)).
- **AVR109** (Leonardo, Micro, Pro Micro): a 1200-baud touch starts Caterina, which shows up on its
  own port (`2341:8036` becomes `2341:0036` on a Leonardo). Caterina goes back to the sketch 8 s
  after the touch, so nanoflash waits 7 s for it natively and 5 s in the browser.
  `--baud-rate` is ignored.
- **JTAG2UPDI** (Nano Every): a 1200-baud touch starts the programming firmware of the USB bridge
  (the JTAGICE MkII protocol over UPDI, on the same USB identity). The host uses 115200 baud, which
  `--baud-rate` does not change, and 128-byte flash pages for the ATmega4809. There is no
  bootloader: the whole 48 KiB is writable, `writable_to` is `0xC000`, and a page is erased before
  it is written. A bridge that starts at 19200 baud (a stock jtag2updi) is not supported.
  `CMND_SIGN_ON` is tried up to 10 times, as avrdude does. After the flash, nanoflash sends
  `CMND_LEAVE_PROGMODE`, `CMND_GO` and `CMND_SIGN_OFF` and waits 500 ms, because the bridge needs
  that time before a new session. If reading or checking the signature fails after entering
  programming mode, nanoflash attempts the same shutdown and reports the original error.
  A chip that is locked is reported as such. An erase of the whole
  flash is one chip erase, which also erases the EEPROM unless the EESAVE fuse is set.
- Pages are written whole and read back to check them. On the bootloader protocols, the bootloader
  at the top of the flash is never written: `writable_to` is `0x7E00` on an Uno with Optiboot.
- The bootloaders have no usable chip erase, so "erased" means "programmed with `0xFF`".
- `nanoflash read` reads the whole flash page by page, the bootloader included.

## USB identities that `detect` knows

Without `--protocol`, `detect` picks the protocol from the USB identity of the port:

| USB identity | Protocol |
| --- | --- |
| Uno: `2341:0043`, `2341:0001`, `2a03:0043`, `2341:0243`, `2341:006a` and kin | `stk500v1` |
| Mega 2560: `2341:0010`, `2341:0042` and their `2a03` and `02xx` variants | `stk500v2` |
| Leonardo, Micro and other ATmega32U4 boards: `2341:8036`, `2341:0036` and kin, with Adafruit's and SparkFun's | `avr109` |
| Nano Every: `2341:0058` | `jtag2updi` |
| Any other product of vendor `0x2341` | `samba` |
| Vendor `0x303a` | `espressif` |

A Nano or a Pro Mini behind a serial bridge (FTDI, CH340) has no known identity: pass
`--protocol`, or a board manifest whose board lists no devices.
