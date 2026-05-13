#![no_std]
#![no_main]
#![feature(alloc_error_handler)]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use defmt::{error, info};
use esp_hal::clock::CpuClock;
use esp_hal::main;
use esp_println as _;
use matrix_rain_core::Clock;
use matrix_rain_esp32::{board::DisplayPeripherals, display};

/// Board-side implementation of `matrix_rain_core::Clock` over `esp_hal`'s
/// monotonic `Instant`. Microsecond resolution; never decreases; 64-bit so
/// no wraparound concern for any realistic runtime.
struct EspClock;

impl Clock for EspClock {
    fn now_us(&self) -> u64 {
        esp_hal::time::Instant::now().duration_since_epoch().as_micros()
    }
}

/// Heap-stats hook passed into the core render loop. Returns `(free, used)`
/// in bytes from `esp-alloc`'s global heap. The loop logs this once at boot
/// and every 30 s thereafter for soak validation.
fn heap_stats() -> (usize, usize) {
    (esp_alloc::HEAP.free(), esp_alloc::HEAP.used())
}

/// Panic handler. Stays free of dynamic formatting (spec §10) — only location
/// is extracted, never the panic message — so an allocation-driven panic
/// can't recurse into another allocation here.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    match info.location() {
        Some(loc) => error!("PANIC at {}:{}", loc.file(), loc.line()),
        None => error!("PANIC"),
    }
    loop {
        core::hint::spin_loop();
    }
}

/// Custom OOM handler (spec §10). The default `__rdl_alloc_error_handler`
/// panics with a formatted message which routes through the panic handler;
/// this variant emits a distinct `OOM` log line so an out-of-memory failure
/// is unambiguous in the serial trace rather than buried in a generic panic.
#[alloc_error_handler]
fn alloc_error(layout: core::alloc::Layout) -> ! {
    error!("OOM: size={} align={}", layout.size(), layout.align());
    loop {
        core::hint::spin_loop();
    }
}

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // 64 KiB heap — matches the spec §9 budget. The generator's 98768-byte
    // default was sized for plain ESP32 DRAM2; on C6 the reclaimed DRAM2
    // region is smaller and a heap that large overflows the linker section.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);

    // Boot diagnostics. This must run before anything that can panic so a
    // panic→reset→panic loop logs the reset reason on every iteration.
    //
    // - reset_reason (spec §11): distinguishes PowerOn / SysBrownOut /
    //   CoreMwdt0 / CoreSw / SysClkGlitch so the cause survives a reboot.
    // - watchdogs (spec §6 step 2): esp_hal::init already disables LP_WDT,
    //   the super-WDT, and both TIMG WDTs. The render-loop watchdog feed
    //   described in §11 is a separate, render-loop concern handled in
    //   cmz.13.
    // - brownout detector (spec §11): left enabled by default so an
    //   under-voltage event surfaces as SysBrownOut on the next boot.
    match esp_hal::system::reset_reason() {
        Some(r) => info!("boot: reset reason = {:?}", defmt::Debug2Format(&r)),
        None => info!("boot: reset reason = unknown"),
    }
    info!("boot: watchdogs disabled by esp_hal::init; brownout detector enabled");

    // Bring the ST7789 up via display::init, then hand the live draw target
    // off to matrix_rain_core::run, which owns the ratatui Terminal +
    // mousefood backend + render loop. main never sees them again.
    let pins = DisplayPeripherals::take(peripherals);
    let display = match display::init(pins) {
        Ok((d, _size)) => d,
        Err(e) => {
            error!("display: init failed: {:?}", e);
            halt();
        }
    };

    matrix_rain_core::run(display, EspClock, Some(heap_stats));
}

/// Fatal-error halt. Spec §11 calls for an onboard-LED blink here so the
/// failure is visible without a serial console; deferred until cmz.20
/// (cold-boot vs warm-reset matrix) decides which GPIO is safe on the
/// Waveshare C6 board (the on-board WS2812 lives on GPIO8).
fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
