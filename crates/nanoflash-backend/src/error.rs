//! The errors of connecting to a board and writing it, and their classes.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use serde::Serialize;

use nanoflash_layout::layout::LayoutError;
use nanoflash_layout::manifest::{ManifestError, Protocol};
use nanoflash_layout::table::TableError;
use nanoflash_layout::transport::{TransportError, UsbIdentity};

/// What can go wrong while connecting to a board and writing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Error {
    /// The serial port failed.
    #[error(fmt = fmt_transport)]
    Transport {
        /// What failed.
        error: TransportError,
        /// What was being done, such as `writing "application" at 0x20000`, when it is known.
        during: Option<String>,
    },
    /// The board did not answer a command.
    #[error("the board did not answer {command}: check the port and the cable, then try again")]
    NoResponse {
        /// The command, such as `GET_SECURITY_INFO`.
        command: &'static str,
    },
    /// The board answered no SYNC after any reset.
    #[error(
        "the board did not answer SYNC after {attempts} resets: check the port and the cable, or hold BOOT (GPIO0) while pressing RESET"
    )]
    NoSync {
        /// The number of resets tried.
        attempts: u8,
    },
    /// The boot log shows the chip started in another mode than download mode.
    #[error(
        "the chip booted in mode {boot_mode} instead of download mode: hold BOOT (GPIO0) while pressing RESET, or check the auto-reset circuit"
    )]
    NotInDownloadMode {
        /// The boot mode from the log, such as `0x8`.
        boot_mode: String,
    },
    /// The ROM loader refused a command.
    #[error("the ROM loader refused {command}: {} (0x{code:02x})", rom_error(*.code))]
    Rom {
        /// The command.
        command: &'static str,
        /// The error code of the ROM loader.
        code: u8,
    },
    /// The flasher stub that runs on the chip refused a command.
    #[error("the flasher stub refused {command}: {} (0x{code:02x})", stub_error(*.code))]
    Stub {
        /// The command.
        command: &'static str,
        /// The status code of the flasher stub: the high byte of its 16-bit response code.
        code: u8,
    },
    /// The chip runs a flasher stub, and the board cannot restart the application.
    #[error("the chip runs the flasher stub, which cannot restart the application")]
    StubStillRuns,
    /// The board answered a command with something that cannot be its answer.
    #[error("the board answered {command} with an invalid response: {message}")]
    InvalidResponse {
        /// The command.
        command: &'static str,
        /// What is wrong with the answer.
        message: String,
    },
    /// The chip could not be identified.
    #[error(
        "the chip could not be identified ({detail}): it may be newer than this version of nanoflash"
    )]
    UnknownChip {
        /// What was read, such as `magic 0x12345678`.
        detail: String,
    },
    /// The chip was identified, and nanoflash does not support it.
    #[error("the {chip} is not supported by nanoflash")]
    UnsupportedChip {
        /// The chip, such as `esp8266`.
        chip: String,
    },
    /// The reset sequence does not apply to the protocol.
    #[error(
        "the {reset} reset does not apply to the {protocol} protocol: choose another reset for the board in the manifest"
    )]
    UnsupportedReset {
        /// The protocol of the board.
        protocol: Protocol,
        /// The reset sequence, such as `touch-1200`.
        reset: String,
    },
    /// A value does not fit what the protocol can carry.
    #[error("the {what} 0x{value:x} is beyond what the protocol can address")]
    OutOfRange {
        /// What the value is, such as `application offset`.
        what: String,
        /// The value.
        value: u64,
    },
    /// The manifest could not be read.
    #[error("{error}")]
    Manifest {
        /// What is wrong with it.
        error: ManifestError,
    },
    /// The layout of a board has errors.
    #[error(fmt = fmt_layout)]
    Layout {
        /// Every problem found.
        errors: Vec<LayoutError>,
    },
    /// The layout file of a board could not be read or parsed.
    #[error(
        "the layout file \"{path}\" could not be read: {message}: check the \"layout\" path of the board in the manifest"
    )]
    LayoutFile {
        /// The path, as written in the manifest.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// The partition table cannot be written for the layout.
    #[error("the partition table cannot be written for the layout: {error}")]
    Table {
        /// What the writer cannot express.
        error: TableError,
    },
    /// An image file could not be read.
    #[error("the image \"{path}\" could not be read: {message}: check the path in the manifest")]
    ImageSource {
        /// The path, as written in the manifest.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// An Intel HEX image is invalid.
    #[error("the Intel HEX image \"{path}\" is invalid{}: {message}: rebuild it, or give its binary form", Optional(" at line ", .line, ""))]
    IntelHex {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The 1-based line of the problem, when it is on one line.
        line: Option<usize>,
        /// What is wrong.
        message: String,
    },
    /// A valid Intel HEX image does not start where it is written: its addresses are those of
    /// the memory map, the base address of the flash plus the offset it is written at.
    #[error(fmt = fmt_misplaced_intel_hex)]
    MisplacedIntelHex {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The address of its first byte.
        start: u64,
        /// The address it is written at: the base address of the flash plus its offset.
        expected: u64,
        /// The base address of the flash of the layout; 0 without a layout.
        base_address: u64,
        /// The partition it is written to, when it names one.
        partition: Option<String>,
    },
    /// An image is an ELF file, and this build of nanoflash does not read ELF files (the `elf`
    /// feature).
    #[error(
        "the image \"{path}\" is an ELF file, which this build of nanoflash does not read: give its binary image (objcopy -O binary) or its Intel HEX image"
    )]
    ElfNotEnabled {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
    },
    /// An ELF image cannot be flashed.
    #[cfg(feature = "elf")]
    #[error("the ELF image \"{path}\" cannot be flashed: {message}")]
    Elf {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// What is wrong.
        message: String,
    },
    /// A valid ELF image does not start where it is written: its addresses are those of the
    /// memory map, the base address of the flash plus the offset it is written at.
    #[cfg(feature = "elf")]
    #[error(fmt = fmt_misplaced_elf)]
    MisplacedElf {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The address of its first byte.
        start: u64,
        /// The address it is written at: the base address of the flash plus its offset.
        expected: u64,
        /// The base address of the flash of the layout; 0 without a layout.
        base_address: u64,
        /// The partition it is written to, when it names one.
        partition: Option<String>,
    },
    /// The image source could not build the Espressif application image of an ELF file.
    #[cfg(feature = "elf")]
    #[error("the Espressif application image of the ELF file \"{path}\"{} could not be built: {reason}", Optional(" for the partition \"", .partition, "\""))]
    ApplicationImage {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The partition the image is written to, when it names one.
        partition: Option<String>,
        /// Why the image could not be built, as the image source says.
        reason: String,
    },
    /// An ELF image is written where the Espressif bootloader does not boot an application from:
    /// a partition that is not a `firmware` or `update` partition, or an offset that starts no
    /// partition of the layout.
    #[cfg(feature = "elf")]
    #[error("the ELF image \"{path}\" is written {}at 0x{offset:x}, but the Espressif bootloader boots only applications from ELF files, in a \"firmware\" or \"update\" partition: give the binary image of the bootloader or of the data", Optional("to the partition \"", .partition, "\" "))]
    ElfNotAnApplication {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The partition it is written to, when it names one.
        partition: Option<String>,
        /// The flash offset it is written at.
        offset: u64,
    },
    /// The Espressif application image of an ELF file is written at an offset that is not a
    /// page of the bootloader (a multiple of 0x10000), or that is below the first page.
    #[cfg(feature = "elf")]
    #[error("the Espressif application image of \"{path}\" goes {}at 0x{offset:x}, but the bootloader maps applications in pages of 0x10000 bytes: place it at a multiple of 0x10000, not below 0x10000", Optional("to the partition \"", .partition, "\" "))]
    MisalignedApplicationImage {
        /// The path, as written in the manifest, or the file given to the command line.
        path: String,
        /// The partition it is written to, when it names one.
        partition: Option<String>,
        /// The flash offset it is written at.
        offset: u64,
    },
    /// An image does not have the SHA-256 digest the manifest gives.
    #[error(
        "the image \"{path}\" has the SHA-256 digest {actual} instead of {expected}: rebuild the image or update the \"sha256\" of the manifest"
    )]
    ChecksumMismatch {
        /// The path, as written in the manifest.
        path: String,
        /// The digest of the manifest, in lowercase hexadecimal.
        expected: String,
        /// The digest of the file, in lowercase hexadecimal.
        actual: String,
    },
    /// The verifier refused an image.
    #[error("the image \"{path}\" was rejected: {reason}")]
    ImageRejected {
        /// The path, as written in the manifest.
        path: String,
        /// Why.
        reason: String,
    },
    /// An image goes to a partition and the board has no layout.
    #[error(
        "the board \"{board}\" has a manifest image or erase entry for the partition \"{partition}\" and no layout: add a \"layout\" to the board, or use an \"offset\""
    )]
    ImageNeedsLayout {
        /// The board.
        board: String,
        /// The partition.
        partition: String,
    },
    /// An image or an erase entry names a partition the layout does not define.
    #[error(
        "the board \"{board}\" has a manifest image or erase entry for the partition \"{partition}\", which its layout does not define"
    )]
    UnknownPartition {
        /// The board.
        board: String,
        /// The partition.
        partition: String,
    },
    /// An image starts at an offset the flash cannot erase from.
    #[error(
        "the image \"{label}\" starts at offset 0x{offset:x}, which is not a multiple of 0x{required:x}: the bootloader erases whole sectors of 0x{required:x} bytes, so it would erase the bytes before the image; move the image to a multiple of 0x{required:x}"
    )]
    MisalignedImage {
        /// The image.
        label: String,
        /// Its offset.
        offset: u64,
        /// The multiple the offset must be of.
        required: u64,
    },
    /// Two images share flash sectors.
    #[error(
        "the image \"{first}\" ends at 0x{first_end:x} once rounded up to whole erase sectors, past the start of the image \"{second}\" at 0x{second_offset:x}: move one of the images"
    )]
    OverlappingImages {
        /// The image that comes first by offset.
        first: String,
        /// The image that comes second by offset.
        second: String,
        /// The end of the first image, rounded up to a whole erase sector.
        first_end: u64,
        /// The offset of the second image.
        second_offset: u64,
    },
    /// An image does not fit in its partition.
    #[error(
        "the image \"{label}\" of 0x{image_size:x} bytes does not fit in the partition \"{partition}\" of 0x{partition_size:x} bytes: enlarge the partition in the layout or shrink the image"
    )]
    ImageTooLarge {
        /// The image.
        label: String,
        /// The partition.
        partition: String,
        /// The size of the image.
        image_size: u64,
        /// The size of the partition.
        partition_size: u64,
    },
    /// An image replaces the partition table of a layout whose partitions grow or move with the
    /// flash of the chip: the table nanoflash generates for the chip would be lost.
    #[error(
        "the manifest writes an image to the partition table \"{partition}\", but partitions of the layout grow or move with the flash of the chip, so no fixed table fits every chip: remove the image and let nanoflash generate the table, or give the layout a fixed flash size"
    )]
    PartitionTableImageForDetectedFlash {
        /// The partition of the table.
        partition: String,
    },
    /// An input tied to flash offsets (an image or an erase entry given by offset, an Intel HEX
    /// image) overlaps a partition that moves with the flash of the chip.
    #[error("the {what} covers 0x{start:x}..0x{end:x}, which overlaps the partition \"{partition}\" at 0x{partition_offset:x} on 0x{flash_size:x} bytes of flash, but \"{partition}\" moves with the flash of the chip: {}", if *.addresses_in_file { "give the partition a binary image (.bin), targeted by name" } else { "target the partition by name in the manifest" })]
    FixedOffsetOnMovingPartition {
        /// The input, such as `image "image at 0x3f0000"` or `Intel HEX image "core.hex"`.
        what: String,
        /// The offset of its first byte.
        start: u64,
        /// Its exclusive end.
        end: u64,
        /// The partition it overlaps.
        partition: String,
        /// The offset of the partition on that flash.
        partition_offset: u64,
        /// The flash size the layout was resolved for.
        flash_size: u64,
        /// Whether its addresses are in its file (Intel HEX or ELF).
        addresses_in_file: bool,
    },
    /// An image ends after the end of the flash.
    #[error(
        "the image \"{label}\" ends at 0x{end:x}, past the end of the 0x{flash_size:x} bytes of flash of the layout: move the image or enlarge the flash in the layout"
    )]
    ImageOutsideFlash {
        /// The image.
        label: String,
        /// Its exclusive end.
        end: u64,
        /// The flash size of the layout.
        flash_size: u64,
    },
    /// An erase entry does not start and end on the erase unit of the flash.
    #[error("the erase entry \"{entry}\" covers 0x{offset:x}..0x{:x}, which does not start and end on multiples of 0x{required:x}: the flash is erased in whole sectors of 0x{required:x} bytes, so the bytes around the entry would be erased too; align the entry to 0x{required:x}", .offset.saturating_add(*.size))]
    MisalignedErase {
        /// The entry: its partition, or `region at 0x<offset>`.
        entry: String,
        /// Its offset.
        offset: u64,
        /// Its size.
        size: u64,
        /// The multiple the offset and the size must be of.
        required: u64,
    },
    /// An erase entry ends after the end of the flash of the layout.
    #[error(
        "the erase entry \"{entry}\" ends at 0x{end:x}, past the end of the 0x{flash_size:x} bytes of flash of the layout: shrink the entry or enlarge the flash in the layout"
    )]
    EraseOutsideFlash {
        /// The entry: its partition, or `region at 0x<offset>`.
        entry: String,
        /// Its exclusive end.
        end: u64,
        /// The flash size of the layout.
        flash_size: u64,
    },
    /// An image or an erase entry ends beyond what the protocol can address.
    #[error(
        "the {what} ends at 0x{end:x}, past 0x{limit:x}, the end of what the {protocol} protocol can address: move it below 0x{limit:x}"
    )]
    OutsideAddressRange {
        /// What ends there, such as `image "application"`.
        what: String,
        /// Its exclusive end.
        end: u64,
        /// The end of what the protocol can address.
        limit: u64,
        /// The protocol.
        protocol: Protocol,
    },
    /// An image or an erase entry ends after the end of the flash the chip reports.
    #[error(
        "the {what} ends at 0x{end:x}, past the end of the 0x{flash_size:x} bytes of flash the chip reports, so nothing was erased or written: move it, or connect a board with more flash"
    )]
    OutsideDetectedFlash {
        /// What ends there, such as `image "application"`.
        what: String,
        /// Its exclusive end.
        end: u64,
        /// The flash size the chip reported.
        flash_size: u64,
    },
    /// The board of the manifest lists no image and no erase entry.
    #[error(
        "the board \"{board}\" has no image and no erase entry in the manifest: add an image to write"
    )]
    NothingToFlash {
        /// The board.
        board: String,
    },
    /// An image file has no byte.
    #[error("the image \"{path}\" is empty: rebuild it, or remove it from the manifest")]
    EmptyImage {
        /// The path, as written in the manifest.
        path: String,
    },
    /// There is not enough memory for a buffer.
    #[error("there is not enough memory for the 0x{size:x} bytes of the {what}")]
    OutOfMemory {
        /// What the buffer is for, such as `flash image`.
        what: String,
        /// Its size in bytes.
        size: u64,
    },
    /// The requested board is not in the manifest.
    #[error("the manifest has no board \"{identifier}\": the boards are {}", .known.join(", "))]
    UnknownBoard {
        /// The requested identifier.
        identifier: String,
        /// The identifiers of the manifest.
        known: Vec<String>,
    },
    /// No board of the manifest suits the device.
    #[error(fmt = fmt_no_matching_board)]
    NoMatchingBoard {
        /// The USB identity of the device, when it has one.
        identity: Option<UsbIdentity>,
    },
    /// The candidate boards speak several protocols.
    #[error("the candidate boards speak several protocols ({}): pass --board-identifier", Joined(.protocols))]
    SeveralProtocols {
        /// The protocols.
        protocols: Vec<Protocol>,
    },
    /// Several boards have the detected chip.
    #[error("several boards have the chip {chip} ({}): pass --board-identifier", .boards.join(", "))]
    SeveralBoards {
        /// The chip.
        chip: String,
        /// The identifiers of the boards.
        boards: Vec<String>,
    },
    /// The manifest has several boards and none was chosen.
    #[error("the manifest has several boards ({}): pass --board-identifier", .boards.join(", "))]
    BoardRequired {
        /// The identifiers of the boards.
        boards: Vec<String>,
    },
    /// The protocol of the device cannot be told from its USB identity and none was given.
    #[error(fmt = fmt_protocol_required)]
    ProtocolRequired {
        /// The USB identity of the device, when it has one.
        identity: Option<UsbIdentity>,
    },
    /// The protocol was not compiled in.
    #[error("the {protocol} protocol is not enabled in this build of nanoflash")]
    ProtocolNotEnabled {
        /// The protocol.
        protocol: Protocol,
    },
    /// The size of the flash is needed and neither the layout nor the chip gave it.
    #[error(
        "the size of the flash is unknown: add a layout to the board, or connect to a chip that reports it"
    )]
    UnknownFlashSize,
    /// A flash size was given for a board whose layout does not have `size = "detect"`.
    #[error(
        "a flash size needs a board with a layout that has size = \"detect\" and a minimum: this board has no layout, so drop the flash size or add such a layout"
    )]
    FlashSizeNeedsDetectLayout,
    /// The flash of the chip is smaller than the layout.
    #[error(
        "the layout needs 0x{layout:x} bytes of flash and the chip has 0x{detected:x}: use a layout that fits, or a board with more flash"
    )]
    FlashTooSmall {
        /// The flash size of the layout.
        layout: u64,
        /// The flash size the chip reported.
        detected: u64,
    },
    /// The chip found is not the one of the selected board.
    #[error("the chip found is {detected} and the selected boards have {}: pass --board-identifier of the right board, or connect the right board", .expected.join(", "))]
    WrongChip {
        /// The chip found.
        detected: String,
        /// The chips of the candidate boards.
        expected: Vec<String>,
    },
    /// The flash does not hold what was written.
    #[error(
        "the image \"{label}\" at 0x{offset:x} (0x{size:x} bytes) does not read back as written: the board computed the {checksum} {actual} instead of {expected}: flash again, and check the power supply and the flash size of the board if it fails again"
    )]
    VerificationFailed {
        /// The image.
        label: String,
        /// The flash offset of the part checked: the image, or the chunk of it the backend
        /// checks at a time.
        offset: u64,
        /// The number of bytes of the part checked.
        size: u64,
        /// The checksum named by `checksum` of what was written, in lowercase hexadecimal.
        expected: String,
        /// The checksum named by `checksum` the board computed over the flash, in lowercase
        /// hexadecimal.
        actual: String,
        /// The checksum the backend compares, such as `MD5` or `CRC-16`.
        checksum: &'static str,
    },
    /// No bootloader answered: none appeared after the reset, or the port is not one.
    #[error(fmt = fmt_no_bootloader)]
    NoBootloader {
        /// The USB identity of the bootloader device waited for after the reset, such as
        /// `2341:005a`; `None` when the port itself did not answer as a bootloader.
        waited_for: Option<String>,
        /// The reset sequence run before waiting, such as `touch-1200` or `custom`; `None` when
        /// nothing was waited for, or for STK500 when the backend pulsed DTR.
        reset: Option<&'static str>,
        /// The protocol of the bootloader, which picks the hint.
        protocol: Protocol,
        /// The baud rates tried on the port, in order; empty for the protocols reached through
        /// the 1200-baud touch, whose USB port ignores the baud rate.
        rates: Vec<u32>,
    },
    /// A backend was asked to erase, write, verify, read or reset before a successful `connect`.
    #[error(
        "the {protocol} backend was asked to erase, write, verify, read or reset before it connected, so nothing was sent to the board: call connect first"
    )]
    NotConnected {
        /// The protocol of the backend.
        protocol: Protocol,
    },
    /// The bootloader lacks the commands nanoflash needs.
    #[error(
        "the bootloader says \"{version}\" and lacks Arduino's SAM-BA extensions X, Y and Z, which nanoflash needs: update the bootloader, or flash with bossac"
    )]
    UnsupportedBootloader {
        /// What the bootloader says of its version.
        version: String,
    },
    /// The USB identity the bootloader of a device shows is unknown, so the device cannot be
    /// reopened after the reset.
    #[error("the USB identity of the bootloader of the device {:04x}:{:04x} is unknown: list it in \"bootloader-devices\" of the board, or double-tap the reset button and pass the bootloader's port", .identity.vendor, .identity.product)]
    UnknownBootloaderDevice {
        /// The USB identity of the device running its application.
        identity: UsbIdentity,
    },
    /// An image or an erase entry starts in the flash the bootloader protects.
    #[error(
        "the {what} starts at 0x{offset:x}, below 0x{writable_from:x}: the bootloader occupies the flash below 0x{writable_from:x} and does not write it; remove it from the manifest or move it to 0x{writable_from:x} or above"
    )]
    BelowWritableFlash {
        /// What starts there, such as `image "bootloader"`.
        what: String,
        /// Its offset.
        offset: u64,
        /// The lowest flash offset the bootloader writes.
        writable_from: u64,
    },
    /// An image or an erase entry ends in the flash the bootloader occupies at the top of the
    /// flash.
    #[error(fmt = fmt_above_writable_flash)]
    AboveWritableFlash {
        /// What ends there, such as `image "application"`.
        what: String,
        /// Its end offset.
        end: u64,
        /// The end of the flash the bootloader writes.
        writable_to: u64,
        /// The protocol of the bootloader, which picks the explanation.
        protocol: Protocol,
    },
    /// The flash read back differs from what was written.
    #[error(
        "the image \"{label}\" does not read back as written: the byte at 0x{offset:x} is 0x{actual:02x} instead of 0x{expected:02x}: flash again; if it fails at the same place, the lock bits of the chip protect that part of the flash"
    )]
    ReadBackDiffers {
        /// The image.
        label: String,
        /// The flash offset of the first differing byte.
        offset: u64,
        /// The byte written.
        expected: u8,
        /// The byte read back.
        actual: u8,
    },
    /// An erase region stops before the end of flash, and the bootloader only erases from an
    /// offset to the end of flash.
    #[error(
        "the erase entry \"{entry}\" covers 0x{offset:x}..0x{end:x}, and the bootloader of the {chip} erases from an offset to the end of flash, so erasing it would also erase 0x{end:x}..0x{flash_size:x}; it was not erased: make the erase entry end at 0x{flash_size:x}, or remove it from the manifest"
    )]
    EraseShortOfFlashEnd {
        /// The chip, such as `samd21g18a`.
        chip: String,
        /// The erase entry: its partition, or `region at 0x<offset>`.
        entry: String,
        /// The flash offset of the region.
        offset: u64,
        /// Its exclusive end.
        end: u64,
        /// The flash size of the chip, where every erase ends.
        flash_size: u64,
    },
    /// An image comes after an image written above it, and the bootloader erases from the
    /// start of an image to the end of flash before writing it.
    #[error(
        "the image \"{label}\" at 0x{offset:x} is written after an image above it, and the bootloader of the {chip} erases from 0x{offset:x} to the end of flash before writing it, which would erase that image, so it was not written: write the images in order of offset"
    )]
    ImageBelowWritten {
        /// The chip, such as `samd21g18a`.
        chip: String,
        /// The image.
        label: String,
        /// Its offset.
        offset: u64,
    },
    /// A page would be programmed where the bootloader does not erase it first: the wiring
    /// bootloader of the Mega 2560 erases one page per page programmed, in order from 0x0,
    /// wherever the programmed page goes.
    #[error(
        "the {what} programs the page at 0x{offset:x}, but the STK500v2 bootloader of the Mega 2560 erases one page per page programmed, in order from 0x0 wherever the page goes, and erases 0x{erases_next:x} next: the page at 0x{offset:x} would not be erased, or another would be; nothing was written: write the images as one run from 0x0 in order of offset and erase only from 0x0, or first erase every page the bootloader erases (--erase-all)"
    )]
    PageOutOfEraseOrder {
        /// What programs the page, such as `image "application"` or `erase region at 0x1000`.
        what: String,
        /// The flash offset of the page.
        offset: u64,
        /// The flash offset of the page the bootloader erases next.
        erases_next: u64,
    },
    /// The protocol has no way to read the flash.
    #[error(fmt = fmt_read_not_supported)]
    ReadNotSupported {
        /// The protocol of the board.
        protocol: Protocol,
        /// The chip, when the answer depends on it (the SAM-BA bootloader of the nRF52840 has no
        /// read command, the one of the SAMD21 has; an Espressif chip in secure download mode has
        /// none).
        chip: Option<String>,
        /// Whether the reason is the secure download mode of an Espressif chip, whose ROM loader
        /// has no command that reads the flash in this mode. The message states this reason only
        /// when the field is `true`.
        secure_download_mode: bool,
        /// The partition asked for, when the read names one.
        partition: Option<String>,
        /// The flash offsets of the first byte asked for and of the end of the range (exclusive),
        /// when they are known: a refusal before the connection, for the whole flash or for a
        /// partition that moves or grows with the flash, comes before the flash size is.
        range: Option<(u64, u64)>,
    },
    /// A range to read ends after the end of the flash.
    #[error(
        "the range 0x{start:x}..0x{end:x} ends past the end of the 0x{flash_size:x} bytes of flash: choose a range inside the flash"
    )]
    ReadOutsideFlash {
        /// The flash offset of the first byte asked for.
        start: u64,
        /// The exclusive end of the range asked for.
        end: u64,
        /// The size of the flash.
        flash_size: u64,
    },
    /// A partition to read is not in the layout of the board.
    #[error(fmt = fmt_read_partition)]
    ReadPartition {
        /// The board.
        board: String,
        /// The partition asked for.
        partition: String,
        /// The partitions of the layout; empty when the board has no layout.
        known: Vec<String>,
    },
    /// The destination of a read refused the bytes.
    #[error("the bytes read from the flash at 0x{offset:x} could not be stored: {message}")]
    ReadOutput {
        /// The flash offset of the chunk that failed.
        offset: u64,
        /// What went wrong, as the destination says.
        message: String,
    },
    /// The bytes of a read do not match the checksum the board computes over the same flash.
    #[error(
        "the 0x{size:x} bytes read at 0x{offset:x} have the {checksum} {read}, but the board computed {computed} over the same flash: the transfer is corrupt, or the bootloader hides its flash, so the read was stopped: try again, and check the cable"
    )]
    ReadChecksumMismatch {
        /// The flash offset of the part checked.
        offset: u64,
        /// The number of bytes of the part checked.
        size: u64,
        /// The checksum of the bytes read, in lowercase hexadecimal.
        read: String,
        /// The checksum the board computed over the flash, in lowercase hexadecimal.
        computed: String,
        /// The checksum, such as `CRC-16`.
        checksum: &'static str,
    },
    /// A UF2 file cannot be built or written. The text is made by the crate `nanoflash-uf2` or
    /// by the code that copies the file, so that this enum stays small.
    #[cfg(feature = "uf2")]
    #[error("{message}")]
    Uf2 {
        /// What went wrong, with the addresses involved.
        message: String,
        /// Who can fix it.
        class: ErrorClass,
    },
    /// A USB DFU device refused a request or answered in a way that the engine does not accept.
    /// The text is made by the crate `nanoflash-dfu`, so that this enum stays small.
    #[cfg(feature = "dfu")]
    #[error("{message}")]
    Dfu {
        /// What went wrong, with the addresses involved.
        message: String,
        /// Who can fix it.
        class: ErrorClass,
    },
}

