//! Chip-agnostic core for the matrix-rain ESP32 firmware.
//!
//! The board crate owns the heap allocator, the panic / alloc-error handlers,
//! and the per-chip peripheral wiring. It hands a live `embedded_graphics`
//! draw target plus two small hooks ([`Clock`], heap-stats fn) to [`run`],
//! which builds the mousefood + ratatui + matrix-rain pipeline and drives the
//! render loop forever.

#![no_std]

extern crate alloc;

pub mod app;

pub use app::run;

/// Monotonic clock the render loop reads for frame timing, FPS averaging, and
/// periodic heap snapshots.
///
/// Implementations should return strictly non-decreasing values from `now_us`.
/// The render loop uses 64-bit microsecond timestamps throughout to avoid the
/// wrap-around issues spec §7.2 calls out for 32-bit timer sources.
pub trait Clock {
    /// Microseconds elapsed since some board-defined epoch (usually boot).
    fn now_us(&self) -> u64;
}

/// Heap-stats hook: returns `(free, used)` byte counts. The render loop calls
/// this once at startup (baseline) and at [`HEAP_LOG_INTERVAL_US`](app::HEAP_LOG_INTERVAL_US)
/// thereafter so a soak run can compute drift. Pass `None` if the board has no
/// allocator to report on.
pub type HeapStatsFn = fn() -> (usize, usize);
