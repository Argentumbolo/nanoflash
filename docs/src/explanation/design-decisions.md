# Design decisions

This page records what nanoflash aims for, what it leaves out, and the approaches that were
considered. [Prior art and licences](prior-art.md) has the survey of existing tools behind these
choices.

## Goals

- One vendor-neutral TOML layout file per board: flash size and named partitions with a role.
  nanoflash resolves offsets, checks them, reports headroom and writes the table of each family.
- One vendor-neutral board manifest: protocol, chip, layout, images, reset sequence, digests. The
  esp-web-tools manifest is accepted as it is.
- One asynchronous code path for every backend, running natively and in WebAssembly over a
  transport trait.
- Backends, in order: Espressif ROM loader, SAM-BA (with the Arduino dialect of bossac), the
  STK500v1, STK500v2 and AVR109 bootloaders of Arduino's AVR boards, USB DFU (done, checked against
  a simulator only), then CMSIS-DAP
  (in the command only) and Nordic serial DFU. UF2 bootloaders are a copy step, not a backend.
- Binary, Intel HEX and ELF images for every backend.
- A `build` feature, so that the `build.rs` of a firmware reads the same layout file: one source of
  truth.
- A command line for CI: clear errors, `--json`, no prompts.

## Non-goals

- Building firmware, or vendor image formats beyond what flashing needs.
- Signing, encryption and secure boot provisioning. Verification is a hook of the caller.
- A debugger.
- Browsers without Web Serial or WebUSB (Firefox, Safari). The command line is the alternative.

## Anti-goals

These would make nanoflash a failure even if it worked:

- Two engines per protocol (one native, one in the browser) that drift apart.
- A WebAssembly bundle that ships every backend to flash one board.
- Code ported from a copyleft implementation (esptool is GPL-2.0-or-later).
- Interactive prompts or ambiguous output in CI.

## Constraints

- Stable Rust, edition 2024. The library is `no_std` with `alloc`.
- Two minimum supported Rust versions. The library crates need Rust 1.88 (`rust-version` in
  `[workspace.package]`). The floor is `sha2` 0.11, the newest release, which needs 1.88. The
  command `nanoflash-cli` needs Rust 1.95, because `espflash` 4.7 needs it. The packages that are
  not published (`nanoflash-server`, `nanoflash-web`, `nanoflash-usb-gadget` and the example
  firmware) declare 1.95 too, so that one toolchain builds all of them. The minimum follows the
  newest releases of the dependencies. The project does not pin an old release of a dependency to
  reach a lower minimum. `.cargo/config.toml` sets `incompatible-rust-versions` to `allow`, so
  that `cargo update` selects the newest release even when it needs more than the declared
  version. `mise run msrv` updates the lockfiles of the workspace and of the example firmware to
  the newest releases, builds with both versions and restores the lockfiles at the end, so a
  dependency update that needs a newer Rust makes it fail.
- Licence MIT OR Apache-2.0 for every crate. No code is ported from implementations under other
  licences. They serve as behaviour references only.
- Identifiers, documentation and messages spell words out (`device`, `directory`,
  `configuration`) unless an external API forces otherwise.
- Conventional commits. The tooling is the same as in the author's other crates: mise, mbx
  (mr-boxington), release-plz, cargo-deny, codecov, a pull request title check and the nanobom SBOM
  upload.
- Web Serial and WebUSB exist in Chromium-based browsers only.
- Futures are not `Send`: browser APIs are single-threaded, so every trait is designed for a
  single-threaded executor.
- The library never panics on an input or a device answer, bounds every wait on a device, and
  forbids `unsafe` code. [Invariants](../reference/library.md#invariants) lists these rules.
- Distribution channels: git tags and GitHub releases first (archives of the command, with a
  checksum, a software bill of materials and a build provenance attestation for each target, see
  [Release archives](../reference/release-archives.md)), then crates.io and npm. release-plz publishes nothing to a registry. The workflow `publish.yml`
  publishes a release to crates.io by hand, after the hardware check. It only stages the npm
  package, through npm trusted publishing with no token, and a maintainer approves the staged
  version with two-factor authentication. The crates and the npm package are published since
  version 0.1.0. The archives hold every binary of `nanoflash-cli` and have
  no version in their names, so one URL always gives the latest command. `cargo binstall` reads
  `[package.metadata.binstall]` of `nanoflash-cli` and downloads the same archives. The macOS binaries are not signed. There is no container image.

## Approaches considered

For the backends, the choice was between reusing existing tools and writing new code.

| Approach | Trade-off | Outcome |
| --- | --- | --- |
| **A. Reuse protocol libraries where they run asynchronously over our transport; write the missing loop** | One engine per protocol on both platforms; some code of our own (Espressif loop, SAM-BA, AVR) | **Chosen** |
| B. Wrap the existing tool per platform (espflash natively, esptool-js in the browser; bossac natively) | Least code, but two engines per protocol, tests cover only one, no SAM-BA in the browser | Rejected (anti-goal) |
| B'. For SAM-BA, BOSSA everywhere (`cxx` natively, BOSSA compiled to WebAssembly with Chromium's JSPI in the browser) | Reuses BOSSA, but needs a C++ toolchain, a second WebAssembly module with JavaScript glue, and makes the crate BSD-3-Clause | Rejected in favour of our own code |
| C. Make the upstream tools asynchronous first (espflash, probe-rs), then build on them | Best for the ecosystem, but blocked on the major-version decisions of their maintainers | Deferred for espflash. Closed for probe-rs, see below |

