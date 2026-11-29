// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! The implementation details behind the Flickable

//! The `Flickable` item

use super::{
    Item, ItemConsts, ItemRc, ItemRendererRef, KeyEventResult, PointerEventButton, RenderingResult,
    VoidArg,
};
use crate::animations::{EasingCurve, Instant};
use crate::input::{
    FocusEvent, FocusEventResult, InputEventFilterResult, InputEventResult, KeyEvent, MouseEvent,
};
use crate::item_rendering::CachedRenderingData;
use crate::items::PropertyAnimation;
use crate::layout::{LayoutInfo, Orientation};
use crate::lengths::{
    LogicalBorderRadius, LogicalLength, LogicalPoint, LogicalRect, LogicalSize, LogicalVector,
    PointLengths, RectLengths,
};
#[cfg(feature = "rtti")]
use crate::rtti::*;
use crate::window::WindowAdapter;
use crate::{Callback, Coord, Property};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use const_field_offset::FieldOffsets;
use core::cell::RefCell;
use core::pin::Pin;
use core::time::Duration;
#[allow(unused)]
use euclid::num::Ceil;
use euclid::num::Zero;
use i_slint_core_macros::*;
#[allow(unused)]
use num_traits::Float;

/// The implementation of the `Flickable` element
#[repr(C)]
#[derive(FieldOffsets, Default, SlintElement)]
#[pin]
pub struct Flickable {
    pub viewport_x: Property<LogicalLength>,
    pub viewport_y: Property<LogicalLength>,
    pub viewport_width: Property<LogicalLength>,
    pub viewport_height: Property<LogicalLength>,

    pub interactive: Property<bool>,

    pub flicked: Callback<VoidArg>,

    data: FlickableDataBox,

    /// FIXME: remove this
    pub cached_rendering_data: CachedRenderingData,
}

impl Item for Flickable {
    fn init(self: Pin<&Self>, self_rc: &ItemRc) {
        self.data.in_bound_change_handler.init_delayed(
            self_rc.downgrade(),
            // Binding that returns if the Flickable is out of bounds:
            |self_weak| {
                let Some(flick_rc) = self_weak.upgrade() else { return false };
                let Some(flick) = flick_rc.downcast::<Flickable>() else { return false };
                let flick = flick.as_pin_ref();
                let geo = flick_rc.geometry();
                let zero = LogicalLength::zero();
                let vpx = flick.viewport_x();
                if vpx > zero || vpx < (geo.width_length() - flick.viewport_width()).min(zero) {
                    return true;
                }
                let vpy = flick.viewport_y();
                if vpy > zero || vpy < (geo.height_length() - flick.viewport_height()).min(zero) {
                    return true;
                }
                false
            },
            // Change event handler that puts the Flickable in bounds if it's not already
            |self_weak, out_of_bound| {
                let Some(flick_rc) = self_weak.upgrade() else { return };
                let Some(flick) = flick_rc.downcast::<Flickable>() else { return };
                let flick = flick.as_pin_ref();
                if *out_of_bound {
                    let vpx = flick.viewport_x();
                    let vpy = flick.viewport_y();
                    let p = ensure_in_bound(flick, LogicalPoint::from_lengths(vpx, vpy), &flick_rc);
                    (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick).set(p.x_length());
                    (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick).set(p.y_length());
                }
            },
        );
    }

    fn layout_info(
        self: Pin<&Self>,
        _orientation: Orientation,
        _window_adapter: &Rc<dyn WindowAdapter>,
        _self_rc: &ItemRc,
    ) -> LayoutInfo {
        LayoutInfo { stretch: 1., ..LayoutInfo::default() }
    }

    fn input_event_filter_before_children(
        self: Pin<&Self>,
        event: &MouseEvent,
        _window_adapter: &Rc<dyn WindowAdapter>,
        self_rc: &ItemRc,
    ) -> InputEventFilterResult {
        if let Some(pos) = event.position() {
            let geometry = self_rc.geometry();
            if pos.x < 0 as _
                || pos.y < 0 as _
                || pos.x_length() > geometry.width_length()
                || pos.y_length() > geometry.height_length()
            {
                if !self.data.inner.borrow().pressed_time.is_some() {
                    return InputEventFilterResult::Intercept;
                }
            }
        }
        if !self.interactive() && !matches!(event, MouseEvent::Wheel { .. }) {
            return InputEventFilterResult::ForwardAndIgnore;
        }
        self.data.handle_mouse_filter(self, event, self_rc)
    }

