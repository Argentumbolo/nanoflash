//! `nanoflash flash` and `nanoflash detect`: talking to a board, or replaying a transcript.

use crate::arguments::{DetectArguments, FlashArguments, MonitorArguments};
use crate::board::BoardChoice;
use crate::monitor::console::TerminalConsole;
use crate::monitor::defmt::DefmtDecoder;
use crate::monitor::end::EndConditions;
use crate::monitor::ports::{MonitorPorts, MonitorTarget};
use crate::monitor::{self, Console, MonitorOptions};
use crate::output::{self, Failure};
use crate::source::{self, FileSource};
use crate::{ProgressFormat, ProtocolArgument};
use nanoflash::Error;
use nanoflash::backend::{
    Backend, BackendOptions, Backends, ChipInformation, Progress, ProgressEvent, Stage,
};
use nanoflash::flash::{
    FlashOptions, FlashReport, Hooks, Warning, detect, flash, protocol_for_identity,
};
use nanoflash::manifest::{Board, Manifest, Protocol, ResetSequence};
use nanoflash::native::{NativePortProvider, NativeSerialPort, PortInformation, list_ports};
use nanoflash::quantity;
use nanoflash::testing::{Transcript, record, replay};
use nanoflash::transport::{
    DeviceFilter, PortProvider, SerialPort, Signals, TransportError, UsbIdentity,
};
use std::fs;
use std::io::Write;
use std::path::Path;

/// The baud rate a serial port is opened at: the one the ROM loader starts at. The backend
/// switches to its own baud rate once connected.
const OPEN_BAUD_RATE: u32 = 115_200;

/// Where the serial session comes from and goes to.
pub struct Connection<'a> {
    /// The port to open, else the only suitable one.
    pub port: Option<&'a str>,
    /// A transcript to replay instead of using a port.
    pub replay: Option<&'a Path>,
    /// A file to write the transcript of the session to.
    pub record: Option<&'a Path>,
    /// The USB identities the ports are looked up by when no port is given.
    pub filters: Vec<DeviceFilter>,
}

/// What to do once a port is open.
pub(crate) trait Operation {
    type Output;

    async fn run<P: PortProvider>(
        self,
        port: P::Port,
        provider: &mut P,
    ) -> Result<Self::Output, Error>;
}

/// Reports progress on standard error.
pub struct Reporter {
    format: ProgressFormat,
    last: Option<(Stage, u64)>,
}

impl Reporter {
    pub fn new(format: ProgressFormat) -> Reporter {
        Reporter { format, last: None }
    }
}

fn stderr_line(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = stderr.write_all(line.as_bytes());
    let _ = stderr.write_all(b"\n");
}

impl Progress for Reporter {
    fn report(&mut self, event: ProgressEvent) {
        match self.format {
            ProgressFormat::Quiet => {}
            ProgressFormat::Json => {
                if let Ok(line) = serde_json::to_string(&event) {
                    stderr_line(&line);
                }
            }
            ProgressFormat::Human => {
                // One line per stage change; erasing, writing and reading also change with the offset.
                let key = match event.stage {
                    Stage::Erasing | Stage::Writing | Stage::Reading => (event.stage, event.offset),
                    _ => (event.stage, 0),
                };
                if self.last == Some(key) {
                    return;
                }
                self.last = Some(key);
                let line = match event.stage {
                    Stage::Connecting => "connecting".to_string(),
                    Stage::Erasing => format!(
                        "erasing {:#x}..{:#x}",
                        event.offset,
                        event.offset.saturating_add(event.total)
                    ),
                    Stage::Writing => format!("writing at {:#x}", event.offset),
                    Stage::Verifying => "verifying".to_string(),
                    Stage::Reading => format!(
                        "reading {:#x}..{:#x}",
                        event.offset,
                        event.offset.saturating_add(event.total)
                    ),
                    Stage::Resetting => "resetting".to_string(),
                    // A stage that this version of the command does not know.
                    _ => "working".to_string(),
                };
                stderr_line(&line);
            }
        }
    }

    fn message(&mut self, text: &str) {
        match self.format {
            ProgressFormat::Quiet => {}
            ProgressFormat::Json => {
                stderr_line(&serde_json::json!({ "stage": "note", "message": text }).to_string());
            }
            ProgressFormat::Human => stderr_line(&format!("note: {text}")),
        }
    }
}

