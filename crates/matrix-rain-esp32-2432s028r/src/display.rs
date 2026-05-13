//! Display driver wiring: SPI2 + DC/CS/BL + mipidsi ILI9341 init.
//!
//! Spec §4.3 + §6 steps 5–10. Hands `app::run` a ready-to-use
//! `embedded_graphics` `DrawTarget` plus its size.
//!
//! **No GPIO reset pin** on this board — the ILI9341's RST is wired to the
//! chip's EN line. mipidsi's `Builder::init` issues a `SoftReset` DCS
//! command when `.reset_pin(...)` isn't called, and the ILI9341 model's
//! init sequence includes the required post-reset delays. No manual reset
//! pulse needed.
//!
//! Orientation: panel mounted as landscape on the CYD's PCB. Rotated 90°
//! from the ILI9341's native portrait so the long axis runs left-to-right.
//!
//! SPI starts at `board::SPI_BREADBOARD_FREQ_HZ` (10 MHz) per §6 step 5;
//! the CYD's wiring is on-PCB and short, so the 40 MHz target should work
//! once we want to push it.

use defmt::{error, info};
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Size};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::RgbColor;
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ILI9341Rgb565;
use mipidsi::options::{Orientation, Rotation};
use mipidsi::{Builder, Display, NoResetPin};
use static_cell::StaticCell;

use crate::board::{self, DisplayPeripherals};

/// Pixel-batching buffer mipidsi writes into before flushing to SPI. 512 B =
/// 256 RGB565 pixels per batch, keeping SPI saturated without eating into
/// the §9 memory budget.
const SPI_BATCH_BUFFER_BYTES: usize = 512;

static SPI_BATCH_BUFFER: StaticCell<[u8; SPI_BATCH_BUFFER_BYTES]> = StaticCell::new();

/// Concrete type of the live ILI9341 surface returned by [`init`].
///
/// `NoResetPin` is the reset-pin sentinel mipidsi uses when no GPIO reset is
/// available — picked because the CYD wires ILI9341 RST to the chip's EN
/// line, leaving us nothing to drive.
pub type LiveDisplay = Display<
    SpiInterface<
        'static,
        ExclusiveDevice<Spi<'static, Blocking>, Output<'static>, Delay>,
        Output<'static>,
    >,
    ILI9341Rgb565,
    NoResetPin,
>;

/// Bring-up errors. Treated as fatal by the caller (spec §11).
#[derive(Debug, defmt::Format)]
pub enum InitError {
    SpiConfig,
    SpiDevice,
    MipidsiInit,
    Clear,
}

/// Initialize SPI, run the ILI9341 init sequence (SoftReset path), clear to
/// black, enable backlight, and return the live draw target plus its pixel
/// size.
pub fn init(p: DisplayPeripherals) -> Result<(LiveDisplay, Size), InitError> {
    // 40 MHz: the CYD's LCD wiring is on-PCB (short traces, no breadboard
    // jumpers), so the bring-up conservatism of 10 MHz isn't needed here.
    // At 10 MHz the 320×240 panel was occasionally over-budget on full-row
    // redraws, producing visible stutter; 40 MHz quarters the per-frame SPI
    // time. If the picture goes unstable, swap back to SPI_BREADBOARD_FREQ_HZ.
    info!(
        "display: configuring SPI2 (HSPI) at {} Hz",
        board::SPI_FREQ_HZ
    );
    let spi = Spi::new(
        p.spi,
        SpiConfig::default()
            .with_frequency(Rate::from_hz(board::SPI_FREQ_HZ))
            .with_mode(Mode::_0),
    )
    .map_err(|e| {
        error!("display: SPI config failed: {:?}", e);
        InitError::SpiConfig
    })?
    .with_sck(p.sck)
    .with_mosi(p.mosi);

    info!("display: configuring CS/DC/BL pins (no GPIO reset on this board)");
    let cs = Output::new(p.cs, Level::High, OutputConfig::default());
    let dc = Output::new(p.dc, Level::Low, OutputConfig::default());
    let mut bl = Output::new(p.bl, Level::Low, OutputConfig::default());

    info!("display: wrapping SPI bus in ExclusiveDevice");
    let spi_dev = ExclusiveDevice::new(spi, cs, Delay::new()).map_err(|_| {
        error!("display: ExclusiveDevice::new failed");
        InitError::SpiDevice
    })?;

    let buffer = SPI_BATCH_BUFFER.init([0u8; SPI_BATCH_BUFFER_BYTES]);
    let di = SpiInterface::new(spi_dev, dc, buffer);

    info!("display: running mipidsi ILI9341 init (SoftReset path + DCS sequence)");
    let mut display = Builder::new(ILI9341Rgb565, di)
        .display_size(board::DISPLAY_WIDTH, board::DISPLAY_HEIGHT)
        .display_offset(board::DISPLAY_OFFSET_X, board::DISPLAY_OFFSET_Y)
        .orientation(Orientation::new().rotate(Rotation::Deg90))
        .init(&mut Delay::new())
        .map_err(|_| {
            error!("display: mipidsi init failed");
            InitError::MipidsiInit
        })?;

    info!("display: clearing to black");
    display.clear(Rgb565::BLACK).map_err(|_| {
        error!("display: clear failed");
        InitError::Clear
    })?;

    info!("display: backlight on");
    bl.set_high();

    // bounding_box reflects post-rotation dimensions (320×240 landscape) —
    // more useful for logs than the pre-rotation framebuffer constants from
    // board.rs (which would say 240×320).
    let size = display.bounding_box().size;
    info!("display: ready ({}x{})", size.width, size.height);
    Ok((display, size))
}