/// Who can fix an error: the input (exit code 1), the device or its connection (2), or the
/// written data did not read back (3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ErrorClass {
    /// The manifest, the layout, the images or the options.
    Input,
    /// The board, the port or the cable.
    Device,
    /// What was written differs from what reads back.
    Verification,
}

impl Error {
    /// Who can fix this error.
    pub fn class(&self) -> ErrorClass {
        match self {
            Error::UnsupportedReset { .. }
            | Error::OutOfRange { .. }
            | Error::Manifest { .. }
            | Error::Layout { .. }
            | Error::LayoutFile { .. }
            | Error::Table { .. }
            | Error::ImageSource { .. }
            | Error::ChecksumMismatch { .. }
            | Error::ImageRejected { .. }
            | Error::IntelHex { .. }
            | Error::MisplacedIntelHex { .. }
            | Error::ElfNotEnabled { .. }
            | Error::ImageNeedsLayout { .. }
            | Error::UnknownPartition { .. }
            | Error::MisalignedImage { .. }
            | Error::OverlappingImages { .. }
            | Error::ImageTooLarge { .. }
            | Error::PartitionTableImageForDetectedFlash { .. }
            | Error::FixedOffsetOnMovingPartition { .. }
            | Error::ImageOutsideFlash { .. }
            | Error::MisalignedErase { .. }
            | Error::EraseOutsideFlash { .. }
            | Error::OutsideAddressRange { .. }
            | Error::OutsideDetectedFlash { .. }
            | Error::NothingToFlash { .. }
            | Error::EmptyImage { .. }
            | Error::OutOfMemory { .. }
            | Error::UnknownBoard { .. }
            | Error::NoMatchingBoard { .. }
            | Error::SeveralProtocols { .. }
            | Error::SeveralBoards { .. }
            | Error::BoardRequired { .. }
            | Error::ProtocolRequired { .. }
            | Error::ProtocolNotEnabled { .. }
            | Error::UnknownFlashSize
            | Error::FlashSizeNeedsDetectLayout
            | Error::FlashTooSmall { .. }
            | Error::UnknownBootloaderDevice { .. }
            | Error::BelowWritableFlash { .. }
            | Error::AboveWritableFlash { .. }
            | Error::EraseShortOfFlashEnd { .. }
            | Error::ImageBelowWritten { .. }
            | Error::PageOutOfEraseOrder { .. }
            | Error::ReadNotSupported { .. }
            | Error::ReadOutsideFlash { .. }
            | Error::ReadPartition { .. }
            | Error::ReadOutput { .. }
            | Error::NotConnected { .. } => ErrorClass::Input,
            #[cfg(feature = "elf")]
            Error::Elf { .. }
            | Error::MisplacedElf { .. }
            | Error::ApplicationImage { .. }
            | Error::ElfNotAnApplication { .. }
            | Error::MisalignedApplicationImage { .. } => ErrorClass::Input,
            Error::Transport { .. }
            | Error::NoResponse { .. }
            | Error::NoSync { .. }
            | Error::NotInDownloadMode { .. }
            | Error::Rom { .. }
            | Error::Stub { .. }
            | Error::StubStillRuns
            | Error::InvalidResponse { .. }
            | Error::UnknownChip { .. }
            | Error::UnsupportedChip { .. }
            | Error::WrongChip { .. }
            | Error::NoBootloader { .. }
            | Error::UnsupportedBootloader { .. } => ErrorClass::Device,
            Error::VerificationFailed { .. }
            | Error::ReadBackDiffers { .. }
            | Error::ReadChecksumMismatch { .. } => ErrorClass::Verification,
            #[cfg(feature = "uf2")]
            Error::Uf2 { class, .. } => *class,
            #[cfg(feature = "dfu")]
            Error::Dfu { class, .. } => *class,
        }
    }
}

