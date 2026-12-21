//! The `nanoflash` command.
//!
//! This library holds the code of the two binaries of the package, `nanoflash` and
//! `cargo-nanoflash`. The command is the interface: nothing in it is a stable Rust API.

#![doc(hidden)]
#![forbid(unsafe_code)]

mod arguments;
mod board;
mod device;
mod espressif_image;
mod guard;
mod image;
mod layout;
mod monitor;
mod output;
mod read;
mod remote;
mod run;
mod source;
mod usb;
mod volume;

use arguments::{DetectArguments, FlashArguments, MonitorArguments, ReadArguments, RunArguments};
use getargs_derive::{Error as ArgumentError, GetArgs, Subcommand, ValueEnum};
use monitor::lines::{Record, json_line};
use output::{Failure, Mode};
use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

/// Lay out flash and write firmware to microcontroller boards of any vendor.
#[derive(Debug, GetArgs)]
#[command(name = "nanoflash", version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Work with a layout file.
    Layout {
        #[command(subcommand)]
        command: LayoutCommand,
    },
    /// Write the images of a board to the device on a serial port.
    Flash(FlashArguments),
    /// Read the flash of the device on a serial port into a file: a backup before flashing.
    Read(ReadArguments),
    /// Connect to a device and tell what chip it is.
    Detect(DetectArguments),
    /// Show what a board writes to its serial port and send what you type.
    Monitor(MonitorArguments),
    /// Flash an application, then show what it writes to its serial port: a runner for Cargo.
    Run(RunArguments),
    /// Work with flash images.
    Image {
        #[command(subcommand)]
        command: ImageCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ImageCommand {
    /// Merge the images of a board into one flash image.
    Build {
        /// The board manifest (TOML or JSON); by default the board of the Cargo package.
        #[arg(long, value_name = "MANIFEST")]
        board: Option<PathBuf>,
        /// The board of the manifest, when it has several; by default the one the Cargo package names.
        #[arg(long)]
        board_identifier: Option<String>,
        /// The file to write.
        #[arg(long)]
        output: PathBuf,
        /// The format of the file: the flash image, or a UF2 file that a UF2 bootloader takes by file copy.
        #[arg(long, value_enum, default_value_t = ImageFormat::Binary)]
        format: ImageFormat,
        /// Pad the image to the flash size of the layout (the minimum of a "detect" layout, or --flash-size).
        #[arg(long)]
        fill: bool,
        /// Build for this flash size a layout whose flash size is "detect", such as "16 MiB"; by default for its minimum.
        #[arg(long, value_name = "SIZE")]
        flash_size: Option<String>,
        /// Print one JSON document instead of a sentence.
        #[arg(long)]
        json: bool,
    },
}

/// The formats of the file of `image build`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ImageFormat {
    /// The flash image, from offset 0, `0xFF` between the images.
    Binary,
    /// A UF2 file: blocks at the addresses of the memory map, for the family of the chip.
    Uf2,
}

/// How progress is reported on standard error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ProgressFormat {
    /// One line per stage.
    Human,
    /// One JSON object per event.
    Json,
    /// Nothing.
    Quiet,
}

/// The protocols `detect` can be told to speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ProtocolArgument {
    /// The Espressif ROM loader.
    Espressif,
    /// Arduino's SAM-BA bootloaders (Nano 33 BLE, SAMD21 boards).
    Samba,
    /// STK500v1: Arduino Uno, Nano, Pro Mini (Optiboot, old bootloader); `arduino` in
    /// `boards.txt`.
    #[value(alias = "arduino")]
    Stk500v1,
    /// STK500v2: Arduino Mega 2560; `wiring` in `boards.txt`.
    #[value(alias = "wiring")]
    Stk500v2,
    /// AVR109: Arduino Leonardo, Micro, Pro Micro (Caterina).
    Avr109,
    /// JTAG2UPDI: Arduino Nano Every (ATmega4809).
    #[value(name = "jtag2updi")]
    Jtag2Updi,
    /// USB DFU: the system bootloader of an STM32, found by its USB identity, not a serial port.
    Dfu,
}

