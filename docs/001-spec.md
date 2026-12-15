# Technical Specification: ESP32 Matrix Rain Display

## 1. Overview

### 1.1 Purpose
This document describes how to build an embedded application that runs the `matrix-rain` ratatui widget on a small graphical display connected to an ESP32 microcontroller. The application connects a terminal-style widget library (`ratatui`) to a pixel-based display by way of an adapter crate called `mousefood`, all running in a Rust `no_std` environment (Rust without the standard library, used on bare-metal targets).

### 1.2 Goals
- Continuously render the `matrix-rain` widget on a display attached to an ESP32.
- Establish a reusable pattern for running `ratatui` widgets on embedded hardware.
- Hit a smooth animation rate of 20–30 frames per second.
- Run without the standard library, with predictable memory use. A small heap is required (see §10).

### 1.3 Non-Goals
- No networking, over-the-air updates, Wi-Fi, or Bluetooth.
- No multiple screens or user input, aside from an optional reset button.
- No custom power management beyond what `esp-hal` provides by default.

## 2. Background & References

- `matrix-rain` crate: <https://crates.io/crates/matrix-rain> — a `ratatui` widget that draws the classic falling-character animation.
- `mousefood` crate: a `ratatui` backend that translates terminal cells into draw calls against an `embedded-graphics` target.
- Reference walkthrough: <https://esp32.implrust.com/ratatui/hello-rust/mousefood.html>
- `esp-hal`, `esp-backtrace`, `esp-println`: Espressif's Rust hardware abstraction layer and supporting crates.
- `embedded-graphics`: the drawing primitives that display drivers consume.

## 3. Hardware

### 3.0 Resolved Choices

The project ships as a Cargo workspace with a chip-agnostic core library (`matrix-rain-core`) and one binary crate per supported board. Two boards are currently supported; the abstraction layer (`Clock` trait + heap-stats hook + `D: DrawTarget` generic on `run()`) is what lets the same matrix-rain pipeline drive both chip families.

| Slot | Choice | Notes |
|---|---|---|
| **Board 1** | Waveshare ESP32-C6-LCD-1.47 | C6 (RISC-V `rv32imac`); integrated 1.47" 172×320 ST7789-compatible JD9853 panel; target `riscv32imac-unknown-none-elf`, linked with `rust-lld` (no GCC wrapper); 64 KiB heap. |
| **Board 2** | ESP32-2432S028R "Cheap Yellow Display" (CYD) | Original ESP32 (Xtensa LX6); 2.8" 320×240 ILI9341 panel; target `xtensa-esp32-none-elf`, linked via `xtensa-esp-elf-gcc`; 96 KiB heap; LCD reset wired to chip EN (so `mipidsi` uses its `SoftReset` DCS path, not a GPIO pulse). |
| **Display driver crate** | `mipidsi` 0.10 | Covers both panels — `ST7789` model with `ColorInversion::Inverted` for the JD9853, `ILI9341Rgb565` with `Rotation::Deg90` for the CYD's landscape mounting. |
| **Backend** | `mousefood` 0.5 with `fonts` feature, **framebuffer feature OFF** | Spec §7.3 Option A (direct draw). The framebuffer feature allocates `width × height × sizeof(C)` on the heap (~110 KiB for either panel) which won't fit on either board's reclaimed-DRAM region. |
| **Toolchain channel** | `esp` (via `espup`) | Includes both Xtensa and RISC-V components plus rust-src for `[unstable] build-std`. |

Implications carried into the per-board crates:
- `crates/matrix-rain-esp32-c6-lcd-1_47/Cargo.toml` features = `["esp32c6"]`; `.cargo/config.toml` target = `riscv32imac-unknown-none-elf`, runner = `espflash flash --monitor --chip esp32c6 --log-format defmt`. No `-nostartfiles` rustflag — `rust-lld` rejects it.
- `crates/matrix-rain-esp32-2432s028r/Cargo.toml` features = `["esp32"]`; `.cargo/config.toml` target = `xtensa-esp32-none-elf`, runner = `espflash flash --monitor --chip esp32 --log-format defmt`. **Includes** `rustflags = ["-C", "link-arg=-nostartfiles"]` — `xtensa-esp-elf-gcc` requires it.
- Each board crate's `build.rs` gates the `--error-handling-script` link-arg on `target.starts_with("xtensa-")`; `rust-lld` doesn't support it.
- The legacy §3.2 pinout table below was drafted for ILI9341 on plain ESP32-WROOM/WROVER. Both supported boards have their own reserved-pin sets, and the chosen pin selection lives in the corresponding `board.rs`.