impl From<TransportError> for Error {
    fn from(error: TransportError) -> Self {
        Error::Transport {
            error,
            during: None,
        }
    }
}

impl Error {
    /// Says what was being done when the serial port failed, unless the error already says.
    /// Other errors are returned unchanged.
    pub fn during(self, what: impl FnOnce() -> String) -> Error {
        match self {
            Error::Transport {
                error,
                during: None,
            } => Error::Transport {
                error,
                during: Some(what()),
            },
            other => other,
        }
    }
}

/// A part of a message that exists only when its value does: the text before the value, the
/// value, and the text after it.
struct Optional<'a, T>(&'a str, &'a Option<T>, &'a str);

impl<T: fmt::Display> fmt::Display for Optional<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.1 {
            Some(value) => write!(formatter, "{}{value}{}", self.0, self.2),
            None => Ok(()),
        }
    }
}

/// Values separated by commas.
struct Joined<'a, T>(&'a [T]);

impl<T: fmt::Display> fmt::Display for Joined<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, value) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            write!(formatter, "{value}")?;
        }
        Ok(())
    }
}

/// The message of a manifest that has no board for the device.
fn fmt_no_matching_board(
    identity: &Option<UsbIdentity>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match identity {
        Some(identity) => write!(
            formatter,
            "no board of the manifest matches the device {:04x}:{:04x}",
            identity.vendor, identity.product
        )?,
        None => {
            formatter.write_str("no board of the manifest suits a device without a USB identity")?
        }
    }
    formatter.write_str(": pass --board-identifier, or list the device in the manifest")
}

