# matrix-rain-esp32

Bare-metal Rust rendering of the [`matrix-rain`](https://crates.io/crates/matrix-rain) ratatui widget on an ESP32-C6, driven through the [`mousefood`](https://crates.io/crates/mousefood) ratatui-to-`embedded-graphics` backend.

The full design lives in [`docs/001-spec.md`](docs/001-spec.md); this README covers what a fresh contributor needs to flash a device and see the picture.

## Hardware

| Part | Notes |
|---|---|
| **Board** | [Waveshare ESP32-C6-LCD-1.47](https://www.waveshare.com/wiki/ESP32-C6-LCD-1.47) — integrated 1.47" 172×320 IPS panel. |
| **Panel** | The Waveshare board ships with a JD9853 controller, which is command-compatible with the ST7789. `mipidsi`'s `ST7789` model drives it without a custom driver; `display.rs` enables `ColorInversion::Inverted` to match the panel's normal-mode polarity. |
| **Cable** | USB-C for power + flashing + the USB-Serial-JTAG console. The board exposes the C6's native USB-JTAG on GPIO12/13 — those pins are reserved in `board.rs`. |

Pin assignments are fixed on the Waveshare PCB and documented in `src/board.rs`: MOSI=GPIO6, SCK=GPIO7, CS=GPIO14, DC=GPIO15, RST=GPIO21, BL=GPIO22.

## Toolchain

ESP32-C6 is RISC-V (`riscv32imac-unknown-none-elf`), but the build still uses the Espressif `esp` toolchain channel — `[unstable] build-std = ["alloc", "core"]` in `.cargo/config.toml` needs `rust-src`, which the `esp` channel includes, and the `#[alloc_error_handler]` attribute used by `main.rs` is unstable. Stable rustc with `rustup component add rust-src` would also work for `build-std` but not for `alloc_error_handler`.

```bash
# One-time setup
cargo install espup espflash
espup install
source ~/export-esp.sh   # adds this to every shell that builds; sourcing in .zshrc/.bashrc is fine

# Per project (auto via rust-toolchain.toml)
rustup show              # confirms "esp" channel is active in this directory
```

## Build, flash, run

```bash
cargo run --release      # builds, flashes, and opens the defmt-formatted serial monitor
```

The runner is preconfigured in `.cargo/config.toml`:

```
espflash flash --monitor --chip esp32c6 --log-format defmt
```

`cargo check` / `cargo clippy` are fast iteration without flashing. `cargo build --release` produces `target/riscv32imac-unknown-none-elf/release/matrix-rain-esp32`.

## Expected output

Serial console:

```
boot: reset reason = ChipPowerOn
boot: watchdogs disabled by esp_hal::init; brownout detector enabled
display: configuring SPI2 at 10000000 Hz
display: configuring CS/DC/RST/BL pins
display: wrapping SPI bus in ExclusiveDevice
display: running mipidsi ST7789 init (reset pulse + DCS sequence)
display: clearing to black
display: backlight on
display: ready (172x320)
app: building mousefood EmbeddedBackend
app: building ratatui Terminal
heap: free=… used=… (baseline before render loop)
app: entering render loop (matrix-rain ASCII, target fps=30)
fps=29
heap: free=… used=…    (every 30 s)
```

Panel: green ASCII characters cascading down the 172×320 portrait-orientation display at ~30 fps. Per-step `display:` log lines pinpoint failures during bring-up — if the trace stops at one of them, that step is what failed.

## Troubleshooting

**`espflash::chip_mismatch`** — the chip espflash detected on the USB port doesn't match `--chip esp32c6` in `.cargo/config.toml`. Either you have a different ESP32 variant on hand or the wrong board is plugged in.

**Linker error: `unknown argument '-nostartfiles'` or `--error-handling-script`** — both are Xtensa-GCC-specific flags. The build is targeting RISC-V, where `rust-lld` is the linker. The current `build.rs` already gates the second one behind `target.starts_with("xtensa-")`; if the first reappears, check `.cargo/config.toml` for a stale `rustflags = ["-C", "link-arg=-nostartfiles"]`.

**Linker error: ``region `dram2_seg' overflowed by N bytes``** — the `esp-alloc` heap is too large for the C6's reclaimed DRAM2 region. The cap in `main.rs` is `65_536` bytes (the spec §9 target); growing past ~73 KiB overflows. If the heap really does need to grow, move the buffer to a different RAM region with a different `#[esp_hal::ram(…)]` placement.

**`panicked at …alloc.rs`** during `EmbeddedBackend::new` — `mousefood`'s `framebuffer` feature is allocating `width × height × sizeof(C)` bytes (~110 KiB for our 172×320 panel) and the 64 KiB heap can't hold it. The `framebuffer` feature is deliberately off in `Cargo.toml`; if it's back on, expect this. Spec §7.3 Option A (direct draw, no framebuffer) is the design default.

**Panel shows wrong colors / a photo-negative** — `display.rs` sets `ColorInversion::Inverted`. JD9853 panels usually need this on; if yours doesn't, flip to `ColorInversion::Normal`.

**Panel stays dark, no `display:` log line after `running mipidsi ST7789 init`** — most likely DC or CS miswired (spec §6 step 10). The Waveshare board has fixed wiring so this should not happen unless someone edited `board.rs`. Recheck pin assignments against the Waveshare wiki.

**Boot loops with `boot: reset reason = SysBrownOut`** — under-voltage. Try a different USB cable or a powered hub. Some USB-C cables are charge-only and don't carry data, and some hosts can't supply enough current for the backlight + radio.

**`Permission denied` opening serial port (Linux)** — add your user to the `dialout` group and log out / log back in (a new shell isn't enough).

**`Cannot find device` on flash** — hold the BOOT button while plugging in to force download mode, then re-run `cargo run --release`.

## Project layout

```
src/
├── bin/main.rs   # startup, heap init, boot diagnostics, hand off to app::run
├── board.rs      # Waveshare pinout + display geometry constants
├── display.rs    # SPI2 + mipidsi ST7789 init + per-step defmt logging
├── app.rs        # mousefood EmbeddedBackend + ratatui Terminal + render loop + FPS/heap logging
└── lib.rs        # module roots
build.rs          # gates the GCC-specific linker hint script to xtensa targets
docs/             # specification + design history
.beads/           # bd issue tracker (run `bd ready` for available work)
```

## See also

- [`docs/001-spec.md`](docs/001-spec.md) — full specification, design decisions, memory and timing budgets.
- [`CLAUDE.md`](CLAUDE.md) / [`AGENTS.md`](AGENTS.md) — agent-facing build notes and the `bd` issue-tracking workflow.