fn input(message: String) -> Failure {
    Failure::Input(message)
}

/// The serial port to use among `ports`: the one asked for, else the only port that matches
/// `filters`, else the only USB port.
fn select_port(
    asked: Option<&str>,
    ports: &[PortInformation],
    filters: &[DeviceFilter],
) -> Result<String, Failure> {
    if let Some(port) = asked {
        return Ok(port.to_string());
    }
    let matching: Vec<&PortInformation> = ports
        .iter()
        .filter(|port| {
            port.identity
                .as_ref()
                .is_some_and(|identity| filters.iter().any(|filter| filter.matches(identity)))
        })
        .collect();
    let candidates = if matching.is_empty() {
        ports
            .iter()
            .filter(|port| port.identity.is_some())
            .collect()
    } else {
        matching
    };
    match candidates.as_slice() {
        [port] => Ok(port.path.clone()),
        [] => Err(input(
            "no serial port found: plug the board in, or pass --port".to_string(),
        )),
        several => {
            let paths: Vec<&str> = several.iter().map(|port| port.path.as_str()).collect();
            Err(input(format!(
                "several serial ports found ({}): pass --port",
                paths.join(", ")
            )))
        }
    }
}

pub(crate) fn choose_port(port: Option<&str>, filters: &[DeviceFilter]) -> Result<String, Failure> {
    if port.is_some() {
        return select_port(port, &[], filters);
    }
    let ports = list_ports().map_err(|error| Failure::Error(error.into()))?;
    select_port(None, &ports, filters)
}

fn transcript_error(path: &Path, error: impl std::fmt::Display) -> Failure {
    input(format!("{}: {error}", path.display()))
}

/// Runs `operation` over a port and its provider, recording the session when asked, and, for a
/// replay, checking that the whole transcript was used.
fn drive<P: PortProvider, O: Operation>(
    operation: O,
    port: P::Port,
    provider: P,
    record_to: Option<&Path>,
    finish: impl Fn(&P) -> Result<(), TransportError>,
) -> Result<O::Output, Failure> {
    let (outcome, session) = match record_to {
        None => {
            let mut provider = provider;
            let outcome = pollster::block_on(operation.run(port, &mut provider));
            (outcome, finish(&provider))
        }
        Some(destination) => {
            let (port, mut provider) = record(port, provider);
            let outcome = pollster::block_on(operation.run(port, &mut provider));
            let written = fs::write(destination, provider.transcript().to_string())
                .map_err(|error| input(format!("cannot write {}: {error}", destination.display())));
            let session = finish(provider.inner());
            // The transcript is written whether the command succeeded or not.
            if let Err(failure) = written {
                return outcome.map_err(Failure::Error).and(Err(failure));
            }
            (outcome, session)
        }
    };
    let value = outcome.map_err(Failure::Error)?;
    session.map_err(|error| Failure::Error(error.into()))?;
    Ok(value)
}

pub(crate) fn connect<O: Operation>(
    connection: &Connection<'_>,
    operation: O,
) -> Result<O::Output, Failure> {
    if let Some(file) = connection.replay {
        let text = fs::read_to_string(file)
            .map_err(|error| input(format!("cannot read {}: {error}", file.display())))?;
        let transcript = Transcript::parse(&text).map_err(|error| transcript_error(file, error))?;
        let (port, provider) = replay(transcript);
        return drive(operation, port, provider, connection.record, |provider| {
            provider.finish()
        });
    }
    let path = choose_port(connection.port, &connection.filters)?;
    let port = NativeSerialPort::open(&path, OPEN_BAUD_RATE)
        .map_err(|error| Failure::Error(error.into()))?;
    drive(
        operation,
        port,
        NativePortProvider,
        connection.record,
        |_| Ok(()),
    )
}

struct FlashOperation {
    manifest: Manifest,
    source: FileSource,
    options: FlashOptions,
    progress: ProgressFormat,
}

impl Operation for FlashOperation {
    type Output = FlashReport;

    async fn run<P: PortProvider>(
        mut self,
        port: P::Port,
        provider: &mut P,
    ) -> Result<FlashReport, Error> {
        flash_with_progress(
            &self.manifest,
            port,
            provider,
            &mut self.source,
            &self.options,
            self.progress,
        )
        .await
    }
}