/// The message of a device whose protocol is not known.
fn fmt_protocol_required(
    identity: &Option<UsbIdentity>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match identity {
        Some(identity) => write!(
            formatter,
            "the protocol of the device {:04x}:{:04x} is unknown",
            identity.vendor, identity.product
        )?,
        None => formatter.write_str("the protocol of the device is unknown")?,
    }
    formatter.write_str(": pass --protocol")
}

/// The message of an error of the serial port, with what was being done and a hint.
fn fmt_transport(
    error: &TransportError,
    during: &Option<String>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    write!(formatter, "{error}{}", Optional(" while ", during, ""))?;
    if *error == TransportError::Disconnected {
        formatter.write_str(": check the cable and the port, then try again")?;
    }
    Ok(())
}

/// The message of the problems of a layout: one line for each.
fn fmt_layout(errors: &[LayoutError], formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (index, error) in errors.iter().enumerate() {
        if index > 0 {
            formatter.write_str("\n")?;
        }
        write!(formatter, "{error}")?;
    }
    Ok(())
}

/// The start of the message of an image whose first address is not where it is written.
fn fmt_misplaced_head(
    formatter: &mut fmt::Formatter<'_>,
    image: &str,
    path: &str,
    start: u64,
    expected: u64,
    partition: &Option<String>,
) -> fmt::Result {
    write!(
        formatter,
        "the {image} image \"{path}\" starts at 0x{start:x}, but "
    )?;
    match partition {
        Some(partition) => write!(
            formatter,
            "the partition \"{partition}\" it is written to starts at 0x{expected:x}"
        ),
        None => write!(formatter, "the manifest places it at 0x{expected:x}"),
    }
}

