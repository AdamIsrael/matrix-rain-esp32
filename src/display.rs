//! Display driver wiring: SPI2 + DC/CS/RST/BL + mipidsi ST7789 init.
//!
//! Spec §4.3 + §6 steps 5–10. Consumes the board's display peripherals,
//! drives the ST7789 init sequence via `mipidsi`, turns the backlight on,
//! and hands back a live `embedded_graphics` draw target.
//!
//! Reset timing (spec §6 step 7: ≥10 ms low / ≥120 ms high before first
//! command) is handled inside `mipidsi::Builder::init` and the ST7789 model:
//! `RESET_DURATION` controls the low pulse and the ST7789 model waits
//! 150 ms before issuing the first DCS command. No manual delay needed.
//!
//! SPI starts at `board::SPI_BREADBOARD_FREQ_HZ` (10 MHz) per §6 step 5;
//! the 40 MHz target is left to a follow-up once the picture is stable.

use defmt::{error, info};
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::Size;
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
use mipidsi::models::ST7789;
use mipidsi::options::ColorInversion;
use mipidsi::{Builder, Display};
use static_cell::StaticCell;

use crate::board::{self, DisplayPeripherals};

/// Pixel-batching buffer mipidsi writes into before flushing to SPI. Bigger =
/// fewer SPI transactions per frame, at the cost of RAM. 512 B = 256 RGB565
/// pixels per batch, which keeps SPI saturated without eating into the §9
/// memory budget.
const SPI_BATCH_BUFFER_BYTES: usize = 512;

static SPI_BATCH_BUFFER: StaticCell<[u8; SPI_BATCH_BUFFER_BYTES]> = StaticCell::new();

/// Concrete type of the live ST7789 surface returned by [`init`].
pub type LiveDisplay = Display<
    SpiInterface<
        'static,
        ExclusiveDevice<Spi<'static, Blocking>, Output<'static>, Delay>,
        Output<'static>,
    >,
    ST7789,
    Output<'static>,
>;

/// Bring-up errors. Treated as fatal by the caller (spec §11).
#[derive(Debug, defmt::Format)]
pub enum InitError {
    SpiConfig,
    SpiDevice,
    MipidsiInit,
    Clear,
}

/// Initialize SPI, run the ST7789 init sequence, clear to black, enable
/// backlight, and return the live draw target plus its pixel size.
pub fn init(p: DisplayPeripherals) -> Result<(LiveDisplay, Size), InitError> {
    info!(
        "display: configuring SPI2 at {} Hz",
        board::SPI_BREADBOARD_FREQ_HZ
    );
    let spi = Spi::new(
        p.spi,
        SpiConfig::default()
            .with_frequency(Rate::from_hz(board::SPI_BREADBOARD_FREQ_HZ))
            .with_mode(Mode::_0),
    )
    .map_err(|e| {
        error!("display: SPI config failed: {:?}", e);
        InitError::SpiConfig
    })?
    .with_sck(p.sck)
    .with_mosi(p.mosi);

    info!("display: configuring CS/DC/RST/BL pins");
    let cs = Output::new(p.cs, Level::High, OutputConfig::default());
    let dc = Output::new(p.dc, Level::Low, OutputConfig::default());
    let rst = Output::new(p.rst, Level::High, OutputConfig::default());
    let mut bl = Output::new(p.bl, Level::Low, OutputConfig::default());

    info!("display: wrapping SPI bus in ExclusiveDevice");
    let spi_dev = ExclusiveDevice::new(spi, cs, Delay::new()).map_err(|_| {
        error!("display: ExclusiveDevice::new failed");
        InitError::SpiDevice
    })?;

    let buffer = SPI_BATCH_BUFFER.init([0u8; SPI_BATCH_BUFFER_BYTES]);
    let di = SpiInterface::new(spi_dev, dc, buffer);

    info!("display: running mipidsi ST7789 init (reset pulse + DCS sequence)");
    // The Waveshare 1.47" panel is 172x320 centred in the ST7789's 240x320
    // controller framebuffer (34-pixel column offset, both sides). Most of
    // these small ST7789 panels also need inverted colours — without
    // ColorInversion::Inverted, the picture is a photo-negative.
    let mut display = Builder::new(ST7789, di)
        .display_size(board::DISPLAY_WIDTH, board::DISPLAY_HEIGHT)
        .display_offset(board::DISPLAY_OFFSET_X, board::DISPLAY_OFFSET_Y)
        .invert_colors(ColorInversion::Inverted)
        .reset_pin(rst)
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

    let size = Size::new(
        u32::from(board::DISPLAY_WIDTH),
        u32::from(board::DISPLAY_HEIGHT),
    );
    info!("display: ready ({}x{})", size.width, size.height);
    Ok((display, size))
}