/// Flashes the board with the progress of `progress` on standard error. `flash` and `run` share
/// it.
pub async fn flash_with_progress<P: PortProvider>(
    manifest: &Manifest,
    port: P::Port,
    provider: &mut P,
    source: &mut FileSource,
    options: &FlashOptions,
    progress: ProgressFormat,
) -> Result<FlashReport, Error> {
    let mut reporter = Reporter::new(progress);
    flash(
        manifest,
        port,
        provider,
        Hooks {
            source,
            verifier: &mut (),
            progress: &mut reporter,
        },
        options,
    )
    .await
}

struct DetectOperation {
    protocol: Option<Protocol>,
    progress: ProgressFormat,
}

impl Operation for DetectOperation {
    type Output = ChipInformation;

    async fn run<P: PortProvider>(
        self,
        port: P::Port,
        provider: &mut P,
    ) -> Result<ChipInformation, Error> {
        let mut reporter = Reporter::new(self.progress);
        detect(port, provider, self.protocol, &mut reporter).await
    }
}

/// The progress format: the one asked for, else none with `--json` and human otherwise.
pub fn progress_format(asked: Option<ProgressFormat>, json: bool) -> ProgressFormat {
    asked.unwrap_or(if json {
        ProgressFormat::Quiet
    } else {
        ProgressFormat::Human
    })
}

/// The USB identities, in the application and in the bootloader, of the boards of `manifest`
/// that `board_identifier` allows: the devices a port is looked up by.
pub fn board_filters(manifest: &Manifest, board_identifier: Option<&str>) -> Vec<DeviceFilter> {
    manifest
        .boards
        .iter()
        .filter(|board| board_identifier.is_none_or(|identifier| board.identifier == identifier))
        .flat_map(|board| {
            board
                .application_devices
                .iter()
                .chain(&board.bootloader_devices)
        })
        .cloned()
        .collect()
}

/// The options of `flash` for the arguments that `flash` and `run` share.
pub fn flash_options(
    board_identifier: Option<&str>,
    erase_all: bool,
    no_verify: bool,
    baud_rate: Option<u32>,
) -> FlashOptions {
    FlashOptions {
        board_identifier: board_identifier.map(String::from),
        erase_all,
        verify: !no_verify,
        backend: BackendOptions {
            baud_rate,
            ..BackendOptions::default()
        },
    }
}

pub fn flash_command(arguments: &FlashArguments, choice: &BoardChoice) -> Result<String, Failure> {
    let board_identifier = choice.board_identifier.as_deref();
    let port = arguments.port.as_deref();
    let replay = arguments.replay.as_deref();
    let record = arguments.reporting.record.as_deref();
    let (progress, json) = (arguments.reporting.progress, arguments.reporting.json);
    let (manifest, source) = source::load_manifest(&choice.manifest)?;
    let volume = arguments.volume.as_deref();
    if crate::volume::is_volume_flash(&manifest, board_identifier, volume) {
        if replay.is_some() || record.is_some() {
            return Err(input(
                "a UF2 drive has no serial session to record or replay".to_string(),
            ));
        }
        return crate::volume::flash_command(crate::volume::VolumeArguments {
            manifest,
            source,
            volume,
            port,
            board_identifier,
            erase_all: arguments.erase_all,
            progress,
            json,
        });
    }
    let usb_device = arguments.usb_device.as_deref();
    crate::usb::refuse_mixed_unless_serial(&manifest, board_identifier, port, usb_device, replay)?;
    if crate::usb::is_usb_flash(&manifest, board_identifier) {
        if port.is_some() {
            return Err(input(
                "a board with the protocol dfu has no serial port: use --usb-device".to_string(),
            ));
        }
        if arguments.baud_rate.is_some() {
            return Err(input(
                "--baud-rate does not apply to a board with the protocol dfu: its device is a USB device"
                    .to_string(),
            ));
        }
        crate::usb::check_replay(replay, true)?;
        return crate::usb::flash_command(crate::usb::UsbFlashArguments {
            manifest,
            source,
            usb_device,
            board_identifier,
            erase_all: arguments.erase_all,
            no_verify: arguments.no_verify,
            progress,
            json,
            record,
            replay,
        });
    }
    if usb_device.is_some() {
        return Err(input(
            "--usb-device is for a board with the protocol dfu".to_string(),
        ));
    }
    crate::usb::check_replay(replay, false)?;
    let filters = board_filters(&manifest, board_identifier);
    let connection = Connection {
        port,
        replay,
        record,
        filters,
    };
    let report = connect(
        &connection,
        FlashOperation {
            manifest,
            source,
            options: flash_options(
                board_identifier,
                arguments.erase_all,
                arguments.no_verify,
                arguments.baud_rate,
            ),
            progress: progress_format(progress, json),
        },
    )?;
    Ok(flash_output(&report, json))
}

