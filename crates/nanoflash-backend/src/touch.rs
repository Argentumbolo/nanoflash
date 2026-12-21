//! The 1200-baud touch shared by the bootloaders reached over the USB port of a sketch (SAM-BA
//! and AVR109): opening the port at 1200 baud with DTR cleared asks the sketch to restart into
//! its bootloader, which shows another USB identity; the backend then waits for that device.
//! The Nano Every's JTAG2UPDI bridge instead stays on the selected port.

use alloc::string::ToString;
use alloc::vec::Vec;

use crate::error::Error;
use nanoflash_layout::manifest::{Protocol, ResetSequence, ResetStep};
use nanoflash_layout::transport::{
    DeviceFilter, Duration, PortProvider, SerialPort, Signals, TransportError, UsbIdentity,
};

/// The USB vendor identifier of Arduino.
const ARDUINO_VENDOR: u16 = 0x2341;
/// The USB vendor identifier of Arduino SRL (arduino.org), whose Leonardo and Micro run Caterina.
const ARDUINO_SRL_VENDOR: u16 = 0x2A03;
/// The USB vendor identifier of SparkFun.
const SPARKFUN_VENDOR: u16 = 0x1B4F;
/// The products of SparkFun's Caterina boards, as (sketch, bootloader): the Pro Micro at 5 V and
/// 16 MHz, then at 3.3 V and 8 MHz. They do not follow Arduino's bit 15.
const SPARKFUN_PRODUCTS: [(u16, u16); 2] = [(0x9206, 0x9205), (0x9204, 0x9203)];
/// Arduino's product identifiers set this bit while a sketch runs, and clear it in the
/// bootloader (`805a` for the Nano 33 BLE's sketch, `005a` for its bootloader).
const SKETCH_PRODUCT_BIT: u16 = 0x8000;
/// The baud rate the sketch reads as a request to start the bootloader.
const TOUCH_BAUD_RATE: u32 = 1200;
/// How long a SAM-BA bootloader's USB device may take to appear after the touch: it stays until
/// it is flashed.
const SAMBA_REOPEN_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the bootloader of `protocol` may take to appear after the touch.
///
/// Caterina's (AVR109) enumerates a second or two after the touch and goes back to the sketch 8 s
/// after it started, so a longer wait would only find it gone: the provider chooses (see
/// [`PortProvider::caterina_reopen_timeout`]).
pub fn reopen_timeout<P: PortProvider>(provider: &P, protocol: Protocol) -> Duration {
    match protocol {
        Protocol::Avr109 => provider.caterina_reopen_timeout(),
        _ => SAMBA_REOPEN_TIMEOUT,
    }
}

/// The vendors whose products clear bit 15 in the bootloader, for `protocol`: SAM-BA keeps to
/// Arduino's, AVR109 adds Arduino SRL's.
fn arduino_vendor(vendor: u16, protocol: Protocol) -> bool {
    vendor == ARDUINO_VENDOR || (protocol == Protocol::Avr109 && vendor == ARDUINO_SRL_VENDOR)
}

/// The product of the bootloader of the sketch `identity` by the built-in rules, when they know
/// it.
fn built_in_bootloader(identity: &UsbIdentity, protocol: Protocol) -> Option<u16> {
    if arduino_vendor(identity.vendor, protocol) {
        return Some(identity.product & !SKETCH_PRODUCT_BIT);
    }
    if protocol == Protocol::Avr109 && identity.vendor == SPARKFUN_VENDOR {
        return SPARKFUN_PRODUCTS
            .iter()
            .find(|(sketch, _)| *sketch == identity.product)
            .map(|&(_, bootloader)| bootloader);
    }
    None
}

/// The filter of the bootloader device to wait for after touching the sketch of `identity`: a
/// listed filter of its vendor and of the bootloader product the built-in rules of `protocol`
/// give (else its product with bit 15 cleared), else the first listed filter, else the built-in
/// rules.
pub fn bootloader_filter(
    identity: &UsbIdentity,
    devices: &[DeviceFilter],
    protocol: Protocol,
) -> Result<DeviceFilter, Error> {
    let product =
        built_in_bootloader(identity, protocol).unwrap_or(identity.product & !SKETCH_PRODUCT_BIT);
    let same_product = devices
        .iter()
        .find(|filter| filter.vendor == identity.vendor && filter.product == Some(product));
    if let Some(filter) = same_product.or(devices.first()) {
        return Ok(filter.clone());
    }
    match built_in_bootloader(identity, protocol) {
        Some(product) => Ok(DeviceFilter {
            vendor: identity.vendor,
            product: Some(product),
            serial_number: None,
        }),
        None => Err(Error::UnknownBootloaderDevice {
            identity: identity.clone(),
        }),
    }
}

