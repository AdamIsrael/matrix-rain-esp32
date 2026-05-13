//! Board wiring for the ESP32-2432S028R "Cheap Yellow Display" (CYD).
//!
//! Spec §3.0 + §3.2 (ESP32 / Xtensa LX6 variant) + §4.3. The CYD is an
//! integrated dev board: an ESP32-WROOM-32 module + a 2.8" 320×240 IPS panel
//! driven by an ILI9341 controller, with the SPI bus pre-wired on the PCB.
//! Pin assignments are fixed by the board's layout and **must** match what
//! the silkscreen / schematic say — see Random Nerd Tutorials or any of the
//! community CYD pinout repos for cross-checking.
//!
//! ESP32 (original LX6) GPIO caveats relevant to the chosen pins:
//! - GPIO0, 2, 5, 12, 15: strapping pins. The PCB uses pull-up/pull-down
//!   resistors to set the right boot mode at reset; our pins (GPIO2 = DC,
//!   GPIO15 = CS) only get driven once reset has released, so they don't
//!   affect boot.
//! - GPIO6–11: wired to the on-package flash on every ESP32 module — never
//!   reusable.
//! - GPIO34–39: input-only.
//!
//! Bonus on-board peripherals (out of scope for the matrix-rain demo):
//! - XPT2046 resistive touch: separate SPI on GPIO25/32/39/33/36.
//! - microSD: shares the LCD SPI bus; CS on a separate pin (typically 5).
//! - RGB LED: GPIO4 (R), GPIO16 (G), GPIO17 (B) — candidate for the §11
//!   fault-blink the C6 board still owes.

use esp_hal::peripherals::{GPIO2, GPIO13, GPIO14, GPIO15, GPIO21, Peripherals, SPI2};

/// ILI9341 framebuffer width in pixels (portrait, the controller's native
/// orientation). `display.rs` applies `Rotation::Deg90` to render landscape,
/// so the *visible* dimensions seen by `embedded_graphics` consumers are
/// 320 wide × 240 tall — but the value passed to `mipidsi`'s
/// `display_size(...)` has to match `ILI9341Rgb565::FRAMEBUFFER_SIZE` which
/// is `(240, 320)`, or the builder rejects the configuration.
pub const DISPLAY_WIDTH: u16 = 240;
/// ILI9341 framebuffer height in pixels (portrait, native). See
/// `DISPLAY_WIDTH` for the rotation note.
pub const DISPLAY_HEIGHT: u16 = 320;

/// ILI9341 controller framebuffer matches the panel: no column offset needed
/// (unlike the Waveshare 1.47" board's 172px-wide panel centred in a 240px
/// controller framebuffer).
pub const DISPLAY_OFFSET_X: u16 = 0;
pub const DISPLAY_OFFSET_Y: u16 = 0;

/// Target SPI clock once the display is mounted on a stable PCB.
pub const SPI_FREQ_HZ: u32 = 40_000_000;
/// Conservative SPI clock for bring-up (spec §6 step 5).
pub const SPI_BREADBOARD_FREQ_HZ: u32 = 10_000_000;

/// Peripherals owned by the display stack, handed off from `main`.
///
/// CYD wiring: MOSI=GPIO13, SCK=GPIO14, CS=GPIO15, DC=GPIO2, BL=GPIO21. The
/// LCD reset line is **wired to the chip's EN pin** on this board — there is
/// no GPIO reset to drive, so the struct deliberately omits a `rst` field.
/// `display::init` skips `Builder::reset_pin(...)` and mipidsi issues a
/// `SoftReset` DCS command in its place.
///
/// SPI2 = HSPI on the original ESP32; the IOMUX pins line up exactly with
/// the CYD's wiring (CLK on 14, MOSI on 13, CS on 15), so the bus clocks at
/// the configured frequency without GPIO-matrix latency.
pub struct DisplayPeripherals {
    pub spi: SPI2<'static>,
    pub sck: GPIO14<'static>,
    pub mosi: GPIO13<'static>,
    pub cs: GPIO15<'static>,
    pub dc: GPIO2<'static>,
    pub bl: GPIO21<'static>,
}

impl DisplayPeripherals {
    /// Pull the display-related peripherals out of the global `Peripherals` bundle.
    pub fn take(p: Peripherals) -> Self {
        Self {
            spi: p.SPI2,
            sck: p.GPIO14,
            mosi: p.GPIO13,
            cs: p.GPIO15,
            dc: p.GPIO2,
            bl: p.GPIO21,
        }
    }
}