/// What `flash` prints for a report: the JSON document, or the sentences after the warnings on
/// standard error. `run --no-monitor` prints the same.
pub fn flash_output(report: &FlashReport, json: bool) -> String {
    if json {
        return output::flash_json(report);
    }
    output::print_warnings(&report.warnings);
    flash_text(report)
}

/// The sentences `flash` prints for a report.
pub fn flash_text(report: &FlashReport) -> String {
    if report.chip.protocol == Protocol::Uf2 {
        return crate::volume::report_text(report);
    }
    summary_text(&FlashSummary::from(report))
}

/// The members of a flash report that the sentences of `flash` use. `run --remote` reads them
/// from the JSON record of the server, which has no `FlashReport`.
pub struct FlashSummary {
    /// The identifier of the board.
    pub board: String,
    /// The chip.
    pub chip: String,
    /// The size of the flash, when the backend could read it.
    pub flash_size: Option<u64>,
    /// Whether the chip only accepts the commands of the secure download mode.
    pub secure_download_mode: bool,
    /// Whether the device cannot send its flash back, so that nothing could be checked.
    pub cannot_read_back: bool,
    /// Whether what was written was checked.
    pub verified: bool,
    /// The images written: the offset, the label and the size of each.
    pub images: Vec<(u64, String, u64)>,
}

impl From<&FlashReport> for FlashSummary {
    fn from(report: &FlashReport) -> Self {
        FlashSummary {
            board: report.board.clone(),
            chip: report.chip.chip.clone(),
            flash_size: report.chip.flash_size,
            secure_download_mode: report.chip.secure_download_mode,
            cannot_read_back: report.warnings.contains(&Warning::NotVerifiedDfu),
            verified: report.verified,
            images: report
                .images
                .iter()
                .map(|image| (image.offset, image.label.clone(), image.size))
                .collect(),
        }
    }
}

/// The sentences `flash` prints for a summary of a report.
pub fn summary_text(summary: &FlashSummary) -> String {
    let size = summary
        .flash_size
        .map_or_else(|| "unknown flash size".to_string(), quantity::format);
    let mut text = format!("flashed {} ({}, {size})\n", summary.board, summary.chip);
    for (offset, label, size) in &summary.images {
        text.push_str(&format!(
            "  {offset:#x}  {label}  {}\n",
            quantity::format(*size)
        ));
    }
    text.push_str(if summary.verified {
        "verified\n"
    } else if summary.secure_download_mode {
        "not verified (secure download mode)\n"
    } else if summary.cannot_read_back {
        "not verified (the device cannot send its flash back)\n"
    } else {
        "not verified (--no-verify)\n"
    });
    text
}

pub fn detect_command(arguments: &DetectArguments) -> Result<String, Failure> {
    let replay = arguments.replay.as_deref();
    let json = arguments.reporting.json;
    // A replay of a USB transcript is a DFU session, whatever the protocol says.
    let usb_replay = replay.and_then(crate::usb::replay_is_usb) == Some(true);
    let usb = arguments.usb_device.is_some()
        || arguments.protocol == Some(ProtocolArgument::Dfu)
        || (usb_replay && arguments.protocol.is_none());
    if !usb && usb_replay {
        return Err(input(format!(
            "{} is a USB transcript: use it with --protocol dfu",
            replay.map_or_else(String::new, |path| path.display().to_string())
        )));
    }
    if usb {
        crate::usb::check_replay(replay, true)?;
        let chip = crate::usb::detect_chip(arguments)?;
        return Ok(detect_output(&chip, json));
    }
    if arguments.port.is_none() && replay.is_none() {
        return Err(input(
            "detect needs --port (or --usb-device for a device of the protocol dfu)".to_string(),
        ));
    }
    let connection = Connection {
        port: arguments.port.as_deref(),
        replay,
        record: arguments.reporting.record.as_deref(),
        filters: Vec::new(),
    };
    let chip = connect(
        &connection,
        DetectOperation {
            protocol: arguments.protocol.map(|protocol| match protocol {
                ProtocolArgument::Espressif => Protocol::Espressif,
                ProtocolArgument::Samba => Protocol::Samba,
                ProtocolArgument::Stk500v1 => Protocol::Stk500v1,
                ProtocolArgument::Stk500v2 => Protocol::Stk500v2,
                ProtocolArgument::Avr109 => Protocol::Avr109,
                ProtocolArgument::Jtag2Updi => Protocol::Jtag2Updi,
                ProtocolArgument::Dfu => Protocol::Dfu,
            }),
            progress: progress_format(arguments.reporting.progress, json),
        },
    )?;
    Ok(detect_output(&chip, json))
}

