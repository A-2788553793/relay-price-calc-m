// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use core::ffi::{c_long, c_void};
use core::ptr::{self, NonNull};
use core::time::Duration;
use std::cell::Cell;
use std::time::Instant;

#[repr(C)]
struct AChoreographer {
    _private: [u8; 0],
}

// Both symbols are public in libandroid since API 24 (this app requires API 26).
#[link(name = "android")]
extern "C" {
    fn AChoreographer_getInstance() -> *mut AChoreographer;
    fn AChoreographer_postFrameCallback(
        choreographer: *mut AChoreographer,
        callback: extern "C" fn(c_long, *mut c_void),
        data: *mut c_void,
    );
}

thread_local! {
    // The callback runs from poll_events on the same native UI thread. It never
    // borrows the backend, so an outstanding callback cannot keep it alive.
    static PULSE: Cell<Pulse> = const { Cell::new(Pulse::Idle) };
}

#[derive(Clone, Copy)]
enum Pulse {
    Idle,
    Waiting(Instant),
    Ready,
}

extern "C" fn on_frame(_frame_time: c_long, _data: *mut c_void) {
    // Only use the signal. Slint keeps using its monotonic animation clock.
    let _ = PULSE.try_with(|pulse| pulse.set(Pulse::Ready));
}

pub(super) struct FrameClock(Option<NonNull<AChoreographer>>);

impl FrameClock {
    pub(super) fn new() -> Self {
        // SAFETY: AndroidActivity has installed this thread's ALooper before android_main.
        Self(NonNull::new(unsafe { AChoreographer_getInstance() }))
    }

    pub(super) fn request(&self) {
        if let Some(choreographer) = self.0 {
            PULSE.with(|pulse| {
                if matches!(pulse.get(), Pulse::Idle) {
                    pulse.set(Pulse::Waiting(Instant::now()));
                    // SAFETY: the handle is owned by Android and used on its Looper
                    // thread. The callback is static and does not access user data.
                    unsafe {
                        AChoreographer_postFrameCallback(
                            choreographer.as_ptr(),
                            on_frame,
                            ptr::null_mut(),
                        );
                    }
                }
            });
        }
    }

    pub(super) fn take_ready(&self) -> bool {
        PULSE.with(|pulse| {
            if matches!(pulse.get(), Pulse::Ready) {
                pulse.set(Pulse::Idle);
                self.0.is_some()
            } else {
                false
            }
        })
    }

    pub(super) fn available(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn resume(&self) {
        PULSE.with(|pulse| {
            if matches!(pulse.get(), Pulse::Waiting(_)) {
                pulse.set(Pulse::Waiting(Instant::now()));
            }
        });
    }

    pub(super) fn watchdog(&self) -> Option<Duration> {
        self.0?;
        let Pulse::Waiting(since) = PULSE.with(Cell::get) else {
            return None;
        };
        Some(Duration::from_millis(100).saturating_sub(since.elapsed()))
    }

    pub(super) fn fallback_if_stalled(&mut self) {
        if self.watchdog().is_some_and(|remaining| remaining.is_zero()) {
            self.0 = None;
        }
    }
}
