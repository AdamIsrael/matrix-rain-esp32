//! ratatui `Terminal` orchestration on top of the mousefood `EmbeddedBackend`.
//!
//! Spec §4.3 + §6 steps 11–13 + §7 + §8. Owns the render loop. The
//! `MatrixRain` widget is driven manually via `state.tick()` because
//! `matrix-rain` 0.3's no_std build skips its wall-clock advance — that's
//! gated behind the `std` feature.

use defmt::{error, info};
use esp_hal::time::{Duration, Instant};
use matrix_rain::{CharSet, MatrixConfig, MatrixRain, MatrixRainState};
use mousefood::{EmbeddedBackend, EmbeddedBackendConfig};
use ratatui::Terminal;
use ratatui::widgets::StatefulWidget;

use crate::display::LiveDisplay;

/// Seed for the deterministic RNG. Fixed for now; swap in `esp_hal::rng` once
/// we want per-boot variety.
const RNG_SEED: u64 = 0xDEAD_BEEF_CAFE_F00D;

/// Target frame period — 33 ms ≈ 30 fps (spec §1.2, §7.2).
const FRAME_PERIOD: Duration = Duration::from_millis(33);

/// Cap on consecutive ticks we'll skip after an over-budget frame (spec §7.2:
/// "Cap the catch-up to one or two skips so a sustained slow patch doesn't
/// make the animation jump.").
const MAX_CATCHUP_SKIPS: u32 = 2;

/// How often to emit the rolling-average FPS line over defmt (spec §13).
const FPS_LOG_INTERVAL: Duration = Duration::from_secs(1);

/// How often to emit a heap snapshot (free/used) over defmt. Soak-test
/// validation (spec §13, cmz.18) compares first vs last samples — drift
/// over 5% of steady-state free is a fail.
const HEAP_LOG_INTERVAL: Duration = Duration::from_secs(30);

/// Wrap `display` in a mousefood `EmbeddedBackend`, hand the backend to a
/// ratatui `Terminal`, and drive the matrix-rain widget forever.
///
/// Fatal errors (terminal construction, frame draw) halt rather than retry —
/// retrying a broken SPI bus in a tight loop would drown the UART (spec §7.1).
pub fn run(mut display: LiveDisplay) -> ! {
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
    // embedded-graphics-unicodefonts would cover them but drop us from 28
    // columns (172/6) to 14 — under §8's ~20-column floor.
    let cfg = match MatrixConfig::builder().charset(CharSet::Ascii).build() {
        Ok(c) => c,
        Err(_) => {
            error!("app: MatrixConfig build failed");
            halt();
        }
    };
    let mut state = MatrixRainState::with_seed(RNG_SEED);

    info!(
        "heap: free={} used={} (baseline before render loop)",
        esp_alloc::HEAP.free(),
        esp_alloc::HEAP.used()
    );
    info!("app: entering render loop (matrix-rain ASCII, target fps={})", cfg.fps);
    let mut catchup_owed: u32 = 0;
    let mut fps_window_start = Instant::now();
    let mut fps_window_frames: u32 = 0;
    let mut heap_log_last = Instant::now();
    loop {
        let frame_start = Instant::now();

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
        let render_time = frame_start.elapsed();
        if render_time < FRAME_PERIOD {
            let sleep_start = Instant::now();
            let sleep_for = FRAME_PERIOD - render_time;
            while sleep_start.elapsed() < sleep_for {}
        } else if catchup_owed < MAX_CATCHUP_SKIPS {
            catchup_owed += 1;
        }

        // §13: emit rolling-average FPS once per second. Integer-only math
        // (esp_hal::time::Duration has no as_secs_f32, and RISC-V imac has
        // no hardware float). Drives the soak/thermal pass/fail criteria.
        fps_window_frames += 1;
        let fps_window_elapsed = fps_window_start.elapsed();
        if fps_window_elapsed >= FPS_LOG_INTERVAL {
            let micros = fps_window_elapsed.as_micros();
            if let Some(fps) = (u64::from(fps_window_frames) * 1_000_000).checked_div(micros) {
                info!("fps={}", fps);
            }
            fps_window_start = Instant::now();
            fps_window_frames = 0;
        }

        if heap_log_last.elapsed() >= HEAP_LOG_INTERVAL {
            info!(
                "heap: free={} used={}",
                esp_alloc::HEAP.free(),
                esp_alloc::HEAP.used()
            );
            heap_log_last = Instant::now();
        }
    }
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