/// Whether the port of `identity` is the bootloader's already: `none` reset, no USB identity (an
/// emulator), a listed bootloader identity with a product (a vendor alone also matches the
/// sketch), an Arduino product without bit 15, or, for AVR109, a SparkFun bootloader product.
/// JTAG2UPDI is the exception: its bridge keeps the USB identity of the sketch, so only the reset
/// `none` tells.
pub fn in_bootloader(
    identity: Option<&UsbIdentity>,
    reset: &ResetSequence,
    devices: &[DeviceFilter],
    protocol: Protocol,
) -> bool {
    if protocol == Protocol::Jtag2Updi {
        return *reset == ResetSequence::None;
    }
    let Some(identity) = identity else {
        return true;
    };
    *reset == ResetSequence::None
        || devices
            .iter()
            .any(|filter| filter.product.is_some() && filter.matches(identity))
        || (arduino_vendor(identity.vendor, protocol) && identity.product & SKETCH_PRODUCT_BIT == 0)
        || (protocol == Protocol::Avr109
            && identity.vendor == SPARKFUN_VENDOR
            && SPARKFUN_PRODUCTS
                .iter()
                .any(|&(_, bootloader)| bootloader == identity.product))
}

/// Touches the sketch on `port` and opens the bootloader's port at `baud_rate` in its place,
/// unless [`in_bootloader`] holds. JTAG2UPDI keeps the selected port for every reset sequence;
/// its caller sets the programming baud rate. For a bootloader that changes ports, the port
/// stays in place on an error before the touch and is `None` if the new port did not appear.
pub async fn enter_bootloader<P: PortProvider>(
    port: &mut Option<P::Port>,
    provider: &mut P,
    reset: &ResetSequence,
    devices: &[DeviceFilter],
    protocol: Protocol,
    baud_rate: u32,
) -> Result<(), Error> {
    let Some(current) = port.as_mut() else {
        return Err(Error::from(TransportError::Disconnected));
    };
    if protocol == Protocol::Jtag2Updi {
        // A vendor/product search could select another Nano Every. Web Serial also needs
        // the original object to close and reopen it when the baud rate changes.
        return touch(current, reset, protocol).await;
    }
    let Some(identity) = current.identity() else {
        return Ok(());
    };
    if in_bootloader(Some(&identity), reset, devices, protocol) {
        return Ok(());
    }
    let filter = bootloader_filter(&identity, devices, protocol)?;
    match touch(current, reset, protocol).await {
        // The sketch already left for the bootloader.
        Ok(())
        | Err(Error::Transport {
            error: TransportError::Disconnected,
            ..
        }) => {}
        Err(error) => return Err(error),
    }
    // The port must be closed before the bootloader's device can be opened.
    drop(port.take());
    match provider
        .open(&filter, baud_rate, reopen_timeout(provider, protocol))
        .await
    {
        Ok(opened) => {
            *port = Some(opened);
            Ok(())
        }
        Err(TransportError::NotFound { .. }) => Err(Error::NoBootloader {
            waited_for: Some(filter.to_string()),
            reset: Some(reset.name()),
            protocol,
            rates: Vec::new(),
        }),
        Err(error) => Err(error.into()),
    }
}

/// How long a UF2 drive may take to appear after the touch. The bootloader of a UF2 board stays
/// until the user flashes it or resets the board, so the wait only has to cover its start.
pub const VOLUME_TIMEOUT_AFTER_TOUCH: Duration = Duration::from_secs(10);

/// Asks the sketch on `port` to restart into its UF2 bootloader (`uf2-touch-1200`): the same
/// touch as for SAM-BA, 1200 baud with DTR cleared.
///
/// The sketch may leave at once, and the host then reports the device that left with an error:
/// that is no failure. The caller closes the port and waits for the drive of the bootloader; no
/// serial port of the bootloader is opened, because a UF2 bootloader is a drive.
pub async fn touch_for_volume<S: SerialPort>(port: &mut S) -> Result<(), Error> {
    match touch(port, &ResetSequence::Touch1200, Protocol::Uf2).await {
        Err(Error::Transport {
            error: TransportError::Disconnected,
            ..
        }) => Ok(()),
        other => other,
    }
}