Bonus on-board peripherals the CYD ships with (XPT2046 touch, microSD, RGB LED on GPIO4/16/17) are deliberately out of scope here; tracked as a future "CYD-extras" epic.

### 3.1 Required Components
| Component | Purpose | Notes |
|---|---|---|
| ESP32 DevKit (ESP32-WROOM-32 or ESP32-S3) | Main microcontroller | Xtensa CPU; at least 4 MB of flash recommended |
| SPI TFT display | What we draw on | e.g., ILI9341 240×320, ST7789 240×240, or SSD1306 OLED (I²C, black-and-white) |
| USB cable | Power and flashing | Must be a data cable, not charge-only; some cheap USB-C cables omit data lines |
| Optional push button | Soft reset or pause | Wired to a GPIO with a pull-up resistor; debounce in firmware or with an RC network |

Notes:
- The SSD1306 is usually I²C and black-and-white. If chosen, the SPI wiring in §3.2 does not apply, and the display module must be rewritten for I²C. A monochrome 128×64 panel also makes the matrix rain effect much less visually compelling — call this out before committing.
- If the display module's logic level is 5 V only, a level shifter is required. Most modern ILI9341 / ST7789 boards accept 3.3 V signaling, but verify before wiring.
- If powering the display backlight from the ESP32's 3V3 rail, check the regulator's current limit (typically 500 mA on a DevKit). A bright backlight plus radio activity can brown the board out; in that case, power the display from USB 5 V through its onboard regulator.

### 3.2 Default Pinout (ILI9341 / plain-ESP32 example — pending S3 revision in cmz.4)
| Display Pin | ESP32 GPIO |
|---|---|
| SCLK (clock) | GPIO18 |
| MOSI (data) | GPIO23 |
| CS (chip select) | GPIO5 |
| DC (data/command) | GPIO2 |
| RST (reset) | GPIO17 |
| BL (backlight) | GPIO4 |
| VCC / GND | 3V3 / GND |

GPIO caveats:
- On some ESP32-WROVER modules, GPIO16 and GPIO17 are reserved for the UART that talks to the PSRAM chip and must not be reused. That is why the default DC pin here is GPIO2; on a WROVER, RST must also be moved.
- GPIO2 and GPIO5 are strapping pins that influence boot mode. Driving them high during reset is generally fine, but if boot becomes flaky, suspect these first.
- GPIO0 is a strapping pin used to enter the bootloader and should be avoided for the display.
- GPIO6–11 are wired to the on-package flash on most ESP32 modules and are unusable.
- GPIO34–39 are input-only and cannot drive CS, DC, RST, or BL.

All pin assignments live in a single `board.rs` module, so swapping in a different display or board only touches one file.

## 4. Software Architecture

### 4.1 Layered View
```
+--------------------------------------------+
| matrix-rain widget (ratatui::Widget)       |
+--------------------------------------------+
| ratatui Terminal / Frame loop              |
+--------------------------------------------+
| mousefood EmbeddedBackend                  |
+--------------------------------------------+
| embedded-graphics DrawTarget               |
+--------------------------------------------+
| Display driver (mipidsi / ssd1306 / etc.)  |
+--------------------------------------------+
| esp-hal SPI + GPIO                         |
+--------------------------------------------+
| ESP32 hardware                             |
+--------------------------------------------+
```

Each layer talks only to the one directly below it. The widget produces terminal cells; `mousefood` turns those cells into pixel draw calls; the display driver turns those into bytes on the SPI bus.

### 4.2 Crate Layout
A Cargo workspace with a chip-agnostic core library and one binary crate per supported board:

```
matrix-rain-esp32/
├── Cargo.toml                                   # [workspace] + [profile.*]
├── rust-toolchain.toml                          # `esp` channel, workspace-wide
├── .clippy.toml                                 # lint config, workspace-wide
├── crates/
│   ├── matrix-rain-core/                        # no esp-hal; reused by every board
│   │   ├── Cargo.toml                           # ratatui + matrix-rain + mousefood + embedded-graphics
│   │   └── src/
│   │       ├── lib.rs                           # `pub trait Clock`, `pub type HeapStatsFn`, `pub fn run` re-export
│   │       └── app.rs                           # the chip-agnostic render loop body
│   ├── matrix-rain-esp32-c6-lcd-1_47/           # Waveshare C6 + 172×320 ST7789/JD9853
│   │   ├── Cargo.toml                           # esp-hal/esp-bootloader-esp-idf/esp-println w/ `esp32c6`
│   │   ├── .cargo/config.toml                   # target=riscv32imac, runner=--chip esp32c6
│   │   ├── build.rs                             # defmt.x + linkall.x; xtensa-only error-handling-script
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── board.rs                         # Waveshare pinout + 172×320 geometry
│   │       ├── display.rs                       # ST7789 + ColorInversion::Inverted, GPIO reset
│   │       └── bin/main.rs                      # EspClock + heap_stats + handoff to core
│   └── matrix-rain-esp32-2432s028r/             # CYD ESP32 + 320×240 ILI9341
│       ├── Cargo.toml                           # esp-hal/.../... w/ `esp32`
│       ├── .cargo/config.toml                   # target=xtensa-esp32, runner=--chip esp32; -nostartfiles
│       ├── build.rs                             # same as the C6 crate's
│       └── src/
│           ├── lib.rs
│           ├── board.rs                         # CYD pinout + framebuffer-portrait geometry
│           ├── display.rs                       # ILI9341 + Rotation::Deg90, SoftReset path (no GPIO reset)
│           └── bin/main.rs                      # EspClock + heap_stats + handoff to core
├── docs/                                        # 000-initial-spec.md + 001-spec.md (this file)
├── README.md
└── .beads/                                      # bd issue tracker (run `bd ready`)
```

Each board crate has its own `.cargo/config.toml` (target/runner are per-chip) and its own `build.rs` (the GCC-error-handling-script trampoline is xtensa-gated; the `-nostartfiles` rustflag is only present on the Xtensa crate, since rust-lld rejects it).

Build invocation is `cd crates/<board> && cargo run --release` — cargo finds `.cargo/config.toml` by walking up from the active manifest, so the per-board target only takes effect from inside that crate's directory.

A custom `memory.x` linker script is usually not needed for `esp-hal` targets — `esp-hal` handles linking. Add one only if a specific board requires it.

