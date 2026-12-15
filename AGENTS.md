# AGENTS.md

Guidance for coding agents working in this repository. `CLAUDE.md` carries the same project guidance for Claude Code; keep the two in sync.

## Project

Bare-metal (`no_std`) Rust rendering of the `matrix-rain` ratatui widget on ESP32 dev boards with SPI TFT panels, via the `mousefood` ratatui backend over `embedded-graphics` and `mipidsi` panel drivers. It is a Cargo workspace:

- `crates/matrix-rain-core/` — chip-agnostic library: the render loop (`app.rs`, `run(display, clock, heap_stats) -> !`), the `Clock` trait and the `HeapStatsFn` hook. Must not depend on `esp-hal`/`esp-alloc`.
- `crates/matrix-rain-esp32-c6-lcd-1_47/` — Waveshare ESP32-C6-LCD-1.47 (RISC-V, `riscv32imac-unknown-none-elf`, 172×320 JD9853/ST7789).
- `crates/matrix-rain-esp32-2432s028r/` — ESP32-2432S028R "CYD" (Xtensa, `xtensa-esp32-none-elf`, 320×240 ILI9341).

Each board crate owns `src/bin/main.rs` (init, panic/OOM handlers, heap, hand-off to `matrix_rain_core::run`), `board.rs` (pinout, SPI config, panel geometry) and `display.rs` (SPI + `mipidsi` init). See `README.md` for user-facing setup and `docs/001-spec.md` for the full design. Use `bd` for task tracking (see below).

## Toolchain

`rust-toolchain.toml` pins `channel = "esp"` (the Espressif Rust fork from `espup install`); one channel covers both the Xtensa and RISC-V targets. Stable won't work: the board crates use `#![feature(alloc_error_handler)]` and `build-std`. `~/export-esp.sh` must be sourced before building the Xtensa (CYD) crate — it puts `xtensa-esp-elf-gcc` on `PATH`. Install steps, including Fedora Atomic notes, are in `README.md`.

## Build / flash / run

Target, runner, `build-std = ["alloc", "core"]` and `DEFMT_LOG` live in each **board crate's** `.cargo/config.toml`, and cargo only reads it when invoked from inside that directory. So:

- **From a board crate directory** (`cd crates/<board>`): `cargo build [--release]`, `cargo clippy --release`, `cargo run --release` (builds, flashes and opens the defmt monitor via `espflash flash --monitor --chip <chip> --log-format defmt`). Don't pass `--target`; the config sets it.
- **From the workspace root**: `cargo build` / `cargo clippy` only cover `matrix-rain-core`, built for the host (`default-members` in the root `Cargo.toml`). Never use `--workspace` or `-p <board>` from the root: the boards target different triples, and building them together unifies `esp-hal`'s `esp32` + `esp32c6` chip features, which fails with E0428 errors in `esp-metadata-generated`.
- Profiles live only in the root `Cargo.toml` (cargo ignores member profiles). `[profile.dev]` uses `opt-level = "s"` because unoptimized builds don't fit the chip; release is fat LTO with one codegen unit.
- Clippy must pass with the `#![deny(...)]` lints in each `main.rs` (notably `clippy::mem_forget` and `clippy::large_stack_frames`); the root `.clippy.toml` sets `stack-size-threshold = 1024`.
- `DEFMT_LOG` defaults to `info`; override per invocation (`DEFMT_LOG=debug cargo run --release`).
- Quality gate for a change: root `cargo clippy`, plus `cargo clippy --release` and `cargo build --release` in each board crate the change touches (both, for changes to `matrix-rain-core`).

There are no unit tests. `cargo test` inside a board crate cross-compiles and is useless; at the root it only touches the core crate, which has none. The spec proposes a `host` feature swapping in `embedded-graphics-simulator` if host-side tests get added.

## Architecture notes that aren't obvious from the code

- **Heap is mandatory and order-sensitive.** `ratatui` and `matrix-rain` allocate, so `esp_alloc::heap_allocator!` runs right after `esp_hal::init` in each `main.rs`, before anything that allocates. Keep that order. Heap sizes are limited by the `#[esp_hal::ram(reclaimed)]` region: 64 KiB on the C6 (~73 KiB overflows `dram2_seg`), 96 KiB on the CYD.
- **`fn main() -> !`** — never refactor it to return. The panic and `#[alloc_error_handler]` handlers are hand-written (no `esp-backtrace`); keep them minimal and avoid dynamic formatting (allocating in the panic path can double-fault).
- **`esp_bootloader_esp_idf::esp_app_desc!()` is required** in each board's `main.rs`; without it the ESP-IDF second-stage bootloader silently rejects the image.
- **`build.rs` doubles as a linker error-handler script**, Xtensa only. On `xtensa-*` it passes `--error-handling-script` so the linker calls back with `undefined-symbol <name>` and `linker_be_nice` prints hints (`_defmt_*`, `_stack_start`, `esp_rtos_*`, `malloc`/`free`, …). RISC-V links with `rust-lld`, which rejects that flag, so it's skipped there. Likewise only the CYD's `.cargo/config.toml` passes `-C link-arg=-nostartfiles` (needed by the Xtensa gcc wrapper, rejected by `rust-lld`).
- **Board specifics stay in the board crate.** Pinout/SPI/geometry go in `board.rs` so swapping panels touches one file; panel init (reset timing, color inversion, rotation) goes in `display.rs`. The CYD's LCD reset is tied to EN, so it uses `mipidsi`'s `SoftReset` path.
- **Render loop timing** (`matrix-rain-core/src/app.rs`): ~30 fps target; it waits `FRAME_PERIOD_US − render_time` rather than a flat delay, and after an over-budget frame it skips at most `MAX_CATCHUP_SKIPS` `tick()`s. `esp_hal::init` disables all watchdogs; if one is ever enabled, feed it at least once per frame with a timeout above the worst observed frame time.
- **No framebuffer.** `mousefood`'s `framebuffer` feature stays off: it would allocate width×height×pixel (110+ KiB for either panel), which doesn't fit. Rendering is direct-draw over SPI; an in-RAM framebuffer is only realistic on PSRAM parts or small panels.


<!-- BEGIN BEADS INTEGRATION v:1 profile:minimal hash:ca08a54f -->
## Beads Issue Tracker

This project uses **bd (beads)** for issue tracking. Run `bd prime` to see full workflow context and commands.

### Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work
bd close <id>         # Complete work
```

### Rules

- Use `bd` for ALL task tracking — do NOT use TodoWrite, TaskCreate, or markdown TODO lists
- Run `bd prime` for detailed command reference and session close protocol
- Use `bd remember` for persistent knowledge — do NOT use MEMORY.md files

## Session Completion

**When ending a work session**, you MUST complete ALL steps below. Work is NOT complete until `git push` succeeds.

**MANDATORY WORKFLOW:**

1. **File issues for remaining work** - Create issues for anything that needs follow-up
2. **Run quality gates** (if code changed) - Tests, linters, builds
3. **Update issue status** - Close finished work, update in-progress items
4. **PUSH TO REMOTE** - This is MANDATORY:
   ```bash
   git pull --rebase
   bd dolt push
   git push
   git status  # MUST show "up to date with origin"
   ```
5. **Clean up** - Clear stashes, prune remote branches
6. **Verify** - All changes committed AND pushed
7. **Hand off** - Provide context for next session

**CRITICAL RULES:**
- Work is NOT complete until `git push` succeeds
- NEVER stop before pushing - that leaves work stranded locally
- NEVER say "ready to push when you are" - YOU must push
- If push fails, resolve and retry until it succeeds
<!-- END BEADS INTEGRATION -->
