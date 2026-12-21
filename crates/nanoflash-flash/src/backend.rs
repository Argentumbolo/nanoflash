//! What every flashing backend offers: connect, erase, write, verify, read and reset, with
//! progress.

use core::convert::Infallible;
use core::marker::PhantomData;

#[cfg(feature = "avr")]
use nanoflash_avr::{AvrBackend, AvrOptions};
#[doc(inline)]
pub use nanoflash_backend::backend::*;
use nanoflash_backend::error::Error;
#[cfg(feature = "espressif")]
use nanoflash_espressif::{EspressifBackend, EspressifOptions};
use nanoflash_layout::manifest::{Protocol, ResetSequence};
use nanoflash_layout::transport::PortProvider;
#[cfg(feature = "samba")]
use nanoflash_samba::{SambaBackend, SambaOptions};

/// The backends compiled in, chosen by protocol.
#[non_exhaustive]
pub enum Backends<'p, P: PortProvider> {
    /// The Espressif ROM loader.
    #[cfg(feature = "espressif")]
    Espressif(EspressifBackend<'p, P>),
    /// Arduino's SAM-BA bootloaders.
    #[cfg(feature = "samba")]
    Samba(SambaBackend<'p, P>),
    /// The STK500v1, STK500v2 and AVR109 bootloaders of Arduino's AVR boards.
    #[cfg(feature = "avr")]
    Avr(AvrBackend<'p, P>),
    /// No backend: keeps the type parameters used when every backend is left out.
    #[doc(hidden)]
    Unavailable(Infallible, PhantomData<&'p mut P>),
}

impl<'p, P: PortProvider> Backends<'p, P> {
    /// The backend of `protocol` over `port`, which `provider` can reopen; `reset` is the reset
    /// sequence of the board, or `None` to let the backend choose from the port.
    pub fn new(
        protocol: Protocol,
        port: P::Port,
        provider: &'p mut P,
        reset: Option<ResetSequence>,
        options: &BackendOptions,
    ) -> Result<Self, Error> {
        match protocol {
            #[cfg(feature = "espressif")]
            Protocol::Espressif => {
                let options = EspressifOptions {
                    baud_rate: options.baud_rate,
                    no_stub: options.no_stub,
                    ..EspressifOptions::default()
                };
                EspressifBackend::new(port, provider, reset, options).map(Backends::Espressif)
            }
            #[cfg(feature = "samba")]
            Protocol::Samba => {
                let options = SambaOptions {
                    bootloader_devices: options.bootloader_devices.clone(),
                    baud_rate: options.baud_rate,
                };
                SambaBackend::new(port, provider, reset, options).map(Backends::Samba)
            }
            #[cfg(feature = "avr")]
            Protocol::Stk500v1 | Protocol::Stk500v2 | Protocol::Avr109 | Protocol::Jtag2Updi => {
                let options = AvrOptions {
                    baud_rate: options.baud_rate,
                    bootloader_devices: options.bootloader_devices.clone(),
                };
                AvrBackend::new(protocol, port, provider, reset, options).map(Backends::Avr)
            }
            // A protocol whose backend is not compiled in, or that this version does not know.
            protocol => {
                let _ = (port, provider, reset, options);
                Err(Error::ProtocolNotEnabled { protocol })
            }
        }
    }

    /// Resets the board into its bootloader and detects the chip, reporting through `progress`
    /// the settings the backend could not apply.
    pub async fn connect(&mut self, progress: &mut dyn Progress) -> Result<ChipInformation, Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.connect(progress).await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.connect(progress).await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.connect(progress).await,
            Backends::Unavailable(never, _) => {
                let _ = progress;
                match *never {}
            }
        }
    }

    /// Resets the board into its bootloader and detects the chip, without changing the baud
    /// rate: enough to tell the chip.
    pub async fn identify(
        &mut self,
        progress: &mut dyn Progress,
    ) -> Result<ChipInformation, Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.identify(progress).await,
            // SAM-BA changes no baud rate: identifying is connecting.
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.connect(progress).await,
            // The AVR backend keeps the rate its bootloader answered at: identifying is connecting.
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.connect(progress).await,
            Backends::Unavailable(never, _) => {
                let _ = progress;
                match *never {}
            }
        }
    }
}

impl<P: PortProvider> Backend for Backends<'_, P> {
    async fn connect(&mut self) -> Result<ChipInformation, Error> {
        Backends::connect(self, &mut ()).await
    }

    async fn erase(&mut self, region: Region, progress: &mut dyn Progress) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.erase(region, progress).await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.erase(region, progress).await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.erase(region, progress).await,
            Backends::Unavailable(never, _) => {
                let _ = (region, progress);
                match *never {}
            }
        }
    }

    async fn write(
        &mut self,
        segments: &[Segment<'_>],
        progress: &mut dyn Progress,
    ) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.write(segments, progress).await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.write(segments, progress).await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.write(segments, progress).await,
            Backends::Unavailable(never, _) => {
                let _ = (segments, progress);
                match *never {}
            }
        }
    }

    async fn verify(
        &mut self,
        segments: &[Segment<'_>],
        progress: &mut dyn Progress,
    ) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.verify(segments, progress).await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.verify(segments, progress).await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.verify(segments, progress).await,
            Backends::Unavailable(never, _) => {
                let _ = (segments, progress);
                match *never {}
            }
        }
    }

    async fn read(
        &mut self,
        region: Region,
        sink: &mut dyn ReadSink,
        progress: &mut dyn Progress,
    ) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.read(region, sink, progress).await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.read(region, sink, progress).await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.read(region, sink, progress).await,
            Backends::Unavailable(never, _) => {
                let _ = (region, sink, progress);
                match *never {}
            }
        }
    }

    async fn reset_to_application(&mut self) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.reset_to_application().await,
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.reset_to_application().await,
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.reset_to_application().await,
            Backends::Unavailable(never, _) => match *never {},
        }
    }

    fn check_plan(
        &self,
        erase_all: Option<Region>,
        erases: &[Region],
        segments: &[Segment<'_>],
    ) -> Result<(), Error> {
        match self {
            #[cfg(feature = "espressif")]
            Backends::Espressif(backend) => backend.check_plan(erase_all, erases, segments),
            #[cfg(feature = "samba")]
            Backends::Samba(backend) => backend.check_plan(erase_all, erases, segments),
            #[cfg(feature = "avr")]
            Backends::Avr(backend) => backend.check_plan(erase_all, erases, segments),
            Backends::Unavailable(never, _) => {
                let _ = (erase_all, erases, segments);
                match *never {}
            }
        }
    }
}