    fn input_event(
        self: Pin<&Self>,
        event: &MouseEvent,
        window_adapter: &Rc<dyn WindowAdapter>,
        self_rc: &ItemRc,
    ) -> InputEventResult {
        if !self.interactive() && !matches!(event, MouseEvent::Wheel { .. }) {
            return InputEventResult::EventIgnored;
        }
        if let Some(pos) = event.position() {
            let geometry = self_rc.geometry();
            if matches!(event, MouseEvent::Wheel { .. } | MouseEvent::Pressed { .. })
                && (pos.x < 0 as _
                    || pos.y < 0 as _
                    || pos.x_length() > geometry.width_length()
                    || pos.y_length() > geometry.height_length())
            {
                return InputEventResult::EventIgnored;
            }
        }

        self.data.handle_mouse(self, event, window_adapter, self_rc)
    }

    fn capture_key_event(
        self: Pin<&Self>,
        _: &KeyEvent,
        _window_adapter: &Rc<dyn WindowAdapter>,
        _self_rc: &ItemRc,
    ) -> KeyEventResult {
        KeyEventResult::EventIgnored
    }

    fn key_event(
        self: Pin<&Self>,
        _: &KeyEvent,
        _window_adapter: &Rc<dyn WindowAdapter>,
        _self_rc: &ItemRc,
    ) -> KeyEventResult {
        KeyEventResult::EventIgnored
    }

    fn focus_event(
        self: Pin<&Self>,
        _: &FocusEvent,
        _window_adapter: &Rc<dyn WindowAdapter>,
        _self_rc: &ItemRc,
    ) -> FocusEventResult {
        FocusEventResult::FocusIgnored
    }

    fn render(
        self: Pin<&Self>,
        backend: &mut ItemRendererRef,
        _self_rc: &ItemRc,
        size: LogicalSize,
    ) -> RenderingResult {
        (*backend).combine_clip(
            LogicalRect::new(LogicalPoint::default(), size),
            LogicalBorderRadius::zero(),
            LogicalLength::zero(),
        );
        RenderingResult::ContinueRenderingChildren
    }

    fn bounding_rect(
        self: core::pin::Pin<&Self>,
        _window_adapter: &Rc<dyn WindowAdapter>,
        _self_rc: &ItemRc,
        geometry: LogicalRect,
    ) -> LogicalRect {
        geometry
    }

    fn clips_children(self: core::pin::Pin<&Self>) -> bool {
        true
    }
}

impl ItemConsts for Flickable {
    const cached_rendering_data_offset: const_field_offset::FieldOffset<Self, CachedRenderingData> =
        Self::FIELD_OFFSETS.cached_rendering_data.as_unpinned_projection();
}

#[repr(C)]
/// Wraps the internal data structure for the Flickable
pub struct FlickableDataBox(core::ptr::NonNull<FlickableData>);

