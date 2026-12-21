// See `jtag2updi.rs`: the behaviour of avrdude (GPL-2.0-or-later) and of the jtag2updi firmware is
// a reference only, and no code is taken from either.

//! The JTAG2UPDI session of the Arduino Nano Every: the 1200-baud touch starts the firmware of
//! its USB bridge, which speaks the JTAGICE mkII protocol and programs the ATmega4809 over UPDI.
//! There is no bootloader: the whole flash is writable, a page is erased and then written, and
//! the chip is read back with `CMND_READ_MEMORY`.

use alloc::format;
use alloc::vec::Vec;

use nanoflash_backend::backend::{Progress, Region, Stage};
use nanoflash_backend::error::Error;
use nanoflash_backend::touch;
use nanoflash_layout::manifest::{Protocol, ResetSequence};
use nanoflash_layout::transport::{Duration, PortProvider, SerialPort};

use crate::write::{PROGRAM_TIMEOUT, out_of_range, report};
use crate::{
    AvrBackend, COMMAND_TIMEOUT, DRAIN_TIMEOUT, Frame, JTAG2UPDI_FRAMING, JTAG2UPDI_RATE,
    JTAG2UPDI_SETTLE, JTAG2UPDI_SIGN_ON_TRIES, SIGN_ON_TIMEOUT, hexadecimal, jtag2updi,
};