/// The text or the JSON document that `detect` prints for a chip.
fn detect_output(chip: &ChipInformation, json: bool) -> String {
    if json {
        return output::detect_json(chip);
    }
    let flash = chip
        .flash_size
        .map_or_else(|| "unknown".to_string(), quantity::format);
    let usb = chip.usb.as_ref().map_or_else(
        || "none".to_string(),
        |usb| format!("{:04x}:{:04x}", usb.vendor, usb.product),
    );
    let writable_from = chip
        .writable_from
        .map_or_else(String::new, |offset| format!("writable from {offset:#x}\n"));
    let writable_to = chip
        .writable_to
        .map_or_else(String::new, |offset| format!("writable to {offset:#x}\n"));
    let writable = format!("{writable_from}{writable_to}");
    // DFU has no secure download mode: the line would say nothing.
    let secure = if chip.protocol == Protocol::Dfu {
        String::new()
    } else {
        format!(
            "secure download mode {}\n",
            if chip.secure_download_mode {
                "yes"
            } else {
                "no"
            }
        )
    };
    format!(
        "protocol {}\nchip {}\nflash {flash}\n{writable}usb {usb}\n{secure}",
        chip.protocol, chip.chip
    )
}

/// The state of DTR and RTS after the monitor opens a port.
///
/// An Espressif chip behind a UART bridge resets or enters its bootloader through DTR and RTS,
/// so both stay cleared for a board of the Espressif protocol and, without a board, for a port
/// that the built-in table maps to Espressif or to nothing (a UART bridge may drive an ESP32).
/// Arduino sketches wait for DTR before they print: it is set for every other board.
pub fn monitor_signals(board: Option<&Board>, identity: Option<&UsbIdentity>) -> Signals {
    let espressif = match board {
        Some(board) => {
            board.protocol == Protocol::Espressif
                || matches!(
                    board.reset,
                    Some(ResetSequence::EspressifClassic | ResetSequence::EspressifUsbSerialJtag)
                )
        }
        None => identity.is_none_or(|identity| {
            matches!(
                protocol_for_identity(identity),
                Some(Protocol::Espressif) | None
            )
        }),
    };
    Signals {
        dtr: !espressif,
        rts: false,
    }
}

/// The port the monitor follows: a device of the board in its application, else the device of
/// the port that is open, else its path.
pub fn monitor_target(
    application_devices: &[DeviceFilter],
    identity: Option<&UsbIdentity>,
    path: Option<&str>,
) -> MonitorTarget {
    if !application_devices.is_empty() {
        MonitorTarget::Devices(application_devices.to_vec())
    } else if let Some(identity) = identity {
        MonitorTarget::Devices(vec![DeviceFilter::exact(identity)])
    } else {
        // A real port always has a path. A replayed one has none, and the replay opens any port
        // again. The target is never an empty list of devices, which matches nothing.
        MonitorTarget::Path(path.unwrap_or("replay").to_string())
    }
}

/// What to do once the monitor has a port.
#[allow(async_fn_in_trait)]
pub trait MonitorOperation {
    type Output;

    /// `port` is the port that is open, `path` its path when it is a real port. `provider`
    /// opens it again.
    async fn run<P: MonitorPorts>(
        self,
        port: P::Port,
        path: Option<String>,
        provider: &mut P,
    ) -> Result<Self::Output, Failure>;
}