For each backend, the choice favours the smallest codebase, simplicity and portability.
Dependencies count as code: they weigh on the WebAssembly bundle and on `no_std`.

| Backend or writer | Reused | Ours |
| --- | --- | --- |
| Espressif ROM loader | `miniz_oxide` (compression), `md-5` | SLIP framing, commands, a chip table of about 40 lines copied from `espflash` (MIT OR Apache-2.0, attributed), the asynchronous loop, reset sequences, orchestration. Writes and erases use no flasher stub: the ROM already supports compressed writes and MD5. Reads use the stub (feature `espressif-stub`, loaded into RAM) because the ROM read (`READ_FLASH_SLOW`) is slow; `--no-stub` and the chips without a stub keep the ROM read. The ESP32 is written uncompressed: its ROM programs a whole 32 KiB inflate window after every compressed image (seen in Espressif's QEMU). |
| SAM-BA | none usable in the browser | Our own code, written from the protocol (Microchip's SAM-BA documentation, observed bootloader behaviour). BOSSA (BSD-3-Clause) is a behaviour reference only. No code is ported. |
| STK500v1, STK500v2, AVR109, JTAG2UPDI | none: no crate is `no_std`, asynchronous over our transport and permissively licensed | Our own code, written from Atmel's application notes AVR061, AVR068 and AVR109 and from observing the bootloaders. avrdude, the jtag2updi firmware, Optiboot, ATmegaBOOT, the wiring bootloader and Caterina (GPL) are behaviour references only. No code is ported. |
| Intel HEX | `ihex` as a test-only dependency, to read the fixture back | A decoder of about 300 lines: `ihex` needs `std`. |
| Espressif partition table | `md-5` | About 100 lines: 32-byte entries and the MD5 row. `esp-idf-part` (needs `std`, `regex`, `deku`) is a test-only dependency that reads the output back. |
| MBR | `mbrman` (optional, feature `table-mbr`): the header and entry structures and the byte layout of the 512-byte record | About 130 lines: the choice of the entries, the checks and the CHS and LBA values. A test reads the output back with `mbrman`. |
| USB DFU | `dfu-core` as a test-only reference, not at run time (see "USB devices" below) | The DFU 1.1 and DfuSe engine in its own `no_std` crate, over the USB transport traits. |
| UF2 | none: `uftwo` is MPL-2.0, its writer needs `std` and its functions can panic; `uf2_block` has one release, from 2020. `uf2-decode` is a test-only dependency that reads our files back. | Encoder, decoder, family table, `INFO_UF2.TXT` reader and drive traits in `nanoflash-uf2`. TinyUF2, the Adafruit nRF52 bootloader and the Pico SDK are behaviour references only. |
| CMSIS-DAP (later) | `probe-rs` natively; none in the browser | Glue in the command. |

Two small tasks use a crate instead of code of our own. `thiserror` (without `std`) writes the
`Display` and `Error` implementations of the error types of the library. `percent-encoding` encodes
the path and the query of the requests of `run --remote`.

`espflash` as a dependency was considered: it builds for WebAssembly without its serial feature.
But it would bring `regex`, `deku`, `object` and `esp-idf-part` into the bundle for about 40 lines
of constants, so the constants are copied instead.

The command line is the exception, for one task only. It uses `image_format` of `espflash` 4.7
(without its serial port code) to build the ESP-IDF application image of an ELF file
(`crates/nanoflash-cli/src/espressif_image.rs`). The library and the WebAssembly modules do not
depend on `espflash`. The command line writes a temporary partition table with `esp-idf-part` and
passes its path to `espflash`, which takes it as a file. With no bootloader path, `espflash` reads
the header of its bundled bootloader for the flash mode and frequency of the application header.
The command line therefore links all the bundled bootloaders, about 750 KB. nanoflash never writes
them to a device.

CMSIS-DAP is planned for the command only, through the `probe-rs` crate. On 2026-11-30 the browser
route through probe-rs was judged a dead end: its WebAssembly build is several MB, over the limit
of 256000 bytes of a module, and upstream did not take the proposed changes. DAPjs in the browser
would be a second engine next to probe-rs, which is an anti-goal.

## Transports

The original brief asked for one transport trait with USB control requests too. Serial ports and
raw USB devices stay apart: no device is both, and a serial backend needs no control request. A
`PortProvider` was added because the touch reset makes the bootloader appear as a new device.
Timeouts are part of `read`, so `no_std` backends need no timer of their own.

### USB devices

USB devices get a second family of traits in `nanoflash-layout::transport`: `UsbDevice` and
`UsbProvider`. The traits are additive. No existing path changes.

- The traits carry control transfers only: `control_in`, `control_out`, the selection of an
  interface and its alternate setting, a bus reset, `sleep` and the identity. DFU and the reset
  interface of the Raspberry Pi RP2040 need nothing else. Bulk transfers come with the first
  backend that needs them.
- A stalled request is the variant `TransportError::Stall`. A backend can then tell a stall from
  another failure, which a message inside `TransportError::Io` does not allow.
- The backend reads the descriptors itself with standard `GET_DESCRIPTOR` requests. WebUSB does
  not expose the class-specific descriptors, so the browser needs this path anyway. One code path
  serves both platforms, and the descriptor reads appear in the transcripts.
- A USB filter is a device filter and an optional interface class, with an optional subclass and
  protocol. A vendor has devices of several kinds (an ST-Link and the DFU mode of an STM32 chip),
  so a provider checks the interfaces of each candidate and goes on to the next one when they do
  not match. The protocol tells the runtime interface of DFU from its mode interface, which stay
  listed with one identity for a short time after a detach. The three new types are
  `#[non_exhaustive]` with constructors, so that a later field is an addition. `DeviceFilter`
  stays as it is, because serial users build it with a struct literal.
- Every transfer has a timeout argument, as `SerialPort::read` has. The library has no clock.
- A bus reset is not possible on Windows: `nusb` does not support it under WinUSB. A backend
  must not rely on `reset`. A DFU detach for a device without `bitWillDetach` needs a reset, so on
  Windows the backend asks the user to unplug the board and plug it in again. It never loops.
- Natively, `nanoflash-native-usb` implements the traits over `nusb` (Apache-2.0 OR MIT, no C
  code, no system library). `rusb` needs libusb, whose licence (LGPL-2.1) and C build would
  complicate the release archives. `nusb` is also asynchronous.
- In the browser, a later crate implements the traits over WebUSB with hand-written bindings, as
  `nanoflash-web-serial` does for Web Serial. The WebUSB backend of `nusb` is not used: it needs
  `web-sys`, `std` and the compiler flag `--cfg=web_sys_unstable_apis`.
- USB transcripts have their own format in `nanoflash-testing`. A serial transcript is a stream of
  bytes. A USB transcript is a list of transfers. The `Event` enum of the serial format is not
  extended.

### DFU and UF2

- The DFU engine is our own code, in its own `no_std` crate. `dfu-core` cannot be the engine at
  run time. Its asynchronous mode needs `std` and `Send` futures. Its waits have no bound. Its
  DfuSe parser needs `std`, can panic on a device answer and allocates without limit. It has no
  upload, no leave command and no abort. `dfu-core` is a test-only reference: a test drives a
  simulated device through it and compares the result.
- The DFU engine erases the last page of an image whole, because a DfuSe device erases by page. An
  image of one partition can therefore erase the start of the next partition, when both are in the
  same page. On the STM32F411, the sector of 128 KiB at 0x20000 holds the end of an `application`
  partition of 0x20000 + 64 KiB and the start of a `storage` partition at 0x30000. The engine
  refuses an image that shares a page with another image (`check_plan`), and it cannot see the
  partitions that have no image. The orchestration of `flash_usb` checks this after `connect`: it
  asks the backend for the page that it erases for the last byte of each image (`erased_page_at`),
  and refuses a layout in which a partition starts at or after the end of the image and before the
  end of that page, because writing the image erases that start. The error names both partitions,
  the page and its addresses, and nothing is erased before it. A partition that starts at the end
  of the page is safe. The check is a private trait of `nanoflash-flash` (`Session`), not a method
  of `Backend`: only DFU has pages that the host cannot choose, and `Backend` stays as it is.
  `--erase-all` skips the check, because it erases every writable page.
- `detect_usb` resets a device into its application only when it detached the application to
  identify it. A board that the user put in the DFU mode (the button BOOT0) stays there. When
  `connect` detached an application and then cannot use the device (for example, the layout has no
  flash at its `base-address`), it tries once to start the application again, and the failure of
  that attempt is a message.
- UF2 stays outside the `Backend` trait, as the section "UF2 is an image format and a copy step"
  below says.

In the browser, a device that comes back under another USB identity is reachable without a user
gesture only if permission was granted earlier. The web component asks for the application and
bootloader identities of the board in one `requestPort` filter list. When the bootloader device was
never granted, it shows a second button ("Select the board in bootloader mode") instead of failing.

The facade dispatches over an enum of the enabled backends, because `async fn` in traits is not
object-safe.

## Roles and table writers

The roles are `bootloader`, `partition-table`, `firmware`, `update`, `storage`, `crash-record` and
`custom`. `partition-table` was added to the roles of the brief, because table writers need to know
where their table goes. Per-family attributes live in a table named after the family and override
what the role implies.

A GPT writer (protective MBR, primary and backup GPT, with `gpt_disk_types`, type GUIDs from
attributes and deterministic GUIDs from a seed for reproducible images) comes later. So does a
`FileSystemImageWriter` trait that builds a FAT (`fatfs`) or LittleFS (`littlefs2`, native only)
image of a given size from a list of files. Nothing depends on it: a manifest image may target a
`storage` partition with an image that the caller supplies, which is checked to fit.

## The monitor is not in the library

`nanoflash monitor` is in `nanoflash-cli` and not in the library, because it needs a clock, a
terminal and threads, and it must not reach the WebAssembly modules. [The serial monitor and
defmt](monitor.md) explains how it works.

## Roadmap

The work came in stacked deliverables, one pull request each:

1. The design, the prior art report, the licence files.
2. Workspace and tooling; the layout model, resolution, checks, manifest model and traits; the
   Espressif, MBR and `linker` writers; the `build` feature; `layout check` and `layout write`.
3. Transports (native and web); the Espressif backend; `flash`, `detect` and `image build`; the npm
   package and web component for Espressif.
4. The SAM-BA backend for the Arduino Nano 33 BLE. Arduino's SAMD bootloaders speak the same
   dialect (`X`, `Y`, `Z`), so their family data came along, tested against transcripts only.
5. The AVR backend (STK500v1, STK500v2, AVR109) for the Arduino Uno, Nano, Mega 2560 and Leonardo,
   with Intel HEX images for every protocol and an `avr` WebAssembly module, tested against
   transcripts and simavr.
6. The Rust toolchain: ELF images, `nanoflash monitor`, `nanoflash run`, the board in
   `[package.metadata.nanoflash]`, `cargo nanoflash`, the `build` feature writing a whole
   `memory.x`, and the example firmware `examples/nano33ble`.
7. Release binaries: release-plz in git-only mode, and the archives, checksums, SBOMs and provenance
   of the command on its GitHub release. Tested by dry runs of `binaries.yml`. The first real
   release has not happened yet.

Next, in this order unless the order changes: the GPT writer and file system images, USB DFU in the
browser (WebUSB), CMSIS-DAP, Nordic serial DFU. USB DFU is done in the library and the command, and
checked against a simulator only. UF2 is done in the library and the command. In the browser it
builds a file for a download. Writing it through the File System Access API (the user picks the
drive once) needs tests on hardware first.

### UF2 is an image format and a copy step

UF2 is outside the `Backend` trait. A UF2 bootloader restarts after the last block of one file,
so a second `write` finds no drive, `verify` has nothing to read and there is no erase. A backend
would have to hold the segments in `write` and copy them in `reset_to_application`, after a
`verify` that does nothing. That hides the real sequence from the report. nanoflash has instead the
image format (`nanoflash-uf2`: encoder, decoder, family table, `INFO_UF2.TXT` reader) and one
function, `flash_uf2`, that checks everything, builds the file, decodes it again and compares it
with the plan, and only then writes it. The drive that goes away means that the bootloader took
every block: the report says `accepted`, `verified` is `false`, and a warning tells why. An error
of the write after the drive went away counts as accepted, because Linux reports an input/output
error when a device leaves during the flush.
