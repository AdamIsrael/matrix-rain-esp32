//! ratatui `Terminal` orchestration on top of the mousefood `EmbeddedBackend`.
//!
//! Spec §4.3 + §6 steps 11–13 + §7 + §8. Owns the render loop.
//! `MatrixRain` is driven manually via `state.tick()` because `matrix-rain`
//! 0.3's no_std build skips its wall-clock advance — that's gated behind the
//! `std` feature, which we don't enable.
//!
//! All timing is integer microseconds derived from the caller-supplied
//! [`Clock`], so there's no dependency on `esp_hal::time::Duration` or any
//! other chip-specific time type.

use defmt::{error, info};
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::Dimensions;
use embedded_graphics::pixelcolor::Rgb565;
use matrix_rain::{CharSet, MatrixConfig, MatrixRain, MatrixRainState};
use mousefood::{EmbeddedBackend, EmbeddedBackendConfig};
use ratatui::Terminal;
use ratatui::widgets::StatefulWidget;

use crate::{Clock, HeapStatsFn};

/// Seed for the deterministic RNG. Fixed for now; a board can supply variety
/// by adding an `esp_hal::rng` call before calling [`run`] and seeding the
/// state externally (would require widening this API).
const RNG_SEED: u64 = 0xDEAD_BEEF_CAFE_F00D;

/// Target frame period — 33 ms ≈ 30 fps (spec §1.2, §7.2).
pub const FRAME_PERIOD_US: u64 = 33_000;

/// Cap on consecutive ticks we'll skip after an over-budget frame (spec §7.2:
/// "Cap the catch-up to one or two skips so a sustained slow patch doesn't
/// make the animation jump.").
pub const MAX_CATCHUP_SKIPS: u32 = 2;

/// How often to emit the rolling-average FPS line over defmt (spec §13).
pub const FPS_LOG_INTERVAL_US: u64 = 1_000_000;

/// How often to emit a heap snapshot (free/used) over defmt. Soak-test
/// validation (spec §13) compares first vs last samples — drift over 5% of
/// steady-state free is a fail.
pub const HEAP_LOG_INTERVAL_US: u64 = 30_000_000;

/// Wrap `display` in a mousefood `EmbeddedBackend`, hand the backend to a
/// ratatui `Terminal`, and drive the matrix-rain widget forever.
///
/// `clock` supplies the monotonic microsecond timestamps the loop needs for
/// per-frame budgeting, the FPS counter, and the heap-snapshot cadence.
///
/// `heap_stats` is the board's optional accessor for its allocator's free /
/// used bytes. Passing `None` silences the periodic `heap:` log line.
///
/// Fatal errors (terminal construction, frame draw) halt rather than retry —
/// retrying a broken SPI bus in a tight loop would drown the UART (spec §7.1).
pub fn run<D, C>(mut display: D, clock: C, heap_stats: Option<HeapStatsFn>) -> !
where
    D: DrawTarget<Color = Rgb565> + Dimensions + 'static,
    C: Clock,
{
    info!("app: building mousefood EmbeddedBackend");
    let backend = EmbeddedBackend::new(&mut display, EmbeddedBackendConfig::default());

    info!("app: building ratatui Terminal");
    let mut terminal = match Terminal::new(backend) {
        Ok(t) => t,
        Err(_) => {
            error!("app: Terminal::new failed");
            halt();
        }
    };

    // ASCII charset: mousefood's default font is `FONT_6X10`, ASCII-only.
    // The Matrix charset (default) is katakana; without a unicode font those
    // glyphs render as tofu (spec §8). A 12x13 Japanese font from
    // embedded-graphics-unicodefonts would cover them but drop column count
    // on a narrow panel under §8's ~20-column floor.
    let cfg = match MatrixConfig::builder().charset(CharSet::Ascii).build() {
        Ok(c) => c,
        Err(_) => {
            error!("app: MatrixConfig build failed");
            halt();
        }
    };
    let mut state = MatrixRainState::with_seed(RNG_SEED);

    if let Some(stats) = heap_stats {
        let (free, used) = stats();
        info!(
            "heap: free={} used={} (baseline before render loop)",
            free, used
        );
    }
    info!(
        "app: entering render loop (matrix-rain ASCII, target fps={})",
        cfg.fps
    );

    let mut catchup_owed: u32 = 0;
    let mut fps_window_start = clock.now_us();
    let mut fps_window_frames: u32 = 0;
    let mut heap_log_last = clock.now_us();
    loop {
        let frame_start = clock.now_us();

        // matrix-rain 0.3 no_std build does not advance state inside its
        // StatefulWidget::render; the caller must tick(). Skip the tick if
        // we owe a catch-up from an over-budget previous frame.
        if catchup_owed == 0 {
            state.tick();
        } else {
            catchup_owed -= 1;
        }

        if terminal
            .draw(|frame| {
                let area = frame.area();
                MatrixRain::new(&cfg).render(area, frame.buffer_mut(), &mut state);
            })
            .is_err()
        {
            error!("app: terminal.draw failed");
            halt();
        }

        // §7.2: sleep target − render_time, clamped ≥0. If the frame went
        // over budget, record a catch-up skip instead of falling further
        // behind on subsequent frames.
        let render_time_us = clock.now_us() - frame_start;
        if render_time_us < FRAME_PERIOD_US {
            let sleep_until = frame_start + FRAME_PERIOD_US;
            while clock.now_us() < sleep_until {}
        } else if catchup_owed < MAX_CATCHUP_SKIPS {
            catchup_owed += 1;
        }

        // §13: emit rolling-average FPS once per second.
        fps_window_frames += 1;
        let fps_window_elapsed_us = clock.now_us() - fps_window_start;
        if fps_window_elapsed_us >= FPS_LOG_INTERVAL_US {
            if let Some(fps) =
                (u64::from(fps_window_frames) * 1_000_000).checked_div(fps_window_elapsed_us)
            {
                info!("fps={}", fps);
            }
            fps_window_start = clock.now_us();
            fps_window_frames = 0;
        }

        // Heap snapshot once per `HEAP_LOG_INTERVAL_US` when the board
        // provided a hook.
        if let Some(stats) = heap_stats
            && clock.now_us() - heap_log_last >= HEAP_LOG_INTERVAL_US
        {
            let (free, used) = stats();
            info!("heap: free={} used={}", free, used);
            heap_log_last = clock.now_us();
        }
    }
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