/// Like [`connect`], for the monitor: the operation also gets the path of the port, and the
/// session is not recorded.
pub fn connect_monitor<O: MonitorOperation>(
    connection: &Connection<'_>,
    operation: O,
) -> Result<O::Output, Failure> {
    if let Some(file) = connection.replay {
        let text = fs::read_to_string(file)
            .map_err(|error| input(format!("cannot read {}: {error}", file.display())))?;
        let transcript = Transcript::parse(&text).map_err(|error| transcript_error(file, error))?;
        let (port, mut provider) = replay(transcript);
        let outcome = pollster::block_on(operation.run(port, None, &mut provider));
        let session = provider.finish();
        let value = outcome?;
        session.map_err(|error| Failure::Error(error.into()))?;
        return Ok(value);
    }
    let path = choose_port(connection.port, &connection.filters)?;
    let port = NativeSerialPort::open(&path, OPEN_BAUD_RATE)
        .map_err(|error| Failure::Error(error.into()))?;
    pollster::block_on(operation.run(port, Some(path), &mut NativePortProvider))
}

/// Whether the board restarts into its bootloader when a port opens at 1200 baud.
fn touches_at_1200_baud(board: &Board) -> bool {
    matches!(
        board.reset,
        Some(ResetSequence::Touch1200 | ResetSequence::Uf2Touch1200)
    )
}

/// Refuses the baud rate 1200 for the monitor of a board that restarts into its bootloader when
/// a port opens at that rate.
pub fn refuse_touch_rate(boards: &[Board], baud_rate: u32) -> Result<(), Failure> {
    if baud_rate == 1200 && boards.iter().any(touches_at_1200_baud) {
        return Err(input(
            "1200 baud asks the sketch to restart into its bootloader: choose another rate"
                .to_string(),
        ));
    }
    Ok(())
}

/// The monitor over an open port.
struct MonitorRun {
    /// The board of the monitor, when the manifest names one.
    board: Option<Board>,
    /// The USB identities of the application of every board that may be the device.
    application_devices: Vec<DeviceFilter>,
    /// The USB identities of the bootloader of every board that may be the device.
    bootloader_devices: Vec<DeviceFilter>,
    baud_rate: u32,
    raw: bool,
    reset: bool,
    /// Decodes the defmt frames of the output, if the user gave an ELF file.
    defmt: Option<DefmtDecoder>,
    json: bool,
    progress: ProgressFormat,
    /// The texts and the time limit that end the run.
    end: EndConditions,
}

impl MonitorRun {
    /// Resets the board into its application through its bootloader.
    async fn reset_to_application<P: MonitorPorts>(
        &self,
        port: P::Port,
        identity: Option<&UsbIdentity>,
        provider: &mut P,
    ) -> Result<(), Failure> {
        let protocol = self
            .board
            .as_ref()
            .map(|board| board.protocol)
            .or_else(|| identity.and_then(protocol_for_identity))
            .ok_or_else(|| input("--reset needs the protocol of the board: pass --board".into()))?;
        let reset = self.board.as_ref().and_then(|board| board.reset.clone());
        let options = BackendOptions {
            bootloader_devices: self.bootloader_devices.clone(),
            ..BackendOptions::default()
        };
        let mut backend =
            Backends::new(protocol, port, provider, reset, &options).map_err(Failure::Error)?;
        let mut reporter = Reporter::new(self.progress);
        backend
            .identify(&mut reporter)
            .await
            .map_err(|error| Failure::Error(error.during(|| "connecting".into())))?;
        backend.reset_to_application().await.map_err(Failure::Error)
    }
}

impl MonitorOperation for MonitorRun {
    type Output = ();

    async fn run<P: MonitorPorts>(
        self,
        mut port: P::Port,
        path: Option<String>,
        provider: &mut P,
    ) -> Result<(), Failure> {
        let identity = port.identity();
        let signals = monitor_signals(self.board.as_ref(), identity.as_ref());
        let target = monitor_target(
            &self.application_devices,
            identity.as_ref(),
            path.as_deref(),
        );
        let open = if self.reset {
            self.reset_to_application(port, identity.as_ref(), provider)
                .await?;
            None
        } else {
            if self.baud_rate != OPEN_BAUD_RATE {
                port.set_baud_rate(self.baud_rate)
                    .await
                    .map_err(|error| Failure::Error(error.into()))?;
            }
            Some(port)
        };
        // The terminal changes only now: the progress of the reset is written on a normal one.
        let mut console = TerminalConsole::new(self.raw)?;
        if !self.json {
            let name = path.unwrap_or_else(|| target.to_string());
            console.note(&format!(
                "monitoring {name} at {} baud; Ctrl-C quits",
                self.baud_rate
            ));
        }
        let options = MonitorOptions {
            baud_rate: self.baud_rate,
            json: self.json,
            raw: self.raw,
            signals,
            reconnect_timeout: monitor::RECONNECT_TIMEOUT,
            end: self.end,
        };
        monitor::monitor(provider, open, &target, &options, &mut console, self.defmt)
            .await
            .map_err(Failure::Error)?
            .check()
    }
}

