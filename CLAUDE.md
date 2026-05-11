# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

ESP32 bare-metal Rust application that will render the `matrix-rain` ratatui widget on an SPI TFT display via the `mousefood` ratatui backend over `embedded-graphics`. The repo currently holds the generator-created skeleton — the actual display stack (board/display/app modules, mousefood + ratatui + matrix-rain integration) is unimplemented. See `docs/001-spec.md` for the full design; `AGENTS.md` says to use `bd` for task tracking.

## Toolchain

This crate targets `xtensa-esp32-none-elf`, which requires the Espressif Xtensa Rust fork (not stable Rust). `rust-toolchain.toml` pins `channel = "esp"`, so `espup install` must have been run and `~/export-esp.sh` sourced in the shell before any `cargo` invocation. `.cargo/config.toml` sets the target, runner, and `build-std = ["alloc", "core"]` — there is no host target by default, so `cargo build` is already a cross-compile.

## Build / flash / run

- `cargo build` — debug build. `[profile.dev]` already pins `opt-level = "s"` because the default debug profile is too large for the chip.
- `cargo build --release` — release build (LTO fat, single codegen unit).
- `cargo run` (or `cargo run --release`) — builds, flashes, and opens a defmt-formatted serial monitor via the configured runner: `espflash flash --monitor --chip esp32 --log-format defmt`. The runner already knows the chip; do not pass `--target` manually.
- `cargo check` / `cargo clippy` — fast iteration without flashing. Clippy must pass with the in-tree `#![deny(...)]` lints (notably `clippy::mem_forget` and `clippy::large_stack_frames`); `.clippy.toml` raises `stack-size-threshold` to 1024.
- `DEFMT_LOG` is preset to `info` in `.cargo/config.toml`; override per invocation (`DEFMT_LOG=debug cargo run`) to widen logging.

There are no host-runnable unit tests in this crate (the lib is empty, `#![no_std]`). `cargo test` will try to cross-compile to xtensa and is not useful here. If host-side tests get added later, the spec proposes a `host` feature that swaps `mousefood` for `embedded-graphics-simulator`.

## Architecture notes that aren't obvious from the code

- **Heap is mandatory and order-sensitive.** `ratatui` and `matrix-rain` allocate, so `esp_alloc::heap_allocator!` must run before any code that allocates — including panic-formatting and any `ratatui` call. The current `main.rs` already initializes the heap immediately after `esp_hal::init`; preserve that ordering when adding modules.
- **`#[main]` never returns.** `fn main() -> !` is required; do not refactor it to return a `Result`. The panic handler is hand-written (see `src/bin/main.rs`) rather than pulled from `esp-backtrace` — keep it minimal and avoid dynamic formatting in it (allocation inside the panic path can double-fault).
- **`esp_bootloader_esp_idf::esp_app_desc!()` is required.** Removing it produces a binary the ESP-IDF second-stage bootloader rejects silently.
- **`build.rs` doubles as a linker error-handler script.** Cargo invokes the same binary with `undefined-symbol <name>` arguments; the `linker_be_nice` branch prints hints for common missing-symbol failures (`_defmt_*`, `_stack_start`, `esp_rtos_*`, `malloc`/`free`, etc.). When adding link-time deps, check whether a new hint belongs there.
- **Pinout, SPI config, and display dimensions belong in a single `board.rs`** per the spec, so swapping displays touches one file. Likewise, `display.rs` owns driver setup (with the >10 ms reset-low / >120 ms post-reset delays the panel needs), and `app.rs` owns the ratatui Terminal + render loop.
- **Render loop timing**: target 20–30 FPS, compute the per-frame sleep as `target_period − render_time` (not a flat delay), and cap catch-up to 1–2 skipped `tick()`s after a slow frame. Watchdog feed must run at least once per frame and the timeout must exceed worst observed frame time.
- **Frame buffer**: plain ESP32 SRAM (~320 KB) cannot hold a 240×320 RGB565 framebuffer (~150 KB) once stack/heap/.bss are accounted for. Direct-draw is the default; an in-RAM framebuffer is only realistic on WROVER/S3 with PSRAM, or on smaller panels.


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