/// Asks the sketch to start the bootloader: 1200 baud with DTR cleared, or the custom steps.
async fn touch<S: SerialPort>(
    port: &mut S,
    reset: &ResetSequence,
    protocol: Protocol,
) -> Result<(), Error> {
    match reset {
        ResetSequence::Touch1200 => {
            port.set_baud_rate(TOUCH_BAUD_RATE).await?;
            // Some sketches restart as soon as they see the new rate, before DTR is cleared.
            // The host then reports the device that left with an error that is not always a
            // disconnection (`EPROTO` or `ESHUTDOWN` from the Linux USB serial driver). The wait
            // for the bootloader's device that follows tells whether the touch worked.
            let signals = port
                .set_signals(Signals {
                    dtr: false,
                    rts: false,
                })
                .await;
            if protocol == Protocol::Jtag2Updi {
                signals?;
            }
        }
        ResetSequence::Custom(steps) => run_steps(port, steps).await?,
        // The board sits in its bootloader already.
        ResetSequence::None => {}
        // `Uf2Touch1200`, `EspressifClassic` and `EspressifUsbSerialJtag` are refused by the
        // backends' constructors. A sequence that this match does not know yet is refused too.
        sequence => {
            return Err(Error::UnsupportedReset {
                protocol,
                reset: sequence.to_string(),
            });
        }
    }
    Ok(())
}

