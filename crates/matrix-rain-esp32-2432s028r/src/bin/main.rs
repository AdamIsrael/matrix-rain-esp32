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
use matrix_rain_esp32_2432s028r::{board::DisplayPeripherals, display};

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
/// in bytes from `esp-alloc`'s global heap. Logged at boot baseline + every
/// 30 s for soak validation.
fn heap_stats() -> (usize, usize) {
    (esp_alloc::HEAP.free(), esp_alloc::HEAP.used())
}

/// Panic handler. Stays free of dynamic formatting (spec §10) — only the
/// location is extracted, never the panic message — so an allocation-driven
/// panic can't recurse into another allocation here.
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

/// Custom OOM handler (spec §10). Emits a distinct `OOM` log line so an
/// out-of-memory failure is unambiguous in the serial trace rather than
/// buried in a generic panic.
#[alloc_error_handler]
fn alloc_error(layout: core::alloc::Layout) -> ! {
    error!("OOM: size={} align={}", layout.size(), layout.align());
    loop {
        core::hint::spin_loop();
    }
}

extern crate alloc;

// App-descriptor required by the esp-idf bootloader.
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // 96 KiB heap. The original ESP32-WROOM has ~320 KiB of internal SRAM
    // (more than the C6 in our config) so the reclaimed DRAM region is
    // typically large enough to hold a bigger heap than the C6's 64 KiB.
    // Starts at 96 KiB to give matrix-rain extra working-set headroom
    // (the C6 sits at ~89% utilisation); if the linker overflows dram2_seg
    // here, drop back toward 64 KiB and tune.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 98304);

    // Boot diagnostics. First info!() after heap init so a panic→reset→panic
    // loop logs the reset reason on every iteration.
    //
    // - reset_reason (spec §11): distinguishes PowerOn / SysBrownOut /
    //   CoreMwdt0 / CoreSw / SysClkGlitch / SysClkGlitch / TG0WDT_SYS_RST
    //   etc. across the original ESP32's SocResetReason set.
    // - watchdogs (spec §6 step 2): esp_hal::init disables LP_WDT, super-WDT,
    //   and both TIMG WDTs on this chip too.
    // - brownout detector (spec §11): left enabled by default.
    match esp_hal::system::reset_reason() {
        Some(r) => info!("boot: reset reason = {:?}", defmt::Debug2Format(&r)),
        None => info!("boot: reset reason = unknown"),
    }
    info!("boot: watchdogs disabled by esp_hal::init; brownout detector enabled");

    // Bring the ILI9341 up via display::init, then hand the live draw target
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
/// failure is visible without a serial console; the CYD has an RGB LED on
/// GPIO4/16/17 that's a good candidate, deferred to a CYD-extras follow-up.
fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