#[derive(Debug, Subcommand)]
enum LayoutCommand {
    /// Check a layout and print the offset, size and headroom of every partition.
    Check {
        /// The layout file; by default the layout of the board of the Cargo package, or of --manifest.
        layout: Option<PathBuf>,
        /// An image written to a partition, as PARTITION=FILE (repeatable).
        #[arg(
            long = "image",
            value_name = "PARTITION=FILE",
            conflicts_with = "manifest"
        )]
        images: Vec<String>,
        /// A board manifest: check the images it writes instead.
        #[arg(long, value_name = "MANIFEST")]
        manifest: Option<PathBuf>,
        /// The board of the manifest, when several use the layout; by default the one the Cargo package names.
        #[arg(long)]
        board_identifier: Option<String>,
        /// Resolve a layout whose flash size is "detect" for this flash size, such as "16 MiB"; images are still checked against the minimum flash size, as `flash` does.
        #[arg(long, value_name = "SIZE")]
        flash_size: Option<String>,
        /// Print one JSON document instead of the table.
        #[arg(long)]
        json: bool,
    },
    /// Write a partition table, a linker script or constants for a layout.
    Write {
        /// The layout file.
        layout: PathBuf,
        /// What to write.
        #[arg(long, value_enum)]
        format: Format,
        /// The file to write.
        #[arg(long)]
        output: PathBuf,
        /// Resolve a layout whose flash size is "detect" for this flash size, such as "16 MiB".
        #[arg(long, value_name = "SIZE")]
        flash_size: Option<String>,
        /// Print one JSON document instead of a sentence.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// The Espressif partition table (binary).
    Espressif,
    /// The master boot record (binary).
    Mbr,
    /// Linker memory regions (text).
    Linker,
    /// Rust constants for a build script (text).
    Constants,
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Format::Espressif => "espressif",
            Format::Mbr => "mbr",
            Format::Linker => "linker",
            Format::Constants => "constants",
        }
    }
}

/// Run the `nanoflash` command with `arguments`, which do not include the program name.
/// Return the exit code.
pub fn main_with(arguments: Vec<OsString>) -> ExitCode {
    let arguments_parsed = match parse(&arguments) {
        Ok(parsed) => parsed,
        Err(error) => return argument_error(error, &arguments),
    };
    if let Command::Run(arguments) = &arguments_parsed.command
        && let Some(address) = &arguments.remote
    {
        return remote::command(&remote::RemoteArguments {
            address,
            target: arguments.target.as_deref(),
            list_targets: arguments.list_targets,
            image: arguments.image.as_deref(),
            end: arguments.end(),
            queue_wait: arguments.queue_wait.as_deref(),
            raw: arguments.raw,
            json: arguments.json,
        });
    }
    let (mode, result) = run(arguments_parsed.command);
    match result {
        Ok(text) => emit(&mut io::stdout().lock(), &text, 0),
        // The monitor printed the result of the run: only the exit code is left.
        Err(failure) if failure.is_reported() => ExitCode::from(failure.code()),
        Err(failure) => match mode {
            Mode::Json => emit(&mut io::stdout().lock(), &failure.json(), failure.code()),
            Mode::JsonLines => {
                let line = json_line(SystemTime::now(), &Record::Error(&failure.objects()));
                emit(&mut io::stdout().lock(), &line, failure.code())
            }
            Mode::Human => emit(&mut io::stderr().lock(), &failure.human(), failure.code()),
        },
    }
}

/// Parse `arguments`, which do not include the program name. On Unix an argument can be any
/// bytes, as for a path; elsewhere it must be Unicode text.
#[cfg(unix)]
fn parse(arguments: &[OsString]) -> Result<Arguments, ArgumentError<'_>> {
    use std::os::unix::ffi::OsStrExt;
    Arguments::from_bytes(arguments.iter().map(|argument| argument.as_bytes()))
}

/// Parse `arguments`, which do not include the program name. On Unix an argument can be any
/// bytes, as for a path; elsewhere it must be Unicode text.
#[cfg(not(unix))]
fn parse(arguments: &[OsString]) -> Result<Arguments, ArgumentError<'_>> {
    let mut texts = Vec::with_capacity(arguments.len());
    for argument in arguments {
        match argument.to_str() {
            Some(text) => texts.push(text),
            None => {
                return Err(ArgumentError::InvalidUtf8 {
                    name: None,
                    value: argument.as_encoded_bytes(),
                });
            }
        }
    }
    Arguments::from_args(texts.into_iter())
}