### 4.3 Module Responsibilities
**Per-board (`crates/matrix-rain-esp32-<board>/src/`):**
- **`bin/main.rs`**: declares `#![no_std]`, `#![no_main]`, `#![feature(alloc_error_handler)]`. Provides the chip-side implementations: an `EspClock` wrapping `esp_hal::time::Instant::now().duration_since_epoch().as_micros()` for the `Clock` trait, a `heap_stats()` fn reading `esp_alloc::HEAP.free()` / `.used()`, plus the `#[panic_handler]` and `#[alloc_error_handler]` (both stay in the binary crate per Rust's rules). Initializes `esp_hal`, sizes the heap (board-tuned: 64 KiB on the C6, 96 KiB on the CYD), logs boot diagnostics, then hands the live display to `matrix_rain_core::run(display, EspClock, Some(heap_stats))` — which never returns.
- **`board.rs`**: pin numbers, SPI clock constants, display geometry. Single source of truth for everything chip-pinout-related.
- **`display.rs`**: SPI bus + mipidsi Builder + reset pulse (or `SoftReset` if no GPIO reset is wired) + backlight enable. Returns a concrete `mipidsi::Display<...>` instance whose type the board crate aliases as `LiveDisplay`.

**Shared (`crates/matrix-rain-core/src/`):**
- **`lib.rs`**: defines `pub trait Clock { fn now_us(&self) -> u64; }` and `pub type HeapStatsFn = fn() -> (usize, usize)`. Re-exports `app::run`.
- **`app.rs`**: `pub fn run<D, C>(display: D, clock: C, heap_stats: Option<HeapStatsFn>) -> !` where `D: DrawTarget<Color = Rgb565> + Dimensions + 'static`, `C: Clock`. Builds the mousefood `EmbeddedBackend`, wraps it in a ratatui `Terminal`, constructs the `MatrixRain` widget + `MatrixRainState`, and drives the render loop with adaptive timing per §7.2. All timing is `u64` microseconds from the supplied clock — no `Duration` types, no chip-specific time imports.

## 5. Dependencies

### 5.1 Cargo.toml (sketch)
```toml
[package]
name    = "matrix-rain-esp32"
version = "0.1.0"
edition = "2021"

[dependencies]
esp-hal               = { version = "*", features = ["esp32"] }
esp-backtrace         = { version = "*", features = ["esp32", "panic-handler", "println"] }
esp-println           = { version = "*", features = ["esp32"] }
esp-alloc             = "*"
embedded-graphics     = "0.8"
embedded-hal          = "1.0"
mipidsi               = "0.8"        # or whichever display driver crate fits
display-interface-spi = "0.5"
mousefood             = "*"          # ratatui backend for embedded-graphics
ratatui               = { version = "*", default-features = false }
matrix-rain           = { version = "*", default-features = false }

[profile.release]
opt-level     = "s"
lto           = true
codegen-units = 1
debug         = false
```

Caveats:
- The `*` version markers are placeholders; pin exact versions during integration. Cargo will not accept `*` in a publishable crate, and reproducible builds need pinned versions plus a checked-in `Cargo.lock`.
- Confirm that the feature flags on `ratatui` and `matrix-rain` (especially `alloc` and `default-features`) let both crates compile in a `no_std + alloc` setup. The `default-features = false` on `ratatui` will fail the build if any transitive dependency re-enables `std`; use `cargo tree -e features` to audit.
- `embedded-hal` 1.0 broke API compatibility with 0.2. The display driver (`mipidsi`) and `esp-hal` must agree on which version they expose, or wire them up via `embedded-hal-bus` adapters.
- If a single SPI bus is later shared with a second peripheral (SD card, touch controller), wrap it in `embedded-hal-bus::spi::ExclusiveDevice` or a critical-section mutex; for the single-display case in this spec, the bus can be owned directly by the driver.

### 5.2 Toolchain
- `rust-toolchain.toml` pins the toolchain. For ESP32, that means the Espressif Xtensa Rust fork (the `esp` channel). For RISC-V variants like ESP32-C3 or ESP32-C6, stable Rust works.
- `espup` installs the toolchain. After install, `~/export-esp.sh` (or the platform equivalent) must be sourced in every shell that runs `cargo build`; on Windows, the equivalent is running `export-esp.ps1` or putting the variables in the user environment.
- `espflash` (or `cargo-espflash`) writes binaries to the chip. On Linux the user must be in the `dialout` (or `uucp`) group to access `/dev/ttyUSB*`; on macOS the CP210x or CH340 driver may need to be installed; on Windows, COM port enumeration is sensitive to which USB driver is bound.

## 6. Initialization Sequence

1. Call `esp_hal::init(...)` to set up system clocks and watchdog timers.
2. Disable the RTC and TIMG watchdogs, or arrange to feed them on a schedule. Do not leave them enabled without a feeder — the device will reboot mid-init.
3. Create a `Delay` provider for blocking waits.
4. Initialize the global heap via `esp-alloc`. **This must happen before any code that allocates — including the first `ratatui` call, the panic handler's formatting code, and any `println!` that constructs a `String`.** If a panic fires before heap init, the backtrace handler itself may double-fault.
5. Configure the SPI peripheral: 40 MHz clock, SPI mode 0, MSB-first bit order. If the display ribbon is long or the wiring is on a breadboard, start at 10 MHz and step up until the picture is stable.
6. Build an `SPIInterface` from the DC pin and the SPI bus.
7. Toggle the reset pin: drive low for at least 10 ms, then high, then wait at least 120 ms before the first command. Skipping the post-reset delay produces a panel that initializes intermittently — often working from cold boot but failing after a warm reset.
8. Construct the display driver with `mipidsi::Builder` and call `.init(&mut delay)`.
9. Turn on the backlight by driving its GPIO high. (For panels that expect a PWM signal for brightness, drive the pin from an LEDC channel instead.)
10. Clear the display to black. If the panel shows random garbage at this point, the init sequence ran but commands aren't reaching it — recheck DC and CS wiring.
11. Create `mousefood::EmbeddedBackend::new(&mut display, config)`.
12. Wrap that backend in a `ratatui::Terminal`.
13. Enter the render loop.

Failure modes at each step should print a distinct message over UART before halting (see §11), so a serial log alone is enough to localize a bring-up failure.

## 7. Render Loop

### 7.1 Pseudocode
```rust
let mut widget = MatrixRain::new(/* config */);
loop {
    terminal.draw(|frame| {
        let area = frame.area();
        frame.render_widget(&mut widget, area);
    })?;
    widget.tick();           // advance animation state
    delay.delay_ms(33u32);   // ~30 FPS — see §7.2 for the real version
}
```

Edge cases:
- If `MatrixRain` implements `Widget` by value rather than by mutable reference, either pass `widget.clone()` to `render_widget` or refactor to a `StatefulWidget` so the animation state survives between frames. Which form is correct depends on the crate's API and must be checked when wiring this up.
- `frame.area()` can be `0×0` immediately after init on some backends; guard against it and skip the draw rather than panic on a division-by-zero inside the widget.
- A `terminal.draw` error is non-recoverable in this design (the SPI bus has failed). Log and halt rather than retry in a tight loop, which would drown the UART.

### 7.2 Timing
- Use `esp_hal::timer::SystemTimer` (or equivalent) as a monotonic clock.
- Measure how long each frame takes, and pass that delta to the widget if it accepts one. Otherwise call a fixed `tick()` each iteration.
- For the per-frame sleep, compute `target_period − time_spent_rendering` and clamp to zero or above. This keeps FPS steady; sleeping a flat 33 ms would mean each frame takes `render_time + 33 ms`.
- If the previous frame ran over budget, skip a `tick()` rather than fall further behind. Cap the catch-up to one or two skips so a sustained slow patch doesn't make the animation jump.
- The monotonic timer is 64-bit on ESP32, so wraparound is not a practical concern. Still, use `wrapping_sub` (or the timer's built-in `elapsed_since`) when computing deltas so a future port to a 32-bit timer source does not silently misbehave at the ~71-minute mark.

### 7.3 Frame Buffer Strategy
- **Option A (default): direct draw.** `mousefood` writes cells straight to the display over SPI. Simplest, but slower displays may flicker, and a partially completed frame is visible during draw.
- **Option B: in-RAM framebuffer.** An RGB565 buffer for a 240×320 display is 153,600 bytes (~150 KiB). The plain ESP32 only has ~320 KiB of internal SRAM, most of which is taken by stack, heap, and `.bss`, so this only fits on chips with PSRAM (ESP32-WROVER, ESP32-S3 with PSRAM) or on smaller displays (240×240 is ~115 KiB, 128×128 is ~32 KiB). PSRAM access is slower than internal SRAM, so the bandwidth win may be smaller than expected; measure before committing.
- **Option C: dirty-region updates.** If `mousefood` reports which cells changed, push only those to the display. Preferred when supported. Worst case (every cell changes, as during a flashy effect) degrades to Option A's cost, so this is never worse than the baseline.

## 8. Widget Configuration

The `matrix-rain` widget exposes several knobs (to be confirmed against its current API during integration). The ones we expect to set:
- Character set: ASCII, katakana, or a mix.
- Colors: head color, trail color, and how the trail fades.
- Density and number of columns.
- Range of drop speeds.

Defaults aim for the classic green-on-black look. For version 1, all settings live as constants in `app.rs`. Moving them to compile-time `cfg` flags or a `config.toml` is out of scope.

Edge cases to verify during integration:
- Katakana characters require a font that includes the Unicode range U+30A0–U+30FF. If the embedded font is ASCII-only, those glyphs will render as tofu. Either ship a font that covers the range or restrict the character set at the widget level.
- If the display geometry produces fewer columns than the widget's minimum (e.g., a 128×64 OLED at an 8×8 font yields 16 columns × 8 rows), the animation may look degenerate. Pick a font size that gives at least ~20 columns.
- On a monochrome target, the color and trail-fade settings collapse to on/off; the visual effect will be much less convincing.

## 9. Memory & Performance Budget

| Resource | Budget | Notes |
|---|---|---|
| `.text` (code in flash) | < 512 KB | Conservative |
| `.data` + `.bss` (initialized + zero-initialized statics) | < 80 KB | ESP32 has ~320 KB of SRAM total; leave room for everything else |
| Stack (main task) | 8 KB | Configurable in `esp-hal`. If a panic prints a deep backtrace, the formatting code can spike well past steady-state usage — leave headroom or move panic formatting to a dedicated stack. |
| Heap | 64 KB cap | Needed because `ratatui` and `matrix-rain` allocate; see §10 |
| SPI clock | 40 MHz | Can go higher with care, lower on long wires |
| Target FPS | 20–30 | Limited by display, not CPU |

### 9.1 Measured (cmz.17, post-M4 baseline)

Captured via `llvm-size` on the release build (`riscv32imac-unknown-none-elf`):

| Section | Measured | Budget | Notes |
|---|---|---|---|
| `.text` | 578,442 B (565 KB) | < 512 KB | **~10% over the conservative budget.** Fits comfortably in C6's 4 MB flash; the bulk is ratatui + matrix-rain + mousefood + embedded-graphics-unicodefonts (defaults pulled in by `mousefood`'s `fonts` feature). DEFMT strings and soft-float ops also contribute on a riscv32imac target without F extension. Trim paths if needed: smaller font, drop more ratatui features, or build with `DEFMT_LOG=warn`. |
| `.data` | 1,884 B | — | Trivial. |
| `.bss` | 66,704 B (65 KB) | < 80 KB | Within budget. ~64 KiB is the `esp-alloc` heap reservation in reclaimed DRAM2; the remainder is `static_cell` SPI batch buffer + mousefood + other statics. |
| Heap (capacity) | 65,536 B | 64 KB | Pinned at the §9 cap. Sized via `esp_alloc::heap_allocator!(size: 65536)` in `main.rs`. |
| Heap (steady-state) | — | within ±5% across soak | Logged at boot baseline + every 30s by `app.rs` so cmz.18 (soak) can compute drift. Run the device and inspect the `heap: free=… used=…` defmt lines. |

Dynamic heap usage will land here once the soak test (cmz.18) supplies it. The §13 soak pass criterion is heap-free stable within 5% of steady-state over ≥ 8 hours.

## 10. `no_std` & Allocation Considerations

Both `ratatui` and `matrix-rain` normally rely on `alloc` types like `Vec` and `String`. To make that work here, the application will:
- Add `extern crate alloc;` at the crate root.
- Use `esp-alloc` to back the global allocator with internal SRAM (or PSRAM on ESP32-S3 / WROVER).
- Initialize the heap in `main` before any `ratatui` call runs.
- Cap the heap (e.g., 64 KB) and confirm it does not keep growing across frames.

Allocation pitfalls:
- The default OOM behavior in `no_std + alloc` is to abort. Install a custom `#[alloc_error_handler]` (or the stable replacement, depending on toolchain) that prints a clear message over UART before halting. A silent reboot on OOM is the worst outcome to debug.
- `linked-list-allocator` (which `esp-alloc` uses by default) fragments badly under frequent small alloc/free cycles of varying sizes. If a soak test shows heap usage climbing without leaking, fragmentation is the likely cause; pre-allocating widget buffers once at startup is the fix.
- The panic handler itself may allocate when formatting messages. Either keep panic messages short and free of dynamic formatting, or rely only on `panic = "abort"` plus a static "panic" indicator.

If either crate cannot be coaxed into a `no_std` build, the fallbacks are:
- A local fork built with `default-features = false`, or
- Reimplementing the matrix-rain animation directly against `embedded-graphics`, skipping `ratatui` entirely. This is an escape hatch, not the plan.

## 11. Error Handling & Diagnostics

- `esp-backtrace` installs the panic handler and prints backtraces over UART when something panics.
- `esp-println` provides `println!`-style logging at boot and on errors.
- Display initialization failures are treated as fatal: log the error and halt while blinking the onboard LED so the failure is visible without a serial console. If the onboard LED is wired to a strapping pin (true on some clones), pick a different visible GPIO.
- A short watchdog (about 1 second) is fed once per frame. Its timeout must be longer than the worst observed frame time, including the first slow frame after init, so a slow draw doesn't trigger a spurious reset. The brownout detector should remain enabled so under-voltage events produce a clear reset reason instead of looking like a panic.
- Distinguish reset reasons at boot (`ResetReason::from(...)` or equivalent) and log them. A loop of "panic → reset → panic" is much easier to diagnose when the log starts with `boot: reset reason = Panic` versus `boot: reset reason = PowerOn`.
- USB-CDC consoles (on ESP32-S3) drop the first few hundred milliseconds of UART output during enumeration. Either delay before the first banner print or rely on a marker line to know the log is intact.

## 12. Build & Flash Workflow

1. Install `rustup`, then run `espup install` to get the Espressif toolchain.
2. `cargo install espflash`.
3. Source `~/export-esp.sh` (or `export-esp.ps1` on Windows) to set the environment variables Xtensa builds need.
4. `cargo build --release --target xtensa-esp32-none-elf`.
5. `espflash flash --monitor target/xtensa-esp32-none-elf/release/matrix-rain-esp32`.
6. The expected output: UART log lines, then the matrix rain animation on the display.

Setting the build target and a runner in `.cargo/config.toml` (`target = "xtensa-esp32-none-elf"` plus `runner = "espflash flash --monitor"`) collapses steps 4 and 5 to a single `cargo run --release`.

Common workflow failures:
- "Permission denied" on `/dev/ttyUSB0` (Linux): add the user to `dialout` and log out/in. A new shell is not enough.
- "Cannot find device" after a deep sleep or bad firmware: hold the BOOT button while plugging in to force download mode, then flash.
- "Image too large" after enabling debug info: revert `[profile.release].debug` to `false`, or raise the partition table's app size.
- Flash succeeds but no output: baud rate mismatch in the monitor. `espflash` defaults to 115200; if the firmware overrode it, pass `--monitor-baud` explicitly.

## 13. Testing Strategy

- **Host smoke test**: a `cfg(feature = "host")` build swaps `mousefood` for `embedded-graphics-simulator`, so the widget renders into a desktop window. This requires gating the ESP-only dependencies behind `cfg(target_arch = "xtensa")` or behind a feature flag that conflicts with `host`, so the host build resolves cleanly. Both builds should be exercised in CI; otherwise the host shim will silently rot.
- **Device manual test**: look at the display; check the FPS counter printed over UART. Run for at least one minute to catch a frame rate that decays as the heap fragments.
- **Unit tests**: pure-logic helpers (configuration parsing, color math) run with `cargo test` on the host target.
- **Memory check**: `cargo size` (or `espflash save-image` followed by `size`), plus heap statistics from `esp-println` after the device has been running for about a minute.
- **Soak test**: leave the device running overnight (≥ 8 hours). Verify no resets in the log, FPS within 10% of the start value, and heap free-bytes within 5% of the steady-state value.
- **Thermal check**: under a sustained 30 FPS load, neither the ESP32 module nor the display regulator should be too hot to touch. If either is, drop the SPI clock or the FPS target.
- **Cold-boot vs warm-reset**: explicitly test both paths. Warm resets skip some power-up timing and are where reset-pin bugs surface.

## 14. Risks & Open Questions

| Risk | Mitigation |
|---|---|
| `ratatui` or `matrix-rain` cannot run in `no_std` | Use a local fork, or fall back to drawing directly with `embedded-graphics` (§10). |
| SPI bandwidth caps the frame rate on 240×320 | Drop resolution, use a 240×240 ST7789, or enable DMA. |
| Heap fragments after many hours of runtime | Cap allocations, run a soak test, consider switching from `linked-list-allocator` to a slab allocator. |
| Font rendering eats too much of each frame | Use a small bitmap font (8×8) embedded in flash. |
| `embedded-hal` 0.2 / 1.0 mismatch between driver and HAL | Pin matching versions; use `embedded-hal-bus` shims if unavoidable. |
| Brownout under display + backlight load | Power the display from USB 5 V through its onboard regulator instead of the ESP32 3V3 rail. |
| First boot after flash hangs at `esp_hal::init` | Watchdog left enabled with no feeder; see §6 step 2. |

Open questions (resolved during implementation, kept here for the record):

- **Does the current `mousefood` release expose a dirty-cell API?** — Not an explicit one. `mousefood` 0.5's `Backend::draw` receives only the cells ratatui marked dirty in its own Buffer diff, so the dirty-cell optimisation happens implicitly through ratatui's standard rendering path. `mousefood` also offers a `framebuffer` feature for an in-RAM pixel buffer, but it's disabled here because the 172×320 × 2 B (~110 KiB) buffer exceeds the §9 64 KiB heap cap.
- **What is the lowest `ratatui` version that builds under `no_std + alloc`?** — Not exhaustively probed. `ratatui` 0.30 builds clean on `no_std + alloc` with `default-features = false, features = ["underline-color"]`. `ratatui` 0.26 (used by `matrix-rain` 0.2) transitively pulls `itertools` 0.12 with `either/use_std`, breaking the no_std build; `matrix-rain` 0.3 bumped to ratatui 0.30 to fix this.
- **Does `matrix-rain` expose its character palette as a `const` that can be swapped out for embedded use?** — Yes. `matrix-rain` 0.3 defines `MATRIX_CHARS`, `ASCII_CHARS`, `HEX_CHARS`, and `BINARY_CHARS` as `const` slices, selected via `CharSet`. `app.rs` picks `CharSet::Ascii` because mousefood's default `FONT_6X10` is ASCII-only — see §8 for the column-count tradeoff that ruled out katakana with a 12×13 Japanese unicode font.
- **What is the maximum stable SPI clock for the specific display module + ribbon length being used?** — Not empirically probed. The Waveshare board has on-PCB wiring (no breadboard / ribbon), and the §3.2-derived `board::SPI_FREQ_HZ = 40_000_000` is left as the documented target. The bring-up uses `SPI_BREADBOARD_FREQ_HZ = 10_000_000` per §6 step 5. Stepping `display.rs` to use `SPI_FREQ_HZ` is a one-line change once someone wants to validate.
- **Is there a known-good `(esp-hal, mipidsi, embedded-hal)` version triple, or must one be found empirically?** — Empirically established and pinned in `Cargo.toml`:
  - `esp-hal` `~1.3.0` (1.3.0), with `esp-bootloader-esp-idf` 0.7, `esp-println` 0.19, `esp-alloc` 0.12 (which now needs a chip feature) and `esp-rom-sys` 0.1.6. Originally `~1.1.0` (1.1.1); bumped in Dec 2026 because `xtensa-lx-rt` < 0.24 (pulled in by esp-hal 1.1) emits a truncated `Reset` routine under rustc ≥ 1.99, so Xtensa builds never reach `main` (esp-hal PR #6497). RISC-V (C6) builds were unaffected.
  - `mipidsi` `0.10.0` — note: ships its own `mipidsi::interface::SpiInterface`, so the spec §5.1 sketch's `display-interface-spi` dependency is **not** used.
  - `embedded-hal` `1.0.0` + `embedded-hal-bus` `0.3.0` (for `ExclusiveDevice`)
  - `static_cell` `2.1.1` for the `&'static mut [u8]` pixel batch buffer mipidsi's SpiInterface requires.

## 15. Milestones

1. **M1 — Bring-up**: ESP32 boots, display clears to a known color (e.g., green). (½ day)
2. **M2 — `embedded-graphics` hello world**: draw text on the display via `mipidsi`. (½ day)
3. **M3 — `mousefood` + ratatui blank frame**: an empty `Terminal` draws a background. (1 day)
4. **M4 — Matrix rain rendering**: the widget appears on the display, animating. (1 day)
5. **M5 — Polish**: FPS counter, soak test, README, photos. (1 day)

Each milestone's exit criterion is the corresponding test in §13 passing, not just "it looked right once."

## 16. Deliverables

- The `matrix-rain-esp32` repository, with `main`, `board`, `display`, and `app` modules.
- A `README.md` covering wiring, toolchain setup, and flashing, plus a troubleshooting section seeded from §12's "Common workflow failures."
- A short demo video or photo of the running display.
- This specification document, updated as decisions are finalized — in particular, the open questions in §14 should be answered (or struck out) before M5 ships.