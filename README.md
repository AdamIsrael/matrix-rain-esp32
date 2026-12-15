# matrix-rain-esp32

Bare-metal Rust rendering of the [`matrix-rain`](https://crates.io/crates/matrix-rain) ratatui widget on assorted ESP32 dev boards, driven through the [`mousefood`](https://crates.io/crates/mousefood) ratatui-to-`embedded-graphics` backend.

The full design lives in [`docs/001-spec.md`](docs/001-spec.md); this README covers what a fresh contributor needs to flash either supported board and see the picture.

## Workspace shape

```
matrix-rain-esp32/
├── Cargo.toml                                   # [workspace] + [profile.*]
├── crates/
│   ├── matrix-rain-core/                        # chip-agnostic render loop
│   ├── matrix-rain-esp32-c6-lcd-1_47/           # Waveshare C6 + 172×320 ST7789/JD9853
│   └── matrix-rain-esp32-2432s028r/             # CYD ESP32 + 320×240 ILI9341
├── docs/                                        # specification + design history
├── README.md
└── .beads/                                      # bd issue tracker (run `bd ready`)
```

`matrix-rain-core` owns everything that doesn't depend on the chip: the render loop, FPS counter, heap-stats hook, matrix-rain widget orchestration. Each board crate owns its own chip + pinout + display init and hands a live `embedded_graphics` draw target to `matrix_rain_core::run`.

## Supported boards

| Board | Chip | Panel | Crate |
|---|---|---|---|
| [Waveshare ESP32-C6-LCD-1.47](https://www.waveshare.com/wiki/ESP32-C6-LCD-1.47) | ESP32-C6 (RISC-V `rv32imac`) | 1.47" 172×320 IPS, ST7789-compatible JD9853 | `crates/matrix-rain-esp32-c6-lcd-1_47/` |
| ESP32-2432S028R "Cheap Yellow Display" | ESP32 (Xtensa LX6) | 2.8" 320×240 IPS, ILI9341 | `crates/matrix-rain-esp32-2432s028r/` |

Pin assignments are fixed by each board's PCB and documented in that board crate's `src/board.rs`. The C6 uses `mipidsi`'s `ST7789` model (the JD9853 is command-compatible with `ColorInversion::Inverted`); the CYD uses `mipidsi`'s `ILI9341Rgb565` model with `Rotation::Deg90` for landscape and the `SoftReset` path because the LCD reset line is wired to the chip's EN pin.

## Toolchain

The build uses the Espressif `esp` toolchain channel (pinned in `rust-toolchain.toml`). One channel covers both targets:

- ESP32-C6 → `riscv32imac-unknown-none-elf` (RISC-V, linked with `rust-lld`)
- ESP32 → `xtensa-esp32-none-elf` (Xtensa, linked with `xtensa-esp-elf-gcc`)

`[unstable] build-std = ["alloc", "core"]` in each board's `.cargo/config.toml` needs `rust-src`, which the `esp` channel includes. The `#[alloc_error_handler]` attribute used in each board's `main.rs` is unstable, so stable rustc won't work even with `rustup component add rust-src`.

### Installing the toolchain

Prerequisites: `rustup` (from [rustup.rs](https://rustup.rs)), plus the `libudev` development files, which `espflash` needs to build (it talks to the serial port).

**Run these from outside the repo** (e.g. `cd ~`). `rust-toolchain.toml` pins `channel = "esp"`; until that toolchain exists, *every* `cargo` invocation inside the repo fails with `custom toolchain 'esp' ... is not installed` — including `cargo install`.

```bash
cd ~

# 1. Install espup (toolchain installer) and espflash (flasher + serial monitor).
#    Needs libudev headers — see the distro notes below if this fails on libudev.
cargo install espup espflash --locked

# 2. Install the Espressif toolchain: the `esp` rustc fork (Xtensa + RISC-V),
#    rust-src, the Xtensa GCC linker, and LLVM/libclang. Writes ~/export-esp.sh.
espup install

# 3. Load the toolchain env (PATH to xtensa-esp-elf-gcc, LIBCLANG_PATH) now
#    and in every future shell.
. ~/export-esp.sh
echo '[ -f ~/export-esp.sh ] && . ~/export-esp.sh' >> ~/.bashrc   # or ~/.zshrc
```

Getting the `libudev` headers:

- **Debian/Ubuntu:** `sudo apt install libudev-dev pkg-config`
- **Fedora (mutable):** `sudo dnf install systemd-devel pkgconf-pkg-config`
- **Fedora Atomic (Silverblue, Bluefin, Aurora, …):** skip layering packages and use Homebrew's keg-only `systemd`, pointing `pkg-config` at it just for the install. Note `brew info systemd` lists two separate `export PKG_CONFIG_PATH=` lines — the second clobbers the first, so join them with `:`:

  ```bash
  brew install systemd   # often already present as a dependency
  PKG_CONFIG_PATH=$(brew --prefix)/opt/systemd/lib/pkgconfig:$(brew --prefix)/opt/systemd/share/pkgconfig \
    cargo install espup espflash --locked
  ```

### Verifying

```bash
cd path/to/matrix-rain-esp32
rustup show active-toolchain     # should report "esp", overridden by rust-toolchain.toml
espflash --version

# Both boards should build without hardware attached
(cd crates/matrix-rain-esp32-2432s028r && cargo build --release)
(cd crates/matrix-rain-esp32-c6-lcd-1_47 && cargo build --release)
```

### Serial port access (Linux)

Flashing needs read/write access to `/dev/ttyUSB*` / `/dev/ttyACM*`, which the `dialout` group grants:

```bash
sudo usermod -aG dialout $USER
# log out and back in — a new shell isn't enough
```

On Fedora Atomic desktops, `dialout` is only defined in `/usr/lib/group`, so `usermod` can't find it. Copy the entry into `/etc/group` first:

```bash
grep -E '^dialout:' /usr/lib/group | sudo tee -a /etc/group
sudo usermod -aG dialout $USER
```

## Build, flash, run

Each board crate has its own `.cargo/config.toml` setting target + espflash runner. **You have to `cd` into the board crate's directory** for cargo to pick that config up — invoking `cargo build` from the workspace root only builds the chip-agnostic `matrix-rain-core` crate for the host (see Troubleshooting).

```bash
# Waveshare C6 board
cd crates/matrix-rain-esp32-c6-lcd-1_47
cargo run --release

# ESP32-2432S028R "CYD"
cd crates/matrix-rain-esp32-2432s028r
cargo run --release
```

`cargo run --release` builds, flashes, and opens the defmt-formatted serial monitor. The runner for each crate is preconfigured:

```
# C6
espflash flash --monitor --chip esp32c6 --log-format defmt

# CYD
espflash flash --monitor --chip esp32 --log-format defmt
```

`cargo check` / `cargo clippy --release` from inside a board crate are fast iteration paths without flashing. The release binary lands at `target/<triple>/release/<crate-name>` at the **workspace root** (cargo always uses a single target dir per workspace).

## Expected output

```
boot: reset reason = ChipPowerOn
boot: watchdogs disabled by esp_hal::init; brownout detector enabled
display: configuring SPI2 (HSPI) at 40000000 Hz       # CYD; C6 says SPI2 at 10000000 Hz
display: configuring CS/DC/BL pins (no GPIO reset on this board)   # CYD wording
display: wrapping SPI bus in ExclusiveDevice
display: running mipidsi ILI9341 init (SoftReset path + DCS sequence)
display: clearing to black
display: backlight on
display: ready (320x240)                              # CYD; C6 shows (172x320)
app: building mousefood EmbeddedBackend
app: building ratatui Terminal
heap: free=… used=… (baseline before render loop)
app: entering render loop (matrix-rain ASCII, target fps=30)
fps=30
heap: free=… used=…    (every 30 s)
```

Both boards: green ASCII characters cascading down the display at ~30 fps. The per-step `display:` lines pinpoint failures during bring-up — if the trace stops at one of them, that step is what failed.

Steady-state numbers, for reference:

| | C6 (Waveshare) | CYD |
|---|---|---|
| SPI clock | 10 MHz | 40 MHz |
| Heap cap | 64 KiB | 96 KiB |
| Heap baseline (free) | 11,552 B | 23,264 B |
| Heap steady (free) | 7,472 B | (similar headroom) |
| fps | 30 | 30 |

## Troubleshooting

**`error: custom toolchain 'esp' specified in override file ... is not installed`** — `espup install` hasn't been run yet (or failed). Run the [install steps](#installing-the-toolchain) from outside the repo.

**`failed to find tool "xtensa-esp32-elf-gcc"` / linker not found on the CYD build** — `~/export-esp.sh` isn't sourced in this shell. `. ~/export-esp.sh` and retry.

**`cargo install espflash` fails in `libudev-sys` (`pkg-config` can't find `libudev`)** — the `libudev` dev files are missing or `PKG_CONFIG_PATH` doesn't point at them. See the distro notes under [Installing the toolchain](#installing-the-toolchain).

**`espflash::chip_mismatch`** — the chip espflash detected doesn't match `--chip ...` in the board's `.cargo/config.toml`. You're either inside the wrong board's crate, or you have a different ESP32 variant plugged in. Unplug the other board and retry.

**`cargo build` from the workspace root only builds `matrix-rain-core`** — by design: `default-members` limits root builds to the chip-agnostic core, compiled for the host as a quick sanity check. `.cargo/config.toml` (target, `build-std`, runner) lives per-board, so `cd crates/<board>` to build or flash a board. Don't use `cargo build --workspace` or `-p <board>` from the root: it builds for the host, and building both boards at once unifies their `esp-hal` chip features, which fails in `esp-metadata-generated` with `error[E0428]: the name ... is defined multiple times`.

**Linker error: `unknown argument '-nostartfiles'`** — that flag is Xtensa-`gcc`-specific. If you see it on a RISC-V build, check that you `cd`'d into the C6 crate (which doesn't set it). RISC-V's `rust-lld` rejects it; Xtensa's `gcc` requires it.

**Linker error: ``region `dram2_seg' overflowed by N bytes``** — the `esp-alloc` heap is too large for that chip's reclaimed DRAM region. C6 caps at 64 KiB (max ~73 KiB before overflow); ESP32 has more room and the CYD starts at 96 KiB. If a future change needs a bigger heap, move the buffer to a different RAM region via a different `#[esp_hal::ram(…)]` placement.

**`panicked at …alloc.rs`** during `EmbeddedBackend::new` — `mousefood`'s `framebuffer` feature is allocating `width × height × sizeof(C)` bytes (110+ KiB for either panel) which won't fit. The feature is deliberately off in each board's `Cargo.toml`; if it's back on, expect this. Spec §7.3 Option A (direct draw) is the design default.

**Panel shows wrong colors / a photo-negative** — see the relevant `display.rs`. The C6 sets `ColorInversion::Inverted` (JD9853 panels usually need it); the CYD doesn't (ILI9341 is correct in normal mode by default). Flip the inversion if your panel's polarity disagrees.

**Panel renders but the rain stutters or flickers** — likely SPI bandwidth. The CYD started at 10 MHz and visibly stuttered on full-row redraws; bumping to 40 MHz (matching `board::SPI_FREQ_HZ`) quarters the per-frame SPI time and eliminates the problem. If the picture goes unstable at higher clocks, swap `SPI_FREQ_HZ` back to `SPI_BREADBOARD_FREQ_HZ` in that board's `display.rs`.

**Panel stays dark, no `display:` log line after `running mipidsi ... init`** — usually DC or CS miswired (spec §6 step 10). Both supported boards have fixed wiring on the PCB, so this shouldn't happen unless `board.rs` was edited. Recheck pin assignments against the board's schematic.

**CYD boot-loops with `rst:0x10 (RTCWDT_RTC_RESET)` every ~9 s and no app log lines at all** — the app never reaches `main`. Known cause: `xtensa-lx-rt` older than 0.24 built with esp rustc ≥ 1.99 emits a truncated `Reset` routine (esp-hal PR #6497). The workspace pins esp-hal 1.3 / xtensa-lx-rt 0.24, which fixes it; if you see this, check `Cargo.lock` hasn't been downgraded. Xtensa-only; the C6 is unaffected.

**`E (…) boot: Image contains multiple DROM segments. Only the last one will be mapped.`** on the CYD — harmless. esp-hal's `.rodata_merge` alignment padding ends up `NOBITS` under GNU ld, so espflash emits the app descriptor and `.rodata` as two segments, but both map to the same flash page and the app runs normally.

**Boot loops with `boot: reset reason = SysBrownOut`** — under-voltage. Try a different USB cable or a powered hub. Some USB-C cables are charge-only and don't carry data, and some hosts can't supply enough current for the backlight.

**`Permission denied` opening serial port (Linux)** — add your user to the `dialout` group and log out / log back in (a new shell isn't enough). See [Serial port access](#serial-port-access-linux) for the Fedora Atomic quirk.

**`Cannot find device` on flash** — hold the BOOT button while plugging in to force download mode, then re-run `cargo run --release`.

**`espflash monitor` reattach freezes the firmware (C6 only)** — the C6's USB-Serial-JTAG sink deadlocks the firmware when a fresh `espflash monitor` attaches to a running device. Easiest workaround: only run `cargo run --release` (which attaches the monitor as part of the flash), don't reattach a standalone monitor afterward. The CYD's USB-UART bridge doesn't have this problem.

## Project layout (per board)

```
crates/<board>/
├── Cargo.toml      # esp-hal with the right chip feature; matrix-rain-core path dep
├── .cargo/         # target triple + espflash runner + DEFMT_LOG
├── build.rs        # defmt.x + linkall.x link args; xtensa-only error-handling-script hook
└── src/
    ├── bin/main.rs # peripheral init, boot diagnostics, EspClock + heap_stats, hand-off
    ├── board.rs    # pinout + display geometry constants
    ├── display.rs  # SPI + mipidsi init + per-step defmt logging
    └── lib.rs      # module roots
```

```
crates/matrix-rain-core/
├── Cargo.toml      # no esp-hal; ratatui + matrix-rain + mousefood + embedded-graphics
└── src/
    ├── lib.rs      # Clock trait, HeapStatsFn alias, run re-export
    └── app.rs      # the chip-agnostic render loop
```

## See also

- [`docs/001-spec.md`](docs/001-spec.md) — full specification, design decisions, memory and timing budgets, history of the open-question resolutions.
- [`CLAUDE.md`](CLAUDE.md) / [`AGENTS.md`](AGENTS.md) — agent-facing build notes and the `bd` issue-tracking workflow.