/// Run a command: how it prints, and what it printed or why it failed.
fn run(command: Command) -> (Mode, Result<String, Failure>) {
    match command {
        Command::Layout { command } => match command {
            LayoutCommand::Check {
                layout,
                images,
                manifest,
                board_identifier,
                flash_size,
                json,
            } => (
                Mode::document(json),
                layout::check_command(&layout::CheckArguments {
                    layout: layout.as_deref(),
                    images: &images,
                    manifest: manifest.as_deref(),
                    board_identifier: board_identifier.as_deref(),
                    flash_size: flash_size.as_deref(),
                    json,
                }),
            ),
            LayoutCommand::Write {
                layout,
                format,
                output,
                flash_size,
                json,
            } => (
                Mode::document(json),
                layout::write(&layout, format, &output, json, flash_size.as_deref()),
            ),
        },
        Command::Flash(arguments) => (
            Mode::document(arguments.reporting.json),
            board::choose(
                "--board",
                arguments.board.as_deref(),
                arguments.board_identifier.as_deref(),
            )
            .and_then(|choice| device::flash_command(&arguments, &choice)),
        ),
        Command::Read(arguments) => (
            Mode::document(arguments.reporting.json),
            board::choose(
                "--board",
                arguments.board.as_deref(),
                arguments.board_identifier.as_deref(),
            )
            .and_then(|choice| read::read_command(&arguments, &choice)),
        ),
        Command::Detect(arguments) => (
            Mode::document(arguments.reporting.json),
            device::detect_command(&arguments),
        ),
        Command::Monitor(arguments) => (
            if arguments.json {
                Mode::JsonLines
            } else {
                Mode::Human
            },
            board::choose_optional(
                "--board",
                arguments.board.as_deref(),
                arguments.board_identifier.as_deref(),
            )
            .and_then(|choice| device::monitor_command(&arguments, choice.as_ref())),
        ),
        Command::Run(arguments) => (
            if arguments.json && !arguments.no_monitor {
                Mode::JsonLines
            } else {
                Mode::document(arguments.json)
            },
            board::choose(
                "--board",
                arguments.board.as_deref(),
                arguments.board_identifier.as_deref(),
            )
            .and_then(|choice| run::run_command(&arguments, &choice)),
        ),
        Command::Image { command } => match command {
            ImageCommand::Build {
                board,
                board_identifier,
                output,
                format,
                fill,
                flash_size,
                json,
            } => (
                Mode::document(json),
                board::choose("--board", board.as_deref(), board_identifier.as_deref()).and_then(
                    |choice| {
                        image::build(
                            &choice.manifest,
                            choice.board_identifier.as_deref(),
                            &output,
                            format == ImageFormat::Uf2,
                            fill,
                            flash_size.as_deref(),
                            json,
                        )
                    },
                ),
            ),
        },
    }
}

/// Write `text` and return `code`; a closed pipe ends quietly with `code`.
fn emit(destination: &mut impl Write, text: &str, code: u8) -> ExitCode {
    match destination
        .write_all(text.as_bytes())
        .and_then(|()| destination.flush())
    {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => ExitCode::from(1),
        _ => ExitCode::from(code),
    }
}

/// Whether the output of `--json` of the command in `raw` is JSON lines, not one document.
fn json_lines_command(raw: &[OsString]) -> bool {
    let has = |name: &str| raw.iter().any(|argument| argument == name);
    match raw.first() {
        Some(command) if command == "monitor" => true,
        Some(command) if command == "run" => !has("--no-monitor") && !has("--list-targets"),
        _ => false,
    }
}

/// Report an argument error: help and version succeed, anything else exits 1, as JSON when
/// `--json` was given. The JSON message is the bare error, without the usage text.
fn argument_error(error: ArgumentError<'_>, raw: &[OsString]) -> ExitCode {
    if error.is_help() || error.is_version() {
        return emit(&mut io::stdout().lock(), &format!("{error}\n"), 0);
    }
    if raw.iter().any(|argument| argument == "--json") {
        let message = error.to_string().trim_end().to_string();
        let failure = Failure::Input(message);
        // The output of `monitor --json` and of `run --json` is JSON lines: a failure is its
        // last line. `run --no-monitor --json` and `run --list-targets --json` write a document.
        let text = if json_lines_command(raw) {
            json_line(SystemTime::now(), &Record::Error(&failure.objects()))
        } else {
            failure.json()
        };
        emit(&mut io::stdout().lock(), &text, 1)
    } else {
        // Subcommand errors carry the usage of the top-level command, the most specific one.
        let report = error.with_usage(Arguments::USAGE);
        emit(&mut io::stderr().lock(), &format!("error: {report}\n"), 1)
    }
}