impl Default for FlickableDataBox {
    fn default() -> Self {
        FlickableDataBox(Box::leak(Box::<FlickableData>::default()).into())
    }
}
impl Drop for FlickableDataBox {
    fn drop(&mut self) {
        // Safety: the self.0 was constructed from a Box::leak in FlickableDataBox::default
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

impl core::ops::Deref for FlickableDataBox {
    type Target = FlickableData;
    fn deref(&self) -> &Self::Target {
        // Safety: initialized in FlickableDataBox::default
        unsafe { self.0.as_ref() }
    }
}

/// The distance required before it starts flicking if there is another item intercepting the mouse.
pub(super) const DISTANCE_THRESHOLD: LogicalLength = LogicalLength::new(8 as _);
/// Time required before we stop caring about child event if the mouse hasn't been moved
pub(super) const DURATION_THRESHOLD: Duration = Duration::from_millis(500);
/// The delay to which press are forwarded to the inner item
pub(super) const FORWARD_DELAY: Duration = Duration::from_millis(100);

// relay-price-calc-m: release velocity and fling physics follow Android's
// VelocityTracker / OverScroller defaults, with logical pixels treated as dp.
/// Only pointer samples this recent (ms) contribute to the release velocity.
const VELOCITY_WINDOW_MS: u64 = 100;
/// A pointer that rested this long (ms) before lifting does not fling.
const POINTER_STOPPED_MS: u64 = 40;
/// Slowest / fastest fling speed per axis, in logical px per ms.
const MIN_FLING_VELOCITY: f32 = 0.05;
const MAX_FLING_VELOCITY: f32 = 8.0;
/// `ln(0.78) / ln(0.9)`: how quickly fling distance grows with speed.
const DECELERATION_RATE: f32 = 2.358_202;
/// Ratio between fling distance and `speed * duration`.
const INFLEXION: f32 = 0.35;
/// `scroll friction (0.015) * g * inches-per-metre * 160 dpi * 0.84`, in px/s.
const FLING_FRICTION_COEFFICIENT: f32 = 778.353;
/// Approximates Android's spline fling. Its initial slope is `1 / INFLEXION`,
/// so the coast starts at exactly the finger's speed; the end tapers to zero.
const FLING_EASING: [f32; 4] = [0.175, 0.5, 0.35, 1.0];

#[derive(Default, Debug)]
struct FlickableDataInner {
    /// The position in which the press was made
    pressed_pos: LogicalPoint,
    pressed_time: Option<Instant>,
    pressed_viewport_pos: LogicalPoint,
    pressed_viewport_size: LogicalSize,
    /// Set to true if the flickable is flicking and capturing all mouse event, not forwarding back to the children
    capture_events: bool,
    /// relay-price-calc-m: recent `(tick ms, pointer position)` samples, latest per tick.
    samples: Vec<(u64, LogicalPoint)>,
}

impl FlickableDataInner {
    fn record_sample(&mut self, position: LogicalPoint) {
        let now = crate::animations::current_tick().0;
        match self.samples.last_mut() {
            Some(last) if last.0 == now => last.1 = position,
            _ => self.samples.push((now, position)),
        }
        self.samples.retain(|(time, _)| now.saturating_sub(*time) <= VELOCITY_WINDOW_MS);
    }

    /// Least-squares pointer velocity (px/ms) over the recent samples.
    fn release_velocity(&self) -> LogicalVector {
        let Some(&(now, _)) = self.samples.last() else { return LogicalVector::zero() };
        let count = self.samples.len() as f32;
        let time = |t: u64| -((now - t) as f32);
        let mean_t = self.samples.iter().map(|(t, _)| time(*t)).sum::<f32>() / count;
        let mean_x = self.samples.iter().map(|(_, p)| p.x as f32).sum::<f32>() / count;
        let mean_y = self.samples.iter().map(|(_, p)| p.y as f32).sum::<f32>() / count;
        let (mut tt, mut tx, mut ty) = (0.0f32, 0.0f32, 0.0f32);
        for (t, p) in &self.samples {
            let dt = time(*t) - mean_t;
            tt += dt * dt;
            tx += dt * (p.x as f32 - mean_x);
            ty += dt * (p.y as f32 - mean_y);
        }
        if tt < 1.0e-3 {
            return LogicalVector::zero();
        }
        LogicalVector::new((tx / tt) as Coord, (ty / tt) as Coord)
    }
}

/// Spline fling for one axis: `(signed distance, duration ms)`, or `None` if too slow.
fn fling(velocity: f32) -> Option<(f32, f32)> {
    let speed = velocity.abs().min(MAX_FLING_VELOCITY);
    if speed < MIN_FLING_VELOCITY {
        return None;
    }
    let l = (INFLEXION * speed * 1000.0 / FLING_FRICTION_COEFFICIENT).ln();
    let duration = 1000.0 * (l / (DECELERATION_RATE - 1.0)).exp();
    Some((INFLEXION * speed * duration * velocity.signum(), duration))
}

#[derive(Default, Debug)]
pub struct FlickableData {
    inner: RefCell<FlickableDataInner>,
    /// Tracker that tracks the property to make sure that the flickable is in bounds
    in_bound_change_handler: crate::properties::ChangeTracker,
}

impl FlickableData {
    fn handle_mouse_filter(
        &self,
        flick: Pin<&Flickable>,
        event: &MouseEvent,
        flick_rc: &ItemRc,
    ) -> InputEventFilterResult {
        let mut inner = self.inner.borrow_mut();
        match event {
            MouseEvent::Pressed { position, button: PointerEventButton::Left, .. } => {
                inner.samples.clear();
                inner.record_sample(*position);
                inner.pressed_pos = *position;
                inner.pressed_time = Some(crate::animations::current_tick());
                inner.pressed_viewport_pos = LogicalPoint::from_lengths(
                    (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick).get(),
                    (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick).get(),
                );
                inner.pressed_viewport_size = LogicalSize::from_lengths(
                    (Flickable::FIELD_OFFSETS.viewport_width).apply_pin(flick).get(),
                    (Flickable::FIELD_OFFSETS.viewport_height).apply_pin(flick).get(),
                );
                if inner.capture_events {
                    InputEventFilterResult::Intercept
                } else {
                    InputEventFilterResult::DelayForwarding(FORWARD_DELAY.as_millis() as _)
                }
            }
            MouseEvent::Exit | MouseEvent::Released { button: PointerEventButton::Left, .. } => {
                let was_capturing = inner.capture_events;
                Self::mouse_released(&mut inner, flick, event, flick_rc);
                if was_capturing {
                    InputEventFilterResult::Intercept
                } else {
                    InputEventFilterResult::ForwardEvent
                }
            }
            MouseEvent::Moved { position } => {
                if inner.pressed_time.is_some() {
                    inner.record_sample(*position);
                }
                let do_intercept = inner.capture_events
                    || inner.pressed_time.is_some_and(|pressed_time| {
                        if crate::animations::current_tick() - pressed_time > DURATION_THRESHOLD {
                            return false;
                        }
                        // Check if the mouse was moved more than the DISTANCE_THRESHOLD in a
                        // direction in which the flickable can flick
                        let diff = *position - inner.pressed_pos;
                        let geo = flick_rc.geometry();
                        let w = geo.width_length();
                        let h = geo.height_length();
                        let vw = (Flickable::FIELD_OFFSETS.viewport_width).apply_pin(flick).get();
                        let vh = (Flickable::FIELD_OFFSETS.viewport_height).apply_pin(flick).get();
                        let x = (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick).get();
                        let y = (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick).get();
                        let zero = LogicalLength::zero();
                        ((vw > w || x != zero) && abs(diff.x_length()) > DISTANCE_THRESHOLD)
                            || ((vh > h || y != zero) && abs(diff.y_length()) > DISTANCE_THRESHOLD)
                    });
                if do_intercept {
                    InputEventFilterResult::Intercept
                } else if inner.pressed_time.is_some() {
                    InputEventFilterResult::ForwardAndInterceptGrab
                } else {
                    InputEventFilterResult::ForwardEvent
                }
            }
            MouseEvent::Wheel { .. } => InputEventFilterResult::ForwardEvent,
            // Not the left button
            MouseEvent::Pressed { .. } | MouseEvent::Released { .. } => {
                InputEventFilterResult::ForwardAndIgnore
            }
            MouseEvent::DragMove(..) | MouseEvent::Drop(..) => {
                InputEventFilterResult::ForwardAndIgnore
            }
        }
    }

    fn handle_mouse(
        &self,
        flick: Pin<&Flickable>,
        event: &MouseEvent,
        window_adapter: &Rc<dyn WindowAdapter>,
        flick_rc: &ItemRc,
    ) -> InputEventResult {
        let mut inner = self.inner.borrow_mut();
        match event {
            MouseEvent::Pressed { .. } => {
                inner.capture_events = true;
                InputEventResult::GrabMouse
            }
            MouseEvent::Exit | MouseEvent::Released { .. } => {
                let was_capturing = inner.capture_events;
                Self::mouse_released(&mut inner, flick, event, flick_rc);
                if was_capturing {
                    InputEventResult::EventAccepted
                } else {
                    InputEventResult::EventIgnored
                }
            }
            MouseEvent::Moved { position } => {
                if inner.pressed_time.is_some() {
                    inner.record_sample(*position);
                    let current_viewport_size = LogicalSize::from_lengths(
                        (Flickable::FIELD_OFFSETS.viewport_width).apply_pin(flick).get(),
                        (Flickable::FIELD_OFFSETS.viewport_height).apply_pin(flick).get(),
                    );

                    // Update reference points when the size of the viewport changes to
                    // avoid 'jumping' during scrolling.
                    // This happens when height estimate of a ListView changes after
                    // new items are loaded.
                    if current_viewport_size != inner.pressed_viewport_size {
                        inner.pressed_viewport_size = current_viewport_size;

                        inner.pressed_viewport_pos = LogicalPoint::from_lengths(
                            (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick).get(),
                            (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick).get(),
                        );

                        inner.pressed_pos = *position;
                    };

                    let new_pos = inner.pressed_viewport_pos + (*position - inner.pressed_pos);

                    let x = (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick);
                    let y = (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick);
                    let should_capture = || {
                        let geo = flick_rc.geometry();
                        let w = geo.width_length();
                        let h = geo.height_length();
                        let vw = (Flickable::FIELD_OFFSETS.viewport_width).apply_pin(flick).get();
                        let vh = (Flickable::FIELD_OFFSETS.viewport_height).apply_pin(flick).get();
                        let zero = LogicalLength::zero();
                        ((vw > w || x.get() != zero)
                            && abs(x.get() - new_pos.x_length()) > DISTANCE_THRESHOLD)
                            || ((vh > h || y.get() != zero)
                                && abs(y.get() - new_pos.y_length()) > DISTANCE_THRESHOLD)
                    };

                    if inner.capture_events || should_capture() {
                        let new_pos = ensure_in_bound(flick, new_pos, flick_rc);

                        let old_pos = (x.get(), y.get());
                        x.set(new_pos.x_length());
                        y.set(new_pos.y_length());
                        // relay-price-calc-m: a recognized drag dismisses editing even
                        // when the content is already clamped to an edge.
                        if !inner.capture_events
                            || old_pos.0 != new_pos.x_length()
                            || old_pos.1 != new_pos.y_length()
                        {
                            (Flickable::FIELD_OFFSETS.flicked).apply_pin(flick).call(&());
                        }

                        inner.capture_events = true;
                        InputEventResult::GrabMouse
                    } else if abs(x.get() - new_pos.x_length()) > DISTANCE_THRESHOLD
                        || abs(y.get() - new_pos.y_length()) > DISTANCE_THRESHOLD
                    {
                        // drag in a unsupported direction gives up the grab
                        InputEventResult::EventIgnored
                    } else {
                        InputEventResult::EventAccepted
                    }
                } else {
                    inner.capture_events = false;
                    InputEventResult::EventIgnored
                }
            }
            MouseEvent::Wheel { delta_x, delta_y, .. } => {
                let delta = if window_adapter.window().0.modifiers.get().shift()
                    && !cfg!(target_os = "macos")
                {
                    // Shift invert coordinate for the purpose of scrolling. But not on macOs because there the OS already take care of the change
                    LogicalVector::new(*delta_y, *delta_x)
                } else {
                    LogicalVector::new(*delta_x, *delta_y)
                };

                let geo = flick_rc.geometry();

                if (delta.x == 0 as Coord && flick.viewport_height() <= geo.height_length())
                    || (delta.y == 0 as Coord && flick.viewport_width() <= geo.width_length())
                {
                    // Scroll in a orthogonal direction than what is allowed by the flickable
                    return InputEventResult::EventIgnored;
                }

                let old_pos = LogicalPoint::from_lengths(
                    (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick).get(),
                    (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick).get(),
                );
                let new_pos = ensure_in_bound(flick, old_pos + delta, flick_rc);

                let viewport_x = (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick);
                let viewport_y = (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick);
                let old_pos = (viewport_x.get(), viewport_y.get());
                viewport_x.set(new_pos.x_length());
                viewport_y.set(new_pos.y_length());
                if old_pos.0 != new_pos.x_length() || old_pos.1 != new_pos.y_length() {
                    (Flickable::FIELD_OFFSETS.flicked).apply_pin(flick).call(&());
                }
                InputEventResult::EventAccepted
            }
            MouseEvent::DragMove(..) | MouseEvent::Drop(..) => InputEventResult::EventIgnored,
        }
    }

    fn mouse_released(
        inner: &mut FlickableDataInner,
        flick: Pin<&Flickable>,
        event: &MouseEvent,
        flick_rc: &ItemRc,
    ) {
        if let (Some(pressed_time), Some(pos)) = (inner.pressed_time, event.position()) {
            let dist = (pos - inner.pressed_pos).cast::<f32>();

            let millis = (crate::animations::current_tick() - pressed_time).as_millis();
            if inner.capture_events
                && dist.square_length() > (DISTANCE_THRESHOLD.get() * DISTANCE_THRESHOLD.get()) as _
                && millis > 1
            {
                // relay-price-calc-m: fling from the finger's speed just before lifting
                // (not the whole-gesture average); faster flicks travel further and longer.
                let rested = inner.samples.last().is_some_and(|(time, _)| {
                    crate::animations::current_tick().0.saturating_sub(*time) > POINTER_STOPPED_MS
                });
                inner.record_sample(pos);
                let velocity =
                    if rested { LogicalVector::zero() } else { inner.release_velocity() };
                let (fling_x, fling_y) = (fling(velocity.x as f32), fling(velocity.y as f32));

                let viewport_x = (Flickable::FIELD_OFFSETS.viewport_x).apply_pin(flick);
                let viewport_y = (Flickable::FIELD_OFFSETS.viewport_y).apply_pin(flick);
                let start = LogicalPoint::from_lengths(viewport_x.get(), viewport_y.get());
                let target = ensure_in_bound(
                    flick,
                    start
                        + LogicalVector::new(
                            fling_x.map_or(0.0, |(distance, _)| distance) as Coord,
                            fling_y.map_or(0.0, |(distance, _)| distance) as Coord,
                        ),
                    flick_rc,
                );
                let animate =
                    |property: Pin<&Property<LogicalLength>>, from: Coord, to: Coord, speed: f32| {
                        // Same curve for a clamped fling: the shorter time keeps the initial
                        // speed, so the content still decelerates smoothly into the edge.
                        let distance = (to - from).abs() as f32;
                        let duration =
                            (distance / (INFLEXION * speed.min(MAX_FLING_VELOCITY))).round();
                        if duration >= 1.0 {
                            property.set_animated_value(
                                LogicalLength::new(to),
                                PropertyAnimation {
                                    duration: duration as i32,
                                    easing: EasingCurve::CubicBezier(FLING_EASING),
                                    ..PropertyAnimation::default()
                                },
                            );
                        } else {
                            property.set(LogicalLength::new(to));
                        }
                    };
                if fling_x.is_some() {
                    animate(viewport_x, start.x, target.x, velocity.x.abs() as f32);
                }
                if fling_y.is_some() {
                    animate(viewport_y, start.y, target.y, velocity.y.abs() as f32);
                }
                if start != target {
                    (Flickable::FIELD_OFFSETS.flicked).apply_pin(flick).call(&());
                }
            }
        }
        inner.capture_events = false; // FIXME: should only be set to false once the flick animation is over
        inner.pressed_time = None;
    }
}

fn abs(l: LogicalLength) -> LogicalLength {
    LogicalLength::new(l.get().abs())
}

/// Make sure that the point is within the bounds
fn ensure_in_bound(flick: Pin<&Flickable>, p: LogicalPoint, flick_rc: &ItemRc) -> LogicalPoint {
    let geo = flick_rc.geometry();
    let w = geo.width_length();
    let h = geo.height_length();
    let vw = (Flickable::FIELD_OFFSETS.viewport_width).apply_pin(flick).get();
    let vh = (Flickable::FIELD_OFFSETS.viewport_height).apply_pin(flick).get();

    let min = LogicalPoint::from_lengths(w - vw, h - vh);
    let max = LogicalPoint::default();
    p.max(min).min(max)
}

/// # Safety
/// This must be called using a non-null pointer pointing to a chunk of memory big enough to
/// hold a FlickableDataBox
#[cfg(feature = "ffi")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slint_flickable_data_init(data: *mut FlickableDataBox) {
    core::ptr::write(data, FlickableDataBox::default());
}

/// # Safety
/// This must be called using a non-null pointer pointing to an initialized FlickableDataBox
#[cfg(feature = "ffi")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slint_flickable_data_free(data: *mut FlickableDataBox) {
    core::ptr::drop_in_place(data);
}