/// Runs the steps of a custom reset: each sets DTR and RTS, then waits.
pub async fn run_steps<S: SerialPort>(port: &mut S, steps: &[ResetStep]) -> Result<(), Error> {
    for step in steps {
        port.set_signals(Signals {
            dtr: step.dtr,
            rts: step.rts,
        })
        .await?;
        if !step.wait.is_zero() {
            port.sleep(step.wait).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(vendor: u16, product: u16) -> UsbIdentity {
        UsbIdentity {
            vendor,
            product,
            serial_number: None,
        }
    }

    fn filter(vendor: u16, product: u16) -> DeviceFilter {
        DeviceFilter {
            vendor,
            product: Some(product),
            serial_number: None,
        }
    }

    #[test]
    fn bootloader_filters() {
        for (sketch, bootloader) in [
            ((0x2341, 0x8036), (0x2341, 0x0036)),
            ((0x2a03, 0x8037), (0x2a03, 0x0037)),
            ((0x1b4f, 0x9206), (0x1b4f, 0x9205)),
            ((0x1b4f, 0x9204), (0x1b4f, 0x9203)),
        ] {
            assert_eq!(
                bootloader_filter(&usb(sketch.0, sketch.1), &[], Protocol::Avr109),
                Ok(filter(bootloader.0, bootloader.1)),
                "{sketch:x?}"
            );
        }
        let listed = [filter(0x2341, 0x005a)];
        assert_eq!(
            bootloader_filter(&usb(0x1209, 0x0001), &listed, Protocol::Avr109),
            Ok(filter(0x2341, 0x005a))
        );
        // A listed filter of the sketch's vendor and product wins over the first one.
        let two = [filter(0x2341, 0x005a), filter(0x2341, 0x0036)];
        assert_eq!(
            bootloader_filter(&usb(0x2341, 0x8036), &two, Protocol::Avr109),
            Ok(filter(0x2341, 0x0036))
        );
        // SparkFun's products do not follow bit 15: the built-in pair finds the listed one.
        let sparkfun = [filter(0x1b4f, 0x9205), filter(0x1b4f, 0x9203)];
        assert_eq!(
            bootloader_filter(&usb(0x1b4f, 0x9204), &sparkfun, Protocol::Avr109),
            Ok(filter(0x1b4f, 0x9203))
        );
        assert_eq!(
            bootloader_filter(&usb(0x1209, 0x0001), &[], Protocol::Avr109),
            Err(Error::UnknownBootloaderDevice {
                identity: usb(0x1209, 0x0001)
            })
        );
        // SAM-BA keeps its rule: Arduino's vendor only.
        assert_eq!(
            bootloader_filter(&usb(0x2341, 0x805a), &[], Protocol::Samba),
            Ok(filter(0x2341, 0x005a))
        );
        for (vendor, product) in [(0x2a03, 0x8037), (0x1b4f, 0x9206)] {
            assert_eq!(
                bootloader_filter(&usb(vendor, product), &[], Protocol::Samba),
                Err(Error::UnknownBootloaderDevice {
                    identity: usb(vendor, product)
                })
            );
        }
    }

    /// A sketch that restarts when it sees 1200 baud: clearing DTR afterwards fails.
    struct LeavesAtTouchRate {
        baud_rate: u32,
    }

    impl SerialPort for LeavesAtTouchRate {
        async fn read(
            &mut self,
            _buffer: &mut [u8],
            _timeout: Duration,
        ) -> Result<usize, TransportError> {
            Err(TransportError::Disconnected)
        }

        async fn write(&mut self, _data: &[u8]) -> Result<(), TransportError> {
            Err(TransportError::Disconnected)
        }

        async fn set_baud_rate(&mut self, baud_rate: u32) -> Result<(), TransportError> {
            self.baud_rate = baud_rate;
            Ok(())
        }

        async fn set_signals(&mut self, _signals: Signals) -> Result<(), TransportError> {
            if self.baud_rate == TOUCH_BAUD_RATE {
                Err(TransportError::Io {
                    message: "Protocol error".into(),
                })
            } else {
                Ok(())
            }
        }

        async fn sleep(&mut self, _duration: Duration) {}

        fn identity(&self) -> Option<UsbIdentity> {
            Some(usb(0x1209, 0x0001))
        }
    }

    #[test]
    fn a_sketch_that_leaves_at_the_touch_rate_is_touched() {
        let mut port = LeavesAtTouchRate { baud_rate: 115_200 };
        assert_eq!(
            pollster::block_on(touch(&mut port, &ResetSequence::Touch1200, Protocol::Samba)),
            Ok(())
        );
        assert_eq!(port.baud_rate, TOUCH_BAUD_RATE);
    }

    #[test]
    fn a_touch_for_a_drive_clears_dtr_at_the_touch_rate() {
        let mut port = LeavesAtTouchRate { baud_rate: 115_200 };
        assert_eq!(pollster::block_on(touch_for_volume(&mut port)), Ok(()));
        assert_eq!(port.baud_rate, TOUCH_BAUD_RATE);
    }

    #[test]
    fn bootloader_identities_need_no_touch() {
        let touch = ResetSequence::Touch1200;
        for identity in [
            usb(0x2341, 0x0036),
            usb(0x2a03, 0x0036),
            usb(0x1b4f, 0x9205),
            usb(0x1b4f, 0x9203),
        ] {
            assert!(
                in_bootloader(Some(&identity), &touch, &[], Protocol::Avr109),
                "{identity:?}"
            );
        }
        assert!(in_bootloader(None, &touch, &[], Protocol::Avr109));
        let sketch = usb(0x2341, 0x8036);
        assert!(in_bootloader(
            Some(&sketch),
            &ResetSequence::None,
            &[],
            Protocol::Avr109
        ));
        assert!(!in_bootloader(Some(&sketch), &touch, &[], Protocol::Avr109));
        assert!(!in_bootloader(
            Some(&usb(0x1b4f, 0x9206)),
            &touch,
            &[],
            Protocol::Avr109
        ));
        // A listed identity with a product is a bootloader; a vendor alone matches the sketch.
        let listed = [filter(0x1209, 0x0002)];
        assert!(in_bootloader(
            Some(&usb(0x1209, 0x0002)),
            &touch,
            &listed,
            Protocol::Avr109
        ));
        let vendor = [DeviceFilter {
            vendor: 0x1209,
            product: None,
            serial_number: None,
        }];
        assert!(!in_bootloader(
            Some(&usb(0x1209, 0x0002)),
            &touch,
            &vendor,
            Protocol::Avr109
        ));
        // SAM-BA keeps its rule: Arduino's vendor only.
        assert!(in_bootloader(
            Some(&usb(0x2341, 0x005a)),
            &touch,
            &[],
            Protocol::Samba
        ));
        for identity in [usb(0x2a03, 0x0036), usb(0x1b4f, 0x9205)] {
            assert!(
                !in_bootloader(Some(&identity), &touch, &[], Protocol::Samba),
                "{identity:?}"
            );
        }
    }

    mod replayed {
        use super::*;
        use alloc::string::ToString;
        use alloc::vec;
        use nanoflash_testing::{ReplayProvider, Transcript, replay};
        use pollster::block_on;

        fn enter(
            text: &str,
            reset: &ResetSequence,
        ) -> (
            Result<(), Error>,
            Option<nanoflash_testing::ReplayPort>,
            ReplayProvider,
        ) {
            let (port, mut provider) = replay(Transcript::parse(text).unwrap());
            let mut port = Some(port);
            let result = block_on(enter_bootloader(
                &mut port,
                &mut provider,
                reset,
                &[],
                Protocol::Avr109,
                57_600,
            ));
            (result, port, provider)
        }

        #[test]
        fn touches_and_reopens() {
            let (result, port, provider) = enter(
                "! identity 2341:8036\n! baud 1200\n! signals dtr=0 rts=0\n! reopen 2341:0036",
                &ResetSequence::Touch1200,
            );
            assert_eq!(result, Ok(()));
            assert_eq!(
                port.and_then(|port| port.identity()),
                Some(usb(0x2341, 0x0036))
            );
            assert_eq!(provider.finish(), Ok(()));
        }

        #[test]
        fn a_touch_for_a_drive_opens_no_port() {
            let (port, provider) = replay(
                Transcript::parse("! identity 239a:8029\n! baud 1200\n! signals dtr=0 rts=0")
                    .unwrap(),
            );
            let mut port = port;
            assert_eq!(block_on(touch_for_volume(&mut port)), Ok(()));
            drop(port);
            assert_eq!(provider.finish(), Ok(()));
        }

        #[test]
        fn a_bootloader_port_is_kept() {
            let (result, port, provider) = enter("! identity 2341:0036", &ResetSequence::Touch1200);
            assert_eq!(result, Ok(()));
            assert!(port.is_some());
            assert_eq!(provider.finish(), Ok(()));
        }

        #[test]
        fn a_missing_bootloader_names_the_protocol() {
            let (result, port, provider) = enter(
                "! identity 2341:8036\n! baud 1200\n! signals dtr=0 rts=0\n! open-fails not-found",
                &ResetSequence::Touch1200,
            );
            assert_eq!(
                result,
                Err(Error::NoBootloader {
                    waited_for: Some("2341:0036".to_string()),
                    reset: Some("touch-1200"),
                    protocol: Protocol::Avr109,
                    rates: vec![],
                })
            );
            assert!(port.is_none());
            assert_eq!(provider.finish(), Ok(()));
        }

        #[test]
        fn an_unknown_sketch_keeps_its_port() {
            let (result, port, provider) = enter("! identity 1209:0001", &ResetSequence::Touch1200);
            assert_eq!(
                result,
                Err(Error::UnknownBootloaderDevice {
                    identity: usb(0x1209, 0x0001)
                })
            );
            assert!(port.is_some());
            assert_eq!(provider.finish(), Ok(()));
        }

        #[test]
        fn custom_steps_replace_the_touch() {
            let steps = ResetSequence::Custom(vec![nanoflash_layout::manifest::ResetStep {
                dtr: true,
                rts: false,
                wait: nanoflash_layout::transport::Duration::from_millis(50),
            }]);
            let (result, _, provider) = enter(
                "! identity 2341:8036\n! signals dtr=1 rts=0\n! sleep 50\n! reopen 2341:0036",
                &steps,
            );
            assert_eq!(result, Ok(()));
            assert_eq!(provider.finish(), Ok(()));
        }
    }

    #[test]
    fn a_jtag2updi_bridge_is_touched_unless_the_reset_is_none() {
        let sketch = usb(0x2341, 0x0058);
        let listed = [filter(0x2341, 0x0058)];
        let touch = ResetSequence::Touch1200;
        assert!(!in_bootloader(
            Some(&sketch),
            &touch,
            &listed,
            Protocol::Jtag2Updi
        ));
        assert!(in_bootloader(
            Some(&sketch),
            &ResetSequence::None,
            &listed,
            Protocol::Jtag2Updi
        ));
    }
}