/// The message of an Intel HEX image that does not start where it is written.
fn fmt_misplaced_intel_hex(
    path: &str,
    start: &u64,
    expected: &u64,
    base_address: &u64,
    partition: &Option<String>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    fmt_misplaced_head(formatter, "Intel HEX", path, *start, *expected, partition)?;
    match (start.checked_sub(*base_address), partition) {
        (Some(offset), Some(_)) => write!(
            formatter,
            ": fix the partition of the image (it starts at the flash offset 0x{offset:x}), or rebuild it for that partition"
        ),
        (Some(offset), None) => write!(
            formatter,
            ": fix the offset of the image to 0x{offset:x}, or name the partition that starts there"
        ),
        (None, _) => write!(
            formatter,
            ": it starts below the flash, which starts at 0x{base_address:x}: rebuild it for this board, or fix the base address of the layout"
        ),
    }
}

/// The message of an ELF image that does not start where it is written.
#[cfg(feature = "elf")]
fn fmt_misplaced_elf(
    path: &str,
    start: &u64,
    expected: &u64,
    base_address: &u64,
    partition: &Option<String>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    fmt_misplaced_head(formatter, "ELF", path, *start, *expected, partition)?;
    match (start.checked_sub(*base_address), partition) {
        (Some(offset), Some(_)) => write!(
            formatter,
            ": link it for that partition (memory.x), or fix the partition of the image (it starts at the flash offset 0x{offset:x})"
        ),
        (Some(offset), None) => write!(
            formatter,
            ": fix the offset of the image to 0x{offset:x}, or name the partition that starts there"
        ),
        (None, _) => write!(
            formatter,
            ": it starts below the flash, which starts at 0x{base_address:x}: link it for this board, or fix the base address of the layout"
        ),
    }
}

/// The message of a read that the protocol cannot do.
fn fmt_read_not_supported(
    protocol: &Protocol,
    chip: &Option<String>,
    secure_download_mode: &bool,
    partition: &Option<String>,
    range: &Option<(u64, u64)>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    write!(formatter, "the {protocol} protocol cannot read the flash")?;
    if let Some(partition) = partition {
        write!(formatter, " of the partition \"{partition}\"")?;
    }
    if let Some((start, end)) = range {
        write!(formatter, " at 0x{start:x}..0x{end:x}")?;
    }
    formatter.write_str(": ")?;
    match (*secure_download_mode, protocol, chip) {
        (true, _, Some(chip)) => write!(
            formatter,
            "the {chip} is in secure download mode, and its ROM loader has no command that reads the flash in this mode: no tool can read the flash through the serial port"
        ),
        (true, _, None) => formatter.write_str(
            "the chip is in secure download mode, and its ROM loader has no command that reads the flash in this mode: no tool can read the flash through the serial port",
        ),
        (false, Protocol::Samba, Some(chip)) => write!(
            formatter,
            "the bootloader of the {chip} has no command that reads the flash, it only computes a CRC-16 of it: read it with a debug probe"
        ),
        (false, _, Some(chip)) => write!(
            formatter,
            "the bootloader of the {chip} has no command that reads the flash"
        ),
        (false, _, None) => formatter.write_str("the bootloader has no command that reads the flash"),
    }
}

/// The message of a partition to read that is not in the layout.
fn fmt_read_partition(
    board: &str,
    partition: &str,
    known: &[String],
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    if known.is_empty() {
        write!(
            formatter,
            "the board \"{board}\" has no layout, so it has no partition \"{partition}\": add a \"layout\" to the board, or read a range of flash"
        )
    } else {
        write!(
            formatter,
            "the layout of the board \"{board}\" has no partition \"{partition}\": the partitions are {}",
            known.join(", ")
        )
    }
}

