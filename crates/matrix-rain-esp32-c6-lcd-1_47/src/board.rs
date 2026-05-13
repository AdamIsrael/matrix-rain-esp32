//! Board wiring for the Waveshare ESP32-C6-LCD-1.47.
//!
//! Spec §3.0 + §3.2 (C6 variant) + §4.3. Pin assignments come from the
//! Waveshare board schematic; the LCD is integrated on the PCB so this
//! pinout is *not* a free choice. Verify against:
//! <https://www.waveshare.com/wiki/ESP32-C6-LCD-1.47>
//!
//! The panel itself is a 1.47" ST7789-driven IPS, 172×320 native (portrait).
//! The ST7789 controller's framebuffer is 240×320, so a 172px-wide panel is
//! centred and needs a 34-pixel column offset (`DISPLAY_OFFSET_X`). Most of
//! these small ST7789 panels also need their colours inverted; `display.rs`
//! applies that.
//!
//! Other on-board peripherals to be aware of (not used here, but useful to
//! avoid conflicts when adding features):
//! - RGB LED (WS2812): GPIO8 — candidate for the §11 fault-blink (cmz.20).
//! - BOOT button: GPIO9 (strapping pin).
//! - microSD slot shares the LCD SPI bus (MOSI/SCK); its CS is a separate pin.

use esp_hal::peripherals::{
    GPIO6, GPIO7, GPIO14, GPIO15, GPIO21, GPIO22, Peripherals, SPI2,
};

/// Native ST7789 panel width (portrait).
pub const DISPLAY_WIDTH: u16 = 172;
/// Native ST7789 panel height (portrait).
pub const DISPLAY_HEIGHT: u16 = 320;

/// Column offset into the ST7789 controller's 240×320 framebuffer. The 172px
/// panel sits centred, so the visible area starts at column 34.
pub const DISPLAY_OFFSET_X: u16 = 34;
/// Row offset into the controller framebuffer.
pub const DISPLAY_OFFSET_Y: u16 = 0;

/// Target SPI clock once the display is mounted on a stable PCB.
pub const SPI_FREQ_HZ: u32 = 40_000_000;
/// Conservative SPI clock for breadboard / bring-up; spec §6 step 5 — start
/// here and step up only after the picture is stable. (For the Waveshare
/// board the wiring is on-PCB so 40 MHz should work from the start, but this
/// gives us a fallback if the panel acts up.)
pub const SPI_BREADBOARD_FREQ_HZ: u32 = 10_000_000;

/// Peripherals owned by the display stack, handed off from `main`.
///
/// Pin assignments match the Waveshare ESP32-C6-LCD-1.47 schematic:
/// MOSI=GPIO6, SCK=GPIO7, CS=GPIO14, DC=GPIO15, RST=GPIO21, BL=GPIO22.
///
/// GPIO15 (DC) is a C6 strapping pin but is only sampled at reset; driving
/// it as a normal output post-boot is safe.
pub struct DisplayPeripherals {
    pub spi: SPI2<'static>,
    pub sck: GPIO7<'static>,
    pub mosi: GPIO6<'static>,
    pub cs: GPIO14<'static>,
    pub dc: GPIO15<'static>,
    pub rst: GPIO21<'static>,
    pub bl: GPIO22<'static>,
}

impl DisplayPeripherals {
    /// Pull the display-related peripherals out of the global `Peripherals` bundle.
    pub fn take(p: Peripherals) -> Self {
        Self {
            spi: p.SPI2,
            sck: p.GPIO7,
            mosi: p.GPIO6,
            cs: p.GPIO14,
            dc: p.GPIO15,
            rst: p.GPIO21,
            bl: p.GPIO22,
        }
    }
}