impl<P: PortProvider> AvrBackend<'_, P> {
    /// Sends `body`, a message of `command`, with the next sequence number and returns the body
    /// of the answer.
    async fn jtag2updi_command(
        &mut self,
        command_name: &'static str,
        command: u8,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Error> {
        let sequence = self.jtag_sequence;
        // The sequence number 0xFFFF is for the events that a bridge sends on its own.
        self.jtag_sequence = match sequence.wrapping_add(1) {
            u16::MAX => 0,
            next => next,
        };
        let packet = jtag2updi::packet(sequence, body).ok_or_else(|| Error::OutOfRange {
            what: format!("{command_name} JTAG2 body"),
            value: u64::try_from(body.len()).unwrap_or(u64::MAX),
        })?;
        self.port()?.write(&packet).await?;
        let frame = match self.read_frame(timeout, &JTAG2UPDI_FRAMING).await? {
            Frame::Silent => {
                return Err(Error::NoResponse {
                    command: command_name,
                });
            }
            Frame::Broken(message) => {
                return Err(Error::InvalidResponse {
                    command: command_name,
                    message,
                });
            }
            Frame::Message(bytes) => bytes,
        };
        jtag2updi::answer(&frame, sequence, command).map_err(|message| Error::InvalidResponse {
            command: command_name,
            message,
        })
    }

    /// Sends a command whose answer is `RSP_OK`.
    pub(crate) async fn jtag2updi_status(
        &mut self,
        command_name: &'static str,
        command: u8,
        body: &[u8],
        timeout: Duration,
    ) -> Result<(), Error> {
        let answer = self
            .jtag2updi_command(command_name, command, body, timeout)
            .await?;
        if answer.first() == Some(&jtag2updi::RSP_OK) {
            Ok(())
        } else {
            Err(Error::InvalidResponse {
                command: command_name,
                message: jtag2updi::unexpected(command, jtag2updi::RSP_OK, &answer),
            })
        }
    }

    /// Sends `CMND_SIGN_ON` up to [`JTAG2UPDI_SIGN_ON_TRIES`] times, draining the line between
    /// the tries. A silent, broken or wrong answer is tried again; any other error is not.
    async fn jtag2updi_sign_on(&mut self) -> Result<(), Error> {
        let mut last = None;
        for _ in 0..JTAG2UPDI_SIGN_ON_TRIES {
            let answer = self
                .jtag2updi_command(
                    "CMND_SIGN_ON",
                    jtag2updi::CMND_SIGN_ON,
                    &[jtag2updi::CMND_SIGN_ON],
                    SIGN_ON_TIMEOUT,
                )
                .await;
            let error = match answer {
                Ok(body) if body.first() == Some(&jtag2updi::RSP_SIGN_ON) => return Ok(()),
                Ok(body) => Error::InvalidResponse {
                    command: "CMND_SIGN_ON",
                    message: jtag2updi::unexpected(
                        jtag2updi::CMND_SIGN_ON,
                        jtag2updi::RSP_SIGN_ON,
                        &body,
                    ),
                },
                Err(error @ (Error::NoResponse { .. } | Error::InvalidResponse { .. })) => error,
                Err(error) => return Err(error),
            };
            last = Some(error);
            self.drain(DRAIN_TIMEOUT).await?;
        }
        Err(last.unwrap_or(Error::NoResponse {
            command: "CMND_SIGN_ON",
        }))
    }

    /// Touches the sketch so that the bridge starts its JTAG2UPDI firmware, signs on, enters the
    /// programming mode of the chip and reads its signature. avrdude opens the port at 19200 baud
    /// and then sets 115200 with `CMND_SET_PARAMETER`; the bridge of the Nano Every answers at
    /// 115200 from the start (checked on a board), so the port is opened at 115200 and the
    /// bridge is told the same. A stock jtag2updi, which starts at 19200, is not supported.
    pub(crate) async fn connect_jtag2_updi(
        &mut self,
        progress: &mut dyn Progress,
    ) -> Result<([u8; 3], u32), Error> {
        if self.options.baud_rate.is_some() {
            progress.message("JTAG2UPDI uses 115200 baud");
        }
        let touch = ResetSequence::Touch1200;
        let reset = self.reset.as_ref().unwrap_or(&touch);
        touch::enter_bootloader(
            &mut self.port,
            &mut *self.provider,
            reset,
            &self.options.bootloader_devices,
            Protocol::Jtag2Updi,
            JTAG2UPDI_RATE,
        )
        .await?;
        self.port()?.set_baud_rate(JTAG2UPDI_RATE).await?;
        self.drain(DRAIN_TIMEOUT).await?;
        self.jtag_sequence = 1;

        self.jtag2updi_sign_on().await?;
        self.jtag2updi_status(
            "CMND_SET_PARAMETER",
            jtag2updi::CMND_SET_PARAMETER,
            &jtag2updi::set_parameter_baud(),
            COMMAND_TIMEOUT,
        )
        .await?;
        self.jtag2updi_status(
            "CMND_SET_DEVICE_DESCRIPTOR",
            jtag2updi::CMND_SET_DEVICE_DESCRIPTOR,
            &jtag2updi::set_device_descriptor(),
            COMMAND_TIMEOUT,
        )
        .await?;
        // The firmware resets the chip and unlocks its NVM, which may take longer than a command.
        self.jtag2updi_status(
            "CMND_ENTER_PROGMODE",
            jtag2updi::CMND_ENTER_PROGMODE,
            &[jtag2updi::CMND_ENTER_PROGMODE],
            PROGRAM_TIMEOUT,
        )
        .await?;

        let signature = self
            .jtag2updi_command(
                "CMND_READ_MEMORY",
                jtag2updi::CMND_READ_MEMORY,
                &jtag2updi::read_memory(
                    jtag2updi::MTYPE_SIGN_JTAG,
                    jtag2updi::SIGNATURE_ADDRESS,
                    3,
                ),
                COMMAND_TIMEOUT,
            )
            .await?;
        match signature.as_slice() {
            [jtag2updi::RSP_MEMORY, data @ ..] => match <[u8; 3]>::try_from(data) {
                Ok(signature) => Ok((signature, JTAG2UPDI_RATE)),
                Err(_) => Err(Error::InvalidResponse {
                    command: "CMND_READ_MEMORY",
                    message: format!("expected 3 signature bytes, got {}", hexadecimal(data)),
                }),
            },
            _ => Err(Error::InvalidResponse {
                command: "CMND_READ_MEMORY",
                message: jtag2updi::unexpected(
                    jtag2updi::CMND_READ_MEMORY,
                    jtag2updi::RSP_MEMORY,
                    &signature,
                ),
            }),
        }
    }

    /// The address in the data space of the chip of the flash at `offset`.
    fn jtag2updi_address(offset: u64) -> Result<u32, Error> {
        u32::try_from(offset)
            .ok()
            .and_then(|offset| jtag2updi::FLASH_ADDRESS.checked_add(offset))
            .ok_or_else(|| out_of_range("page", offset))
    }

    async fn jtag2updi_erase_page(&mut self, offset: u64) -> Result<(), Error> {
        let address = Self::jtag2updi_address(offset)?;
        self.jtag2updi_status(
            "CMND_XMEGA_ERASE",
            jtag2updi::CMND_XMEGA_ERASE,
            &jtag2updi::erase_page(address),
            PROGRAM_TIMEOUT,
        )
        .await
    }

    /// Erases `region`: the whole chip when it is the whole flash, which also erases the EEPROM
    /// unless the EESAVE fuse is set, else page by page.
    pub(crate) async fn erase_pages_jtag2updi(
        &mut self,
        page_size: u64,
        flash_size: u64,
        region: Region,
        progress: &mut dyn Progress,
    ) -> Result<(), Error> {
        if region.offset == 0 && region.size == flash_size {
            self.jtag2updi_status(
                "CMND_XMEGA_ERASE",
                jtag2updi::CMND_XMEGA_ERASE,
                &jtag2updi::erase_chip(),
                PROGRAM_TIMEOUT,
            )
            .await?;
            if region.size > 0 {
                report(progress, Stage::Erasing, 0, region.size, region.size);
            }
            return Ok(());
        }
        let mut offset = region.offset;
        let mut done: u64 = 0;
        while done < region.size {
            self.jtag2updi_erase_page(offset).await?;
            offset = offset.saturating_add(page_size);
            done = done.saturating_add(page_size);
            if done < region.size {
                report(progress, Stage::Erasing, region.offset, done, region.size);
            }
        }
        Ok(())
    }

    /// Erases the page at `offset`, then writes `data` to it: the firmware writes a page and
    /// does not erase it first.
    pub(crate) async fn jtag2updi_write_page(
        &mut self,
        offset: u64,
        data: &[u8],
    ) -> Result<(), Error> {
        self.jtag2updi_erase_page(offset).await?;
        let body = jtag2updi::write_memory(Self::jtag2updi_address(offset)?, data)
            .ok_or_else(|| out_of_range("page", offset))?;
        self.jtag2updi_status(
            "CMND_WRITE_MEMORY",
            jtag2updi::CMND_WRITE_MEMORY,
            &body,
            PROGRAM_TIMEOUT,
        )
        .await
    }

    pub(crate) async fn jtag2updi_read_page(
        &mut self,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, Error> {
        let length = u16::try_from(length).map_err(|_| out_of_range("page", offset))?;
        let address = Self::jtag2updi_address(offset)?;
        let answer = self
            .jtag2updi_command(
                "CMND_READ_MEMORY",
                jtag2updi::CMND_READ_MEMORY,
                &jtag2updi::read_memory(jtag2updi::MTYPE_FLASH, address, length),
                COMMAND_TIMEOUT,
            )
            .await?;
        match answer.split_first() {
            Some((&jtag2updi::RSP_MEMORY, data)) => Ok(data.to_vec()),
            _ => Err(Error::InvalidResponse {
                command: "CMND_READ_MEMORY",
                message: jtag2updi::unexpected(
                    jtag2updi::CMND_READ_MEMORY,
                    jtag2updi::RSP_MEMORY,
                    &answer,
                ),
            }),
        }
    }

    /// Leaves the programming mode, which starts the application, then ends the session:
    /// `CMND_GO` stops the UPDI peripheral and `CMND_SIGN_OFF` brings the bridge back to its
    /// first state. The application runs already, so a failure of those two is not one of the
    /// flash. The bridge needs a moment before it takes a new session.
    pub(crate) async fn jtag2updi_leave(&mut self) -> Result<(), Error> {
        self.jtag2updi_status(
            "CMND_LEAVE_PROGMODE",
            jtag2updi::CMND_LEAVE_PROGMODE,
            &[jtag2updi::CMND_LEAVE_PROGMODE],
            COMMAND_TIMEOUT,
        )
        .await?;
        for (name, command) in [
            ("CMND_GO", jtag2updi::CMND_GO),
            ("CMND_SIGN_OFF", jtag2updi::CMND_SIGN_OFF),
        ] {
            self.jtag2updi_status(name, command, &[command], COMMAND_TIMEOUT)
                .await
                .ok();
        }
        self.port()?.sleep(JTAG2UPDI_SETTLE).await;
        Ok(())
    }
}