/// The message of an image or an erase entry that ends past what the bootloader writes.
fn fmt_above_writable_flash(
    what: &str,
    end: &u64,
    writable_to: &u64,
    protocol: &Protocol,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    if *protocol == Protocol::Stk500v2 {
        write!(
            formatter,
            "the {what} ends at 0x{end:x}, past 0x{writable_to:x}: the STK500v2 bootloader of the Mega 2560 erases pages only below 0x{writable_to:x}, 16 KiB under the end of flash although it occupies only the last 8 KiB, so the pages past 0x{writable_to:x} would be programmed without being erased; remove it from the manifest or make it end at 0x{writable_to:x} or below"
        )
    } else {
        write!(
            formatter,
            "the {what} ends at 0x{end:x}, past 0x{writable_to:x}: the bootloader occupies the flash from 0x{writable_to:x} and does not write it; remove it from the manifest or make it end at 0x{writable_to:x} or below"
        )
    }
}

/// The message of a bootloader that did not answer. The hint depends on the protocol.
fn fmt_no_bootloader(
    waited_for: &Option<String>,
    reset: &Option<&'static str>,
    protocol: &Protocol,
    rates: &[u32],
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match protocol {
        // The Espressif backend reports `NoSync` instead.
        Protocol::Espressif | Protocol::Samba => match (waited_for, reset) {
            (Some(filter), Some("touch-1200")) => write!(
                formatter,
                "no bootloader device matching {filter} appeared within 15 s after the 1200-baud touch: double-tap the reset button of the board (its LED pulses in the bootloader), then try again"
            ),
            (Some(filter), Some(reset)) => write!(
                formatter,
                "no bootloader device matching {filter} appeared within 15 s after the reset sequence \"{reset}\" of the board: check the reset sequence of the board in the manifest, or double-tap the reset button of the board (its LED pulses in the bootloader) and try again"
            ),
            (Some(filter), None) => write!(
                formatter,
                "no bootloader device matching {filter} appeared within 15 s after the reset: double-tap the reset button of the board (its LED pulses in the bootloader), then try again"
            ),
            (None, _) => formatter.write_str(
                "no SAM-BA bootloader answered on the port: double-tap the reset button of the board (its LED pulses in the bootloader), then try again with the port it shows",
            ),
        },
        Protocol::Avr109 => match (waited_for, reset) {
            (Some(filter), Some("touch-1200")) => write!(
                formatter,
                "no bootloader device matching {filter} appeared after the 1200-baud touch: press the reset button of the board once (its LED pulses for 8 s in the bootloader), then try again with the port it shows"
            ),
            (Some(filter), Some(reset)) => write!(
                formatter,
                "no bootloader device matching {filter} appeared after the reset sequence \"{reset}\" of the board: check the reset sequence of the board in the manifest, or press the reset button of the board once (its LED pulses for 8 s in the bootloader) and try again with the port it shows"
            ),
            (Some(filter), None) => write!(
                formatter,
                "no bootloader device matching {filter} appeared after the reset: press the reset button of the board once (its LED pulses for 8 s in the bootloader), then try again with the port it shows"
            ),
            (None, _) => formatter.write_str(
                "no AVR109 bootloader answered on the port: press the reset button of the board once (its LED pulses for 8 s in the bootloader), then try again with the port it shows",
            ),
        },
        Protocol::Jtag2Updi => match (waited_for, reset) {
            (Some(filter), Some("touch-1200")) => write!(
                formatter,
                "no bridge device matching {filter} appeared after the 1200-baud touch: unplug the board, plug it in again and try again"
            ),
            (Some(filter), Some(reset)) => write!(
                formatter,
                "no bridge device matching {filter} appeared after the reset sequence \"{reset}\" of the board: check the reset sequence of the board in the manifest, or unplug the board, plug it in again and try again"
            ),
            (Some(filter), None) => write!(
                formatter,
                "no bridge device matching {filter} appeared after the reset: unplug the board, plug it in again and try again"
            ),
            (None, _) => formatter.write_str(
                "no JTAG2UPDI bridge answered on the port: unplug the board, plug it in again and try again with the port it shows",
            ),
        },
        Protocol::Stk500v1 | Protocol::Stk500v2 => {
            let name = if *protocol == Protocol::Stk500v1 {
                "STK500v1"
            } else {
                "STK500v2"
            };
            write!(formatter, "no {name} bootloader answered on the port")?;
            let mut rates = rates.iter();
            if let Some(first) = rates.next() {
                write!(formatter, " at {first}")?;
                for rate in rates {
                    write!(formatter, " and {rate}")?;
                }
                formatter.write_str(" baud")?;
            }
            if *reset == Some("custom") {
                formatter.write_str(
                    " after the reset sequence \"custom\" of the board: check the port and the cable and the reset sequence of the board in the manifest, or press the reset button of the board just before flashing",
                )
            } else if *reset == Some("none") {
                formatter.write_str(
                    " with the reset sequence \"none\" of the board, which does not reset it: press the reset button of the board just before flashing, or check the port and the cable",
                )
            } else {
                formatter.write_str(
                    ": check the port and the cable, or press the reset button of the board just before flashing (its automatic reset through DTR may be missing)",
                )
            }
        }
        // A protocol that this match does not know yet: the generic message.
        _ => write!(formatter, "no {protocol} bootloader answered on the port"),
    }
}

/// The meaning of an Espressif ROM loader error code.
pub(crate) fn rom_error(code: u8) -> &'static str {
    match code {
        0x05 => "the message is malformed",
        0x06 => "the command failed",
        0x07 => "bad checksum",
        0x08 => "flash write failed (read-back mismatch)",
        0x09 => "flash read failed",
        0x0A => "bad flash read length",
        0x0B => "decompression failed",
        0x0C => "decompressed data has a bad Adler-32 checksum",
        0x0D => "bad decompression parameter",
        0x0E => "bad RAM binary size",
        0x0F => "bad RAM binary address",
        0x64 => "invalid parameter",
        0x65 => "invalid format",
        0x66 => "description too long",
        0x67 => "bad encoding description",
        0x69 => "insufficient storage",
        _ => "unknown error",
    }
}