/// The decoder of the defmt frames of the ELF file `path`. A file without a defmt table is an
/// error: the user asked for decoding.
fn defmt_decoder(path: &Path) -> Result<DefmtDecoder, Failure> {
    let elf = fs::read(path)
        .map_err(|error| input(format!("cannot read {}: {error}", path.display())))?;
    DefmtDecoder::new(&elf)
        .map_err(|error| input(format!("{}: {error}", path.display())))?
        .ok_or_else(|| {
            input(format!(
                "{} has no defmt table: it is not the ELF file of a firmware built with defmt",
                path.display()
            ))
        })
}

/// `nanoflash monitor`: shows what a board writes to its serial port until the user quits or an
/// end condition ends the run.
pub fn monitor_command(
    arguments: &MonitorArguments,
    choice: Option<&BoardChoice>,
) -> Result<String, Failure> {
    let end = EndConditions::from_arguments(arguments.end())?;
    let board_identifier = choice.and_then(|choice| choice.board_identifier.as_deref());
    let manifest = match choice {
        Some(choice) => Some(source::load_manifest(&choice.manifest)?.0),
        None => None,
    };
    let boards: Vec<Board> = manifest
        .map(|manifest| manifest.boards)
        .unwrap_or_default()
        .into_iter()
        .filter(|board| board_identifier.is_none_or(|identifier| board.identifier == identifier))
        .collect();
    if let Some(identifier) = board_identifier
        && boards.is_empty()
    {
        return Err(input(format!(
            "the manifest has no board \"{identifier}\": check --board-identifier"
        )));
    }
    refuse_touch_rate(&boards, arguments.baud_rate)?;
    let defmt = match arguments.elf.as_deref() {
        Some(path) => Some(defmt_decoder(path)?),
        None => None,
    };
    let application_devices: Vec<DeviceFilter> = boards
        .iter()
        .flat_map(|board| board.application_devices.iter())
        .cloned()
        .collect();
    let bootloader_devices = boards
        .iter()
        .flat_map(|board| board.bootloader_devices.iter())
        .cloned()
        .collect();
    let connection = Connection {
        port: arguments.port.as_deref(),
        replay: arguments.replay.as_deref(),
        record: None,
        filters: application_devices.clone(),
    };
    // One board is the board of the monitor; several share the search for the port.
    let board = match <[Board; 1]>::try_from(boards) {
        Ok([board]) => Some(board),
        Err(_) => None,
    };
    connect_monitor(
        &connection,
        MonitorRun {
            board,
            application_devices,
            bootloader_devices,
            baud_rate: arguments.baud_rate,
            raw: arguments.raw,
            reset: arguments.reset,
            defmt,
            json: arguments.json,
            progress: progress_format(arguments.progress, arguments.json),
            end,
        },
    )?;
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(path: &str, usb: Option<(u16, u16)>) -> PortInformation {
        PortInformation {
            path: path.to_string(),
            identity: usb.map(|(vendor, product)| UsbIdentity {
                vendor,
                product,
                serial_number: None,
            }),
            product: None,
        }
    }

    fn espressif() -> Vec<DeviceFilter> {
        vec![DeviceFilter {
            vendor: 0x303a,
            product: Some(0x1001),
            serial_number: None,
        }]
    }

    fn message(result: Result<String, Failure>) -> String {
        match result {
            Err(Failure::Input(message)) => message,
            other => panic!("expected an input failure, got {other:?}"),
        }
    }

    fn board(protocol: &str, reset: Option<&str>) -> Board {
        let reset = reset.map_or_else(String::new, |reset| format!("reset = \"{reset}\"\n"));
        let text = format!(
            "[[board]]\nidentifier = \"b\"\nprotocol = \"{protocol}\"\nchip = \"c\"\n{reset}"
        );
        Manifest::parse(&text).unwrap().boards.remove(0)
    }

    fn identity(vendor: u16, product: u16) -> UsbIdentity {
        UsbIdentity {
            vendor,
            product,
            serial_number: None,
        }
    }

    fn lines(dtr: bool, rts: bool) -> Signals {
        Signals { dtr, rts }
    }

    #[test]
    fn the_monitor_target_is_never_an_empty_list_of_devices() {
        let devices = espressif();
        let arduino = identity(0x2341, 0x805a);
        assert_eq!(
            monitor_target(&devices, Some(&arduino), Some("/dev/ttyACM0")),
            MonitorTarget::Devices(devices.clone())
        );
        assert_eq!(
            monitor_target(&[], Some(&arduino), Some("/dev/ttyACM0")),
            MonitorTarget::Devices(vec![DeviceFilter::exact(&arduino)])
        );
        assert_eq!(
            monitor_target(&[], None, Some("/dev/ttyAMA0")),
            MonitorTarget::Path("/dev/ttyAMA0".to_string())
        );
        assert_eq!(
            monitor_target(&[], None, None),
            MonitorTarget::Path("replay".to_string())
        );
    }

    #[test]
    fn signals_follow_the_board() {
        let classic = board("espressif", Some("espressif-classic"));
        assert_eq!(monitor_signals(Some(&classic), None), lines(false, false));
        // The protocol decides, whatever the reset sequence is, or if there is none.
        let bare = board("espressif", None);
        assert_eq!(monitor_signals(Some(&bare), None), lines(false, false));
        let touch = board("samba", Some("touch-1200"));
        assert_eq!(monitor_signals(Some(&touch), None), lines(true, false));
        // Without a board, the identity of the port decides.
        let espressif = identity(0x303a, 0x1001);
        assert_eq!(monitor_signals(None, Some(&espressif)), lines(false, false));
        let arduino = identity(0x2341, 0x805a);
        assert_eq!(monitor_signals(None, Some(&arduino)), lines(true, false));
        let bridge = identity(0x10c4, 0xea60);
        assert_eq!(monitor_signals(None, Some(&bridge)), lines(false, false));
        assert_eq!(monitor_signals(None, None), lines(false, false));
    }

    #[test]
    fn an_explicit_port_wins() {
        let ports = [port("/dev/a", Some((0x303a, 0x1001)))];
        assert_eq!(
            select_port(Some("/dev/z"), &ports, &espressif()).unwrap(),
            "/dev/z"
        );
    }

    #[test]
    fn the_one_matching_port_is_chosen() {
        let ports = [
            port("/dev/a", Some((0x1234, 0x0001))),
            port("/dev/b", Some((0x303a, 0x1001))),
            port("/dev/c", None),
        ];
        assert_eq!(select_port(None, &ports, &espressif()).unwrap(), "/dev/b");
    }

    #[test]
    fn several_matching_ports_are_listed() {
        let ports = [
            port("/dev/a", Some((0x303a, 0x1001))),
            port("/dev/b", Some((0x303a, 0x1001))),
        ];
        let message = message(select_port(None, &ports, &espressif()));
        assert_eq!(
            message,
            "several serial ports found (/dev/a, /dev/b): pass --port"
        );
    }

    #[test]
    fn no_port_asks_to_plug_the_board_in() {
        let ports = [port("/dev/ttyS0", None)];
        let message = message(select_port(None, &ports, &espressif()));
        assert_eq!(
            message,
            "no serial port found: plug the board in, or pass --port"
        );
    }

    #[test]
    fn every_usb_port_is_the_fallback_when_no_device_matches() {
        let ports = [
            port("/dev/ttyS0", None),
            port("/dev/a", Some((0x1234, 0x0001))),
        ];
        assert_eq!(select_port(None, &ports, &espressif()).unwrap(), "/dev/a");
        let ports = [
            port("/dev/a", Some((0x1234, 0x0001))),
            port("/dev/b", Some((0x1234, 0x0002))),
        ];
        let message = message(select_port(None, &ports, &[]));
        assert!(message.contains("/dev/a, /dev/b"), "{message}");
    }
}