/// The name of a status code of the flasher stub (`commands.h` of esp-flasher-stub): the high
/// byte of its 16-bit response code.
pub(crate) fn stub_error(code: u8) -> &'static str {
    match code {
        0xC0 => "bad data length",
        0xC1 => "bad checksum",
        0xC2 => "bad block size",
        0xC3 => "invalid command",
        0xC4 => "failed SPI operation",
        0xC5 => "failed SPI unlock",
        0xC6 => "not in flash mode",
        0xC7 => "inflate error",
        0xC8 => "not enough data",
        0xC9 => "too much data",
        0xCA => "NAND program failed",
        0xCB => "NAND erase failed",
        0xFF => "command not implemented",
        _ => "unknown error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[cfg(feature = "dfu")]
    #[test]
    fn a_dfu_error_has_the_text_and_the_class_that_the_engine_gives() {
        let error = Error::Dfu {
            message: "the device reported errVERIFY".to_string(),
            class: ErrorClass::Device,
        };
        assert_eq!(error.to_string(), "the device reported errVERIFY");
        assert_eq!(error.class(), ErrorClass::Device);
    }

    #[test]
    fn stub_errors_have_names() {
        assert_eq!(stub_error(0xC4), "failed SPI operation");
        assert_eq!(stub_error(0xFF), "command not implemented");
        assert_eq!(stub_error(0x00), "unknown error");
        let error = Error::Stub {
            command: "READ_FLASH",
            code: 0xC4,
        };
        assert_eq!(error.class(), ErrorClass::Device);
        assert_eq!(
            error.to_string(),
            "the flasher stub refused READ_FLASH: failed SPI operation (0xc4)"
        );
        assert_eq!(Error::StubStillRuns.class(), ErrorClass::Device);
    }

    #[test]
    fn rom_errors_have_names() {
        assert_eq!(rom_error(0x07), "bad checksum");
        assert_eq!(rom_error(0x01), "unknown error");
    }

    #[test]
    fn bootloader_errors_have_their_class_and_hint() {
        let waited = Error::NoBootloader {
            waited_for: Some("2341:005a".into()),
            reset: Some("touch-1200"),
            protocol: Protocol::Samba,
            rates: Vec::new(),
        };
        assert_eq!(waited.class(), ErrorClass::Device);
        assert_eq!(
            waited.to_string(),
            "no bootloader device matching 2341:005a appeared within 15 s after the 1200-baud touch: double-tap the reset button of the board (its LED pulses in the bootloader), then try again"
        );
        let custom = Error::NoBootloader {
            waited_for: Some("2341:005a".into()),
            reset: Some("custom"),
            protocol: Protocol::Samba,
            rates: Vec::new(),
        };
        assert_eq!(
            custom.to_string(),
            "no bootloader device matching 2341:005a appeared within 15 s after the reset sequence \"custom\" of the board: check the reset sequence of the board in the manifest, or double-tap the reset button of the board (its LED pulses in the bootloader) and try again"
        );
        let silent = Error::NoBootloader {
            waited_for: None,
            reset: None,
            protocol: Protocol::Samba,
            rates: Vec::new(),
        };
        assert_eq!(silent.class(), ErrorClass::Device);
        assert_eq!(
            silent.to_string(),
            "no SAM-BA bootloader answered on the port: double-tap the reset button of the board (its LED pulses in the bootloader), then try again with the port it shows"
        );
        let early = Error::NotConnected {
            protocol: Protocol::Samba,
        };
        assert_eq!(early.class(), ErrorClass::Input);
        assert_eq!(
            early.to_string(),
            "the samba backend was asked to erase, write, verify, read or reset before it connected, so nothing was sent to the board: call connect first"
        );
        let unsupported = Error::UnsupportedBootloader {
            version: "v1.1 [Arduino:IKXYZ]".into(),
        };
        assert_eq!(unsupported.class(), ErrorClass::Device);
        assert_eq!(
            unsupported.to_string(),
            "the bootloader says \"v1.1 [Arduino:IKXYZ]\" and lacks Arduino's SAM-BA extensions X, Y and Z, which nanoflash needs: update the bootloader, or flash with bossac"
        );
        let unknown = Error::UnknownBootloaderDevice {
            identity: UsbIdentity {
                vendor: 0x2341,
                product: 0x805a,
                serial_number: None,
            },
        };
        assert_eq!(unknown.class(), ErrorClass::Input);
        assert_eq!(
            unknown.to_string(),
            "the USB identity of the bootloader of the device 2341:805a is unknown: list it in \"bootloader-devices\" of the board, or double-tap the reset button and pass the bootloader's port"
        );
        let below = Error::BelowWritableFlash {
            what: "image \"bootloader\"".into(),
            offset: 0,
            writable_from: 0x1_0000,
        };
        assert_eq!(below.class(), ErrorClass::Input);
        assert_eq!(
            below.to_string(),
            "the image \"bootloader\" starts at 0x0, below 0x10000: the bootloader occupies the flash below 0x10000 and does not write it; remove it from the manifest or move it to 0x10000 or above"
        );
        let above = Error::AboveWritableFlash {
            what: "image \"application\"".into(),
            end: 0x7E01,
            writable_to: 0x7E00,
            protocol: Protocol::Stk500v1,
        };
        assert_eq!(above.class(), ErrorClass::Input);
        assert_eq!(
            above.to_string(),
            "the image \"application\" ends at 0x7e01, past 0x7e00: the bootloader occupies the flash from 0x7e00 and does not write it; remove it from the manifest or make it end at 0x7e00 or below"
        );
        let mega = Error::AboveWritableFlash {
            what: "image \"application\"".into(),
            end: 0x3_C100,
            writable_to: 0x3_C000,
            protocol: Protocol::Stk500v2,
        };
        assert_eq!(mega.class(), ErrorClass::Input);
        assert_eq!(
            mega.to_string(),
            "the image \"application\" ends at 0x3c100, past 0x3c000: the STK500v2 bootloader of the Mega 2560 erases pages only below 0x3c000, 16 KiB under the end of flash although it occupies only the last 8 KiB, so the pages past 0x3c000 would be programmed without being erased; remove it from the manifest or make it end at 0x3c000 or below"
        );
        let short = Error::EraseShortOfFlashEnd {
            chip: "samd21g18a".into(),
            entry: "storage".into(),
            offset: 0x8000,
            end: 0x9000,
            flash_size: 0x4_0000,
        };
        assert_eq!(short.class(), ErrorClass::Input);
        assert_eq!(
            short.to_string(),
            "the erase entry \"storage\" covers 0x8000..0x9000, and the bootloader of the samd21g18a erases from an offset to the end of flash, so erasing it would also erase 0x9000..0x40000; it was not erased: make the erase entry end at 0x40000, or remove it from the manifest"
        );
        let order = Error::ImageBelowWritten {
            chip: "samd21g18a".into(),
            label: "low".into(),
            offset: 0x2000,
        };
        assert_eq!(order.class(), ErrorClass::Input);
        assert_eq!(
            order.to_string(),
            "the image \"low\" at 0x2000 is written after an image above it, and the bootloader of the samd21g18a erases from 0x2000 to the end of flash before writing it, which would erase that image, so it was not written: write the images in order of offset"
        );
    }

    #[test]
    fn pages_out_of_erase_order_are_input_errors() {
        let error = Error::PageOutOfEraseOrder {
            what: "image \"application\"".into(),
            offset: 0x100,
            erases_next: 0,
        };
        assert_eq!(error.class(), ErrorClass::Input);
        assert_eq!(
            error.to_string(),
            "the image \"application\" programs the page at 0x100, but the STK500v2 bootloader of the Mega 2560 erases one page per page programmed, in order from 0x0 wherever the page goes, and erases 0x0 next: the page at 0x100 would not be erased, or another would be; nothing was written: write the images as one run from 0x0 in order of offset and erase only from 0x0, or first erase every page the bootloader erases (--erase-all)"
        );
    }

    #[test]
    fn read_back_differences_are_verification_failures() {
        let error = Error::ReadBackDiffers {
            label: "application".into(),
            offset: 0x85,
            expected: 0x0f,
            actual: 0xff,
        };
        assert_eq!(error.class(), ErrorClass::Verification);
        assert_eq!(
            error.to_string(),
            "the image \"application\" does not read back as written: the byte at 0x85 is 0xff instead of 0x0f: flash again; if it fails at the same place, the lock bits of the chip protect that part of the flash"
        );
    }

    #[test]
    fn reads_that_cannot_happen_are_input_errors() {
        let espressif = Error::ReadNotSupported {
            protocol: Protocol::Espressif,
            chip: Some("esp32-s3".into()),
            secure_download_mode: true,
            partition: None,
            range: Some((0, 0x40_0000)),
        };
        assert_eq!(espressif.class(), ErrorClass::Input);
        assert_eq!(
            espressif.to_string(),
            "the espressif protocol cannot read the flash at 0x0..0x400000: the esp32-s3 is in secure download mode, and its ROM loader has no command that reads the flash in this mode: no tool can read the flash through the serial port"
        );
        let espressif_unknown_chip = Error::ReadNotSupported {
            protocol: Protocol::Espressif,
            chip: None,
            secure_download_mode: true,
            partition: None,
            range: None,
        };
        assert_eq!(
            espressif_unknown_chip.to_string(),
            "the espressif protocol cannot read the flash: the chip is in secure download mode, and its ROM loader has no command that reads the flash in this mode: no tool can read the flash through the serial port"
        );
        // The message follows the stated reason, not the protocol or the absence of a chip.
        let espressif_other_reason = Error::ReadNotSupported {
            protocol: Protocol::Espressif,
            chip: Some("esp8266".into()),
            secure_download_mode: false,
            partition: None,
            range: None,
        };
        assert_eq!(
            espressif_other_reason.to_string(),
            "the espressif protocol cannot read the flash: the bootloader of the esp8266 has no command that reads the flash"
        );
        let samba = Error::ReadNotSupported {
            protocol: Protocol::Samba,
            chip: Some("nrf52840".into()),
            secure_download_mode: false,
            partition: None,
            range: Some((0x1_0000, 0x2_0000)),
        };
        assert_eq!(
            samba.to_string(),
            "the samba protocol cannot read the flash at 0x10000..0x20000: the bootloader of the nrf52840 has no command that reads the flash, it only computes a CRC-16 of it: read it with a debug probe"
        );
        let other = Error::ReadNotSupported {
            protocol: Protocol::Avr109,
            chip: None,
            secure_download_mode: false,
            partition: None,
            range: Some((0, 0x100)),
        };
        assert_eq!(
            other.to_string(),
            "the avr109 protocol cannot read the flash at 0x0..0x100: the bootloader has no command that reads the flash"
        );
        let unknown_range = Error::ReadNotSupported {
            protocol: Protocol::Avr109,
            chip: None,
            secure_download_mode: false,
            partition: None,
            range: None,
        };
        assert_eq!(
            unknown_range.to_string(),
            "the avr109 protocol cannot read the flash: the bootloader has no command that reads the flash"
        );
        let partition = Error::ReadNotSupported {
            protocol: Protocol::Samba,
            chip: Some("nrf52840".into()),
            secure_download_mode: false,
            partition: Some("application".into()),
            range: Some((0x1_0000, 0xE_0000)),
        };
        assert_eq!(
            partition.to_string(),
            "the samba protocol cannot read the flash of the partition \"application\" at 0x10000..0xe0000: the bootloader of the nrf52840 has no command that reads the flash, it only computes a CRC-16 of it: read it with a debug probe"
        );
        let outside = Error::ReadOutsideFlash {
            start: 0x7F00,
            end: 0x8100,
            flash_size: 0x8000,
        };
        assert_eq!(outside.class(), ErrorClass::Input);
        assert_eq!(
            outside.to_string(),
            "the range 0x7f00..0x8100 ends past the end of the 0x8000 bytes of flash: choose a range inside the flash"
        );
        let no_layout = Error::ReadPartition {
            board: "uno".into(),
            partition: "application".into(),
            known: Vec::new(),
        };
        assert_eq!(no_layout.class(), ErrorClass::Input);
        assert_eq!(
            no_layout.to_string(),
            "the board \"uno\" has no layout, so it has no partition \"application\": add a \"layout\" to the board, or read a range of flash"
        );
        let unknown = Error::ReadPartition {
            board: "uno".into(),
            partition: "data".into(),
            known: alloc::vec!["bootloader".into(), "application".into()],
        };
        assert_eq!(
            unknown.to_string(),
            "the layout of the board \"uno\" has no partition \"data\": the partitions are bootloader, application"
        );
        let output = Error::ReadOutput {
            offset: 0x80,
            message: "no space left on device".into(),
        };
        assert_eq!(output.class(), ErrorClass::Input);
        assert_eq!(
            output.to_string(),
            "the bytes read from the flash at 0x80 could not be stored: no space left on device"
        );
    }

    #[test]
    fn a_read_that_does_not_match_its_checksum_is_a_verification_failure() {
        let error = Error::ReadChecksumMismatch {
            offset: 0x2000,
            size: 0x1000,
            read: "d5b0".into(),
            computed: "d5b1".into(),
            checksum: "CRC-16",
        };
        assert_eq!(error.class(), ErrorClass::Verification);
        assert_eq!(
            error.to_string(),
            "the 0x1000 bytes read at 0x2000 have the CRC-16 d5b0, but the board computed d5b1 over the same flash: the transfer is corrupt, or the bootloader hides its flash, so the read was stopped: try again, and check the cable"
        );
    }

    #[test]
    fn no_bootloader_names_the_protocol_hint() {
        let caterina = Error::NoBootloader {
            waited_for: Some("2341:0036".into()),
            reset: Some("touch-1200"),
            protocol: Protocol::Avr109,
            rates: Vec::new(),
        };
        assert_eq!(caterina.class(), ErrorClass::Device);
        assert_eq!(
            caterina.to_string(),
            "no bootloader device matching 2341:0036 appeared after the 1200-baud touch: press the reset button of the board once (its LED pulses for 8 s in the bootloader), then try again with the port it shows"
        );
        let custom = Error::NoBootloader {
            waited_for: Some("2341:0036".into()),
            reset: Some("custom"),
            protocol: Protocol::Avr109,
            rates: Vec::new(),
        };
        assert_eq!(
            custom.to_string(),
            "no bootloader device matching 2341:0036 appeared after the reset sequence \"custom\" of the board: check the reset sequence of the board in the manifest, or press the reset button of the board once (its LED pulses for 8 s in the bootloader) and try again with the port it shows"
        );
        let silent = Error::NoBootloader {
            waited_for: None,
            reset: None,
            protocol: Protocol::Avr109,
            rates: Vec::new(),
        };
        assert_eq!(
            silent.to_string(),
            "no AVR109 bootloader answered on the port: press the reset button of the board once (its LED pulses for 8 s in the bootloader), then try again with the port it shows"
        );
        let every = Error::NoBootloader {
            waited_for: Some("2341:0058".into()),
            reset: Some("touch-1200"),
            protocol: Protocol::Jtag2Updi,
            rates: Vec::new(),
        };
        assert_eq!(every.class(), ErrorClass::Device);
        assert_eq!(
            every.to_string(),
            "no bridge device matching 2341:0058 appeared after the 1200-baud touch: unplug the board, plug it in again and try again"
        );
        let optiboot = Error::NoBootloader {
            waited_for: None,
            reset: None,
            protocol: Protocol::Stk500v1,
            rates: alloc::vec![115_200, 57_600],
        };
        assert_eq!(optiboot.class(), ErrorClass::Device);
        assert_eq!(
            optiboot.to_string(),
            "no STK500v1 bootloader answered on the port at 115200 and 57600 baud: check the port and the cable, or press the reset button of the board just before flashing (its automatic reset through DTR may be missing)"
        );
        let wiring = Error::NoBootloader {
            waited_for: None,
            reset: Some("none"),
            protocol: Protocol::Stk500v2,
            rates: alloc::vec![115_200],
        };
        assert_eq!(
            wiring.to_string(),
            "no STK500v2 bootloader answered on the port at 115200 baud with the reset sequence \"none\" of the board, which does not reset it: press the reset button of the board just before flashing, or check the port and the cable"
        );
        let custom = Error::NoBootloader {
            waited_for: None,
            reset: Some("custom"),
            protocol: Protocol::Stk500v1,
            rates: alloc::vec![57_600],
        };
        assert_eq!(
            custom.to_string(),
            "no STK500v1 bootloader answered on the port at 57600 baud after the reset sequence \"custom\" of the board: check the port and the cable and the reset sequence of the board in the manifest, or press the reset button of the board just before flashing"
        );
    }

    #[test]
    fn verification_failures_name_their_checksum() {
        let error = Error::VerificationFailed {
            label: "application".into(),
            offset: 0x1_1000,
            size: 0x1000,
            expected: "d5b0".into(),
            actual: "1234".into(),
            checksum: "CRC-16",
        };
        assert_eq!(error.class(), ErrorClass::Verification);
        assert_eq!(
            error.to_string(),
            "the image \"application\" at 0x11000 (0x1000 bytes) does not read back as written: the board computed the CRC-16 1234 instead of d5b0: flash again, and check the power supply and the flash size of the board if it fails again"
        );
    }
}
