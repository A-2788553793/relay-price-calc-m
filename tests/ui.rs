#![cfg(all(feature = "ui", not(target_os = "android")))]

use i_slint_core::{
    input::{KeyEvent, KeyEventResult, KeyEventType},
    window::WindowInner,
};
use relay_price_calc_m::app::{create_window, MainWindow, PriceInput, Theme};
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
    },
    ComponentHandle, Model, PhysicalSize, Rgb8Pixel,
};
use std::{cell::Cell, fs, io::Write, rc::Rc, time::Duration};

struct Headless(Rc<MinimalSoftwareWindow>);
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn snapshot(adapter: &MinimalSoftwareWindow, name: &str, width: u32, height: u32) {
    adapter.set_size(PhysicalSize::new(width, height));
    adapter.request_redraw();
    slint::platform::update_timers_and_animations();
    let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
    assert!(adapter.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width as usize);
    }));
    assert!(
        pixels.iter().any(|p| *p != pixels[0]),
        "nonempty rendered screen"
    );
    if std::env::var_os("RELAY_UI_SNAPSHOTS").is_some() {
        fs::create_dir_all("target/ui-shots").unwrap();
        let mut out = fs::File::create(format!("target/ui-shots/{name}.ppm")).unwrap();
        write!(out, "P6\n{width} {height}\n255\n").unwrap();
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        out.write_all(&bytes).unwrap();
    }
}

fn click(adapter: &MinimalSoftwareWindow, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

fn click_confirm_clear(adapter: &MinimalSoftwareWindow, window: &MainWindow) {
    assert!(window.get_show_clear_confirmation());
    click(
        adapter,
        window.get_clear_confirm_button_x(),
        window.get_clear_confirm_button_y(),
    );
    assert!(!window.get_show_clear_confirmation());
}

fn assert_touch_target(name: &str, bounds: [f32; 4], viewport: [f32; 2]) {
    let [x, y, width, height] = bounds;
    let [window_width, window_height] = viewport;
    assert!(
        width >= 44.0 && height >= 44.0,
        "{name}: touch target too small: {bounds:?}"
    );
    assert!(
        x - width / 2.0 >= -0.5
            && y - height / 2.0 >= -0.5
            && x + width / 2.0 <= window_width + 0.5
            && y + height / 2.0 <= window_height + 0.5,
        "{name}: bounds {bounds:?} leave viewport {viewport:?}"
    );
}

fn assert_toolbar(window: &MainWindow, width: f32, height: f32) {
    for (name, bounds) in [
        (
            "settings",
            [
                window.get_settings_button_x(),
                window.get_settings_button_y(),
                window.get_settings_button_width(),
                window.get_settings_button_height(),
            ],
        ),
        (
            "about",
            [
                window.get_about_button_x(),
                window.get_about_button_y(),
                window.get_about_button_width(),
                window.get_about_button_height(),
            ],
        ),
        (
            "clear-all",
            [
                window.get_clear_all_button_x(),
                window.get_clear_all_button_y(),
                window.get_clear_all_button_width(),
                window.get_clear_all_button_height(),
            ],
        ),
    ] {
        assert_touch_target(name, bounds, [width, height]);
    }
}

fn drag(adapter: &MinimalSoftwareWindow, x: f32, from_y: f32, to_y: f32) {
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(x, from_y),
        button: PointerEventButton::Left,
    });
    for step in 1..=12 {
        adapter.dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, from_y + (to_y - from_y) * step as f32 / 12.0),
        });
    }
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(x, to_y),
        button: PointerEventButton::Left,
    });
}

#[test]
fn vertical_scroll_tracks_edge_drag_then_coasts_and_clamps() {
    struct TimedHeadless(Rc<MinimalSoftwareWindow>, Rc<Cell<u64>>);
    impl Platform for TimedHeadless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
        fn duration_since_start(&self) -> Duration {
            Duration::from_millis(self.1.get())
        }
    }

    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let time = Rc::new(Cell::new(0));
    slint::platform::set_platform(Box::new(TimedHeadless(adapter.clone(), time.clone()))).unwrap();
    let step_time = |ms| {
        time.set(time.get() + ms);
        slint::platform::update_timers_and_animations();
    };
    let window = create_window().unwrap();
    window.show().unwrap();
    snapshot(&adapter, "edge-scroll-start", 390, 844);
    let pos = |y| slint::LogicalPosition::new(376.0, y);
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position: pos(600.0),
        button: PointerEventButton::Left,
    });
    for (y, expected) in [(588.0, -12.0), (576.0, -24.0), (564.0, -36.0)] {
        step_time(80);
        adapter.dispatch_event(WindowEvent::PointerMoved { position: pos(y) });
        assert!(
            (window.get_content_offset() - expected).abs() < 1.0,
            "the right-edge drag must follow the pointer one-to-one: {} vs {expected}",
            window.get_content_offset()
        );
    }
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position: pos(564.0),
        button: PointerEventButton::Left,
    });
    // Released at 12 px / 80 ms: the Android-style fling continues at that speed and
    // eases to rest over a duration that grows with the release speed.
    let (distance, duration) = expected_fling(0.15);
    let expected_stop = -36.0 - distance;
    let mut previous = window.get_content_offset();
    let min_offset = window.get_content_visible_height() - window.get_content_height();
    assert!(
        min_offset < expected_stop - 1.0,
        "test swipe must not hit the bottom"
    );
    let mut previous_step = f32::INFINITY;
    // Sample at approximately 120 Hz: a few coarse samples can miss solver jumps.
    let mut elapsed = 0;
    while elapsed + 8 < duration as u64 {
        step_time(8);
        elapsed += 8;
        let current = window.get_content_offset();
        let step = previous - current;
        assert!(current >= min_offset);
        assert!(
            step >= -0.001 && step <= previous_step + 0.007,
            "the coast must not reverse or speed up at {elapsed} ms: {previous_step} -> {step}"
        );
        if elapsed == 8 {
            assert!(
                (step - 0.15 * 8.0).abs() < 0.04,
                "the coast starts at the finger's speed: {step}"
            );
        }
        previous = current;
        previous_step = step;
    }
    assert!(
        previous_step < 0.15,
        "the coast tapers to rest: last 8 ms moved {previous_step}"
    );
    step_time(8);
    let previous = window.get_content_offset();
    assert!(
        (previous - expected_stop).abs() < 0.01,
        "the coast stops at the projected position: {previous} vs {expected_stop}"
    );

    // A diagonal swipe may move vertically, but must never shift sideways.
    let clear_x = window.get_first_clear_x();
    let position = slint::LogicalPosition::new(220.0, 500.0);
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    step_time(60);
    let position = slint::LogicalPosition::new(160.0, 590.0);
    adapter.dispatch_event(WindowEvent::PointerMoved { position });
    // 90 px down from about -43 px: the content follows until it clamps at the top.
    assert!(window.get_content_offset() > previous + 40.0);
    assert!((window.get_first_clear_x() - clear_x).abs() < 0.01);
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    step_time(750);
    assert!(
        window.get_content_offset().abs() < 1.0,
        "inertia clamps at the top"
    );

    let wheel = |delta_y| {
        adapter.dispatch_event(WindowEvent::PointerScrolled {
            position: pos(230.0),
            delta_x: 0.0,
            delta_y,
        });
        step_time(16);
    };
    wheel(-160.0);
    let main_offset = window.get_content_offset();
    assert!((main_offset + 160.0).abs() < 1.0);
    let swipe_page = || {
        adapter.dispatch_event(WindowEvent::PointerPressed {
            position: pos(260.0),
            button: PointerEventButton::Left,
        });
        step_time(60);
        adapter.dispatch_event(WindowEvent::PointerMoved {
            position: pos(160.0),
        });
        adapter.dispatch_event(WindowEvent::PointerReleased {
            position: pos(160.0),
            button: PointerEventButton::Left,
        });
        step_time(750);
    };
    // A shorter viewport makes both secondary pages scrollable.
    snapshot(&adapter, "edge-scroll-short", 390, 360);
    window.set_show_settings(true);
    snapshot(&adapter, "edge-scroll-settings", 390, 360);
    swipe_page();
    assert!(window.get_settings_offset() < -1.0);
    window.set_show_settings(false);
    window.set_show_about(true);
    snapshot(&adapter, "edge-scroll-about", 390, 360);
    swipe_page();
    assert!(window.get_about_offset() < -1.0);
    window.set_show_about(false);
    snapshot(&adapter, "edge-scroll-return", 390, 360);
    assert!((window.get_content_offset() - main_offset).abs() < 1.0);
    wheel(-10_000.0);
    let bottom = window.get_content_visible_height() - window.get_content_height();
    assert!((window.get_content_offset() - bottom).abs() < 1.0);

    // A quick flick (16 px every 8 ms) travels much further and coasts for longer.
    let (distance, duration) = expected_fling(2.0);
    assert!(
        bottom + 96.0 + distance < -1.0,
        "test flick must not hit the top"
    );
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position: pos(300.0),
        button: PointerEventButton::Left,
    });
    for step in 1..=6 {
        step_time(8);
        adapter.dispatch_event(WindowEvent::PointerMoved {
            position: pos(300.0 + 16.0 * step as f32),
        });
    }
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position: pos(396.0),
        button: PointerEventButton::Left,
    });
    let released = window.get_content_offset();
    let expected_stop = released + distance;
    step_time(8);
    let first_step = window.get_content_offset() - released;
    assert!(
        (first_step - 16.0).abs() < 0.5,
        "a fast flick keeps the finger's speed: {first_step}"
    );
    step_time(742);
    assert!(
        expected_stop - window.get_content_offset() > 5.0,
        "a fast flick is still coasting at 750 ms"
    );
    step_time(duration as u64);
    assert!(
        (window.get_content_offset() - expected_stop).abs() < 0.05,
        "the fast flick stops at the projected position: {} vs {expected_stop}",
        window.get_content_offset()
    );

    // Resting the finger before lifting it leaves the content where it is.
    let rested = window.get_content_offset();
    adapter.dispatch_event(WindowEvent::PointerPressed {
        position: pos(300.0),
        button: PointerEventButton::Left,
    });
    for step in 1..=4 {
        step_time(10);
        adapter.dispatch_event(WindowEvent::PointerMoved {
            position: pos(300.0 - 10.0 * step as f32),
        });
    }
    step_time(60);
    adapter.dispatch_event(WindowEvent::PointerReleased {
        position: pos(260.0),
        button: PointerEventButton::Left,
    });
    step_time(500);
    assert!(
        (window.get_content_offset() - (rested - 40.0)).abs() < 0.01,
        "no fling after the finger rested: {}",
        window.get_content_offset()
    );
    window.hide().unwrap();
}

/// Android OverScroller spline fling: `(distance px, duration ms)` for a speed in px/ms.
fn expected_fling(speed: f32) -> (f32, f32) {
    let deceleration = (0.78f32).ln() / (0.9f32).ln();
    let friction = 0.015 * 9.80665 * 39.37 * 160.0 * 0.84;
    let duration = 1000.0 * ((0.35 * speed * 1000.0 / friction).ln() / (deceleration - 1.0)).exp();
    let distance = 0.35 * speed * duration;
    (distance, (distance / (0.35 * speed)).round())
}

fn key(adapter: &MinimalSoftwareWindow, text: &str) {
    adapter.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    adapter.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

fn coefficient(window: &MainWindow, index: usize) -> slint::SharedString {
    window.get_models().row_data(index).unwrap().coefficient
}

#[test]
fn taps_and_vertical_swipes_dismiss_editing_without_eating_input() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    window.show().unwrap();
    snapshot(&adapter, "dismiss-editing-start", 390, 844);
    let focused = || WindowInner::from_pub(window.window()).text_input_focused();
    let name_y = window.get_first_name_y();
    let field_y = window.get_first_field_y();

    click(&adapter, 100.0, name_y);
    assert!(focused(), "tap an input to begin editing");
    click(&adapter, 120.0, name_y);
    assert!(
        focused(),
        "another tap in the same field can move its cursor"
    );
    click(&adapter, 120.0, field_y);
    assert!(focused(), "tap another input to switch directly");
    key(&adapter, "2");
    assert_eq!(window.get_first_field_text(), "2");
    // Card padding lies inside the scroll view but outside any input.
    click(&adapter, 16.0, field_y);
    assert!(!focused(), "a tap outside the input dismisses editing");
    key(&adapter, "7");
    assert_eq!(window.get_first_field_text(), "2");

    click(&adapter, 100.0, name_y);
    assert!(focused());
    click(&adapter, 5.0, 25.0);
    assert!(!focused(), "the window margin also dismisses editing");

    for (dy, expected_offset) in [(24.0, 0.0), (-36.0, -36.0)] {
        click(&adapter, 100.0, name_y);
        assert!(focused(), "it is possible to edit again");
        adapter.dispatch_event(WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(100.0, name_y),
            button: PointerEventButton::Left,
        });
        let position = slint::LogicalPosition::new(100.0, name_y + dy);
        adapter.dispatch_event(WindowEvent::PointerMoved { position });
        assert!(
            !focused(),
            "the swipe must blur before finger-up, even at an edge"
        );
        assert!((window.get_content_offset() - expected_offset).abs() < 1.0);
        adapter.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        assert!(!focused(), "releasing a swipe must not reopen the input");
    }
    assert_eq!(window.get_first_field_text(), "2");
    window.hide().unwrap();
}

#[test]
fn tapped_buttons_show_no_focus_ring_but_keyboard_focus_does() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    window.show().unwrap();
    snapshot(&adapter, "focus-ring-start", 390, 844);
    let has_prices = || window.get_clear_states().row_data(0).unwrap().has_prices;

    click(&adapter, 120.0, window.get_first_field_y());
    key(&adapter, "3");
    assert!(has_prices());
    click(
        &adapter,
        window.get_first_clear_x(),
        window.get_first_clear_y(),
    );
    assert!(
        !has_prices(),
        "the tap clears the group and disables its button"
    );
    assert!(
        !window.get_first_clear_focus_ring(),
        "a tapped, now-disabled button keeps no focus ring"
    );
    window.invoke_undo_clear_model_requested(0);
    assert!(has_prices());
    assert!(
        !window.get_first_clear_focus_ring(),
        "re-enabling the button does not bring back a stale ring"
    );

    let mut reached = false;
    for _ in 0..40 {
        key(&adapter, "\t");
        if window.get_first_clear_focus_ring() {
            reached = true;
            break;
        }
    }
    assert!(reached, "tab navigation still shows the focus ring");
    window.hide().unwrap();
}

#[test]
fn soft_keyboard_resize_keeps_the_focused_editor_visible_and_editable() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    window.show().unwrap();
    snapshot(&adapter, "reveal-start", 390, 844);
    let focused = || WindowInner::from_pub(window.window()).text_input_focused();
    let field_visible = || {
        let y = window.get_first_field_y();
        let top = window.get_scroll_top();
        y - 20.0 >= top && y + 20.0 <= top + window.get_content_visible_height()
    };

    click(&adapter, 120.0, window.get_first_field_y());
    assert!(focused());
    assert!(field_visible());
    assert!(
        (window.get_content_offset()).abs() < 0.01,
        "a visible field does not scroll"
    );

    // The keyboard takes the lower part of the window: the field would sit below it.
    let height = (window.get_first_field_y() - 40.0).max(320.0);
    assert!(
        window.get_first_field_y() + 20.0 > height,
        "test resize must hide the field"
    );
    snapshot(&adapter, "reveal-keyboard", 390, height as u32);
    assert!(
        field_visible(),
        "the form scrolls the focused field above the keyboard"
    );
    assert!(window.get_content_offset() < -1.0);
    key(&adapter, "5");
    assert!(focused(), "typing keeps focus and the keyboard open");
    assert_eq!(window.get_first_field_text(), "5");

    // Hiding the keyboard leaves the form where it is and the editor focused.
    snapshot(&adapter, "reveal-restored", 390, 844);
    assert!(focused() && field_visible());
    window.hide().unwrap();
}

#[test]
fn android_ime_replacements_keep_decimal_input_and_validation() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    let input = window.global::<PriceInput>();
    assert!(
        !input.get_android_ime_workaround(),
        "desktop keeps decimal mode"
    );
    window.show().unwrap();
    snapshot(&adapter, "android-ime-input", 390, 844);
    click(&adapter, 180.0, window.get_first_field_y());
    key(&adapter, "x");
    assert!(window.get_first_field_text().is_empty());
    input.set_android_ime_workaround(true);

    // Slint 1.14.1's Android NativeActivity backend commits the entire field,
    // not just the last typed character. Cursor and anchor are UTF-8 offsets.
    for (text, cursor, expected, error) in [
        ("7", 1, "7", ""),
        ("7.", 2, "7", ""),
        ("7.2", 3, "7.2", ""),
        ("7.25", 4, "7.25", ""),
        ("7.125", 3, "7.125", ""),
        ("7.25", 2, "7.25", ""),
        ("７．２５", 12, "7.25", ""),
        ("7.x", 3, "—", "请输入有效数字"),
        (".5", 2, "0.5", ""),
    ] {
        let result = WindowInner::from_pub(window.window()).process_key_input(KeyEvent {
            event_type: KeyEventType::CommitComposition,
            text: text.into(),
            replacement_range: Some(i32::MIN..i32::MAX),
            cursor_position: Some(cursor),
            anchor_position: Some(cursor),
            ..Default::default()
        });
        assert_eq!(result, KeyEventResult::EventAccepted, "IME commit {text:?}");
        assert_eq!(window.get_first_field_text(), text);
        let field = window
            .get_models()
            .row_data(0)
            .unwrap()
            .fields
            .row_data(0)
            .unwrap();
        assert_eq!(field.value, text);
        assert_eq!(field.error, error);
        assert_eq!(coefficient(&window, 0), expected);
    }
    window.hide().unwrap();
}

fn top(adapter: &MinimalSoftwareWindow, window: &MainWindow, height: f32) {
    for _ in 0..100 {
        if window.get_content_offset().abs() < 2.0 {
            break;
        }
        drag(adapter, 20.0, window.get_scroll_top() + 20.0, height - 25.0);
    }
    assert!(
        window.get_content_offset().abs() < 2.0,
        "reverse drag reaches top"
    );
}

#[test]
fn clear_confirmation_protects_prices_and_group_undo() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    window.show().unwrap();
    window.set_text_size(20);
    snapshot(&adapter, "clear-empty", 320, 360);

    let clear_all = |adapter: &MinimalSoftwareWindow| {
        click(
            adapter,
            window.get_clear_all_button_x(),
            window.get_clear_all_button_y(),
        );
    };
    let cancel = |adapter: &MinimalSoftwareWindow| {
        click(
            adapter,
            window.get_clear_cancel_button_x(),
            window.get_clear_cancel_button_y(),
        );
    };
    let status = |index| window.get_clear_states().row_data(index).unwrap();
    assert!(!window.get_can_clear_all());
    clear_all(&adapter);
    window.invoke_clear_requested();
    assert!(!window.get_show_clear_confirmation());
    assert!(window.get_clear_feedback().is_empty());
    assert!(!status(0).has_prices && !status(0).can_undo);

    window.invoke_field_edited(0, 0, " ３.５ ".into());
    window.invoke_field_edited(0, 1, "无效值".into());
    window.invoke_field_edited(1, 2, "8".into());
    window.invoke_clear_confirmed(); // A stray confirmation cannot clear an active form.
    assert!(status(0).has_prices && status(1).has_prices);
    window.invoke_clear_model_requested(0);
    window.invoke_clear_model_requested(0); // Do not replace the existing snapshot.
    assert!(!status(0).has_prices && status(0).can_undo);
    assert!(status(0).feedback.contains("退出前可撤销"));
    window.invoke_name_edited(0, "新模型名".into());
    window.invoke_settings_edited(true, 20);
    window.invoke_field_edited(1, 2, "9".into());
    assert!(status(0).can_undo);

    clear_all(&adapter);
    assert!(window.get_show_clear_confirmation());
    assert!(status(0).can_undo && status(1).has_prices);
    snapshot(&adapter, "clear-confirm-narrow", 320, 360);
    assert_touch_target(
        "confirm clear",
        [
            window.get_clear_confirm_button_x(),
            window.get_clear_confirm_button_y(),
            window.get_clear_confirm_button_width(),
            window.get_clear_confirm_button_height(),
        ],
        [320.0, 360.0],
    );
    cancel(&adapter);
    assert!(!window.get_show_clear_confirmation());
    assert!(status(0).can_undo && status(1).has_prices);

    clear_all(&adapter);
    key(&adapter, " "); // Default keyboard focus must be on Cancel, not Confirm.
    assert!(!window.get_show_clear_confirmation());
    assert!(status(0).can_undo && status(1).has_prices);
    clear_all(&adapter);
    key(&adapter, "\u{001b}");
    assert!(!window.get_show_clear_confirmation());
    assert!(status(0).can_undo && status(1).has_prices);

    window.invoke_clear_model_requested(1);
    assert!(status(0).can_undo && status(1).can_undo);
    assert!(!window.get_can_clear_all());
    clear_all(&adapter);
    assert!(!window.get_show_clear_confirmation());
    window.invoke_undo_clear_model_requested(0);
    window.invoke_undo_clear_model_requested(0); // Each successful undo is one-shot.
    assert!(status(0).has_prices && !status(0).can_undo && status(1).can_undo);
    let model = window.get_models().row_data(0).unwrap();
    assert_eq!(model.name, "新模型名");
    assert_eq!(model.fields.row_data(0).unwrap().value, " ３.５ ");
    assert_eq!(model.fields.row_data(1).unwrap().value, "无效值");
    assert!(!model.fields.row_data(1).unwrap().error.is_empty());

    window.invoke_clear_model_requested(0);
    window.invoke_field_edited(0, 0, "".into()); // Unchanged value is not an edit.
    assert!(status(0).can_undo);
    window.invoke_field_edited(0, 0, "5".into());
    assert!(!status(0).can_undo);
    assert!(status(0).feedback.contains("撤销已失效"));
    window.invoke_undo_clear_model_requested(0);
    assert_eq!(coefficient(&window, 0), "5");
    window.invoke_field_edited(0, 0, "".into());
    window.invoke_undo_clear_model_requested(0);
    assert_eq!(
        coefficient(&window, 0),
        "—",
        "erase must not revive stale undo"
    );
    assert!(!status(0).can_undo && status(1).can_undo);

    window.invoke_field_edited(0, 0, " ".into()); // Stored whitespace can still be cleared.
    assert!(window.get_can_clear_all());
    clear_all(&adapter);
    click_confirm_clear(&adapter, &window);
    assert!(!window.get_can_clear_all() && !status(1).can_undo);
    assert!(window.get_clear_feedback().contains("已清空全部价格"));
    window.invoke_undo_clear_model_requested(1);
    assert!(!status(1).has_prices);
    assert_eq!(window.get_models().row_data(0).unwrap().name, "新模型名");
    assert!(window.get_dark_mode());
    assert_eq!(window.get_text_size(), 20);
    window.hide().unwrap();
}

#[test]
fn closer_coefficients_use_the_same_distinct_precision_in_cards_and_ranking() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter))).unwrap();
    let window = create_window().unwrap();
    for (model, output) in ["2.00004", "2.00002"].into_iter().enumerate() {
        for (field, text) in [(0, "0"), (1, output), (4, "0")] {
            window.invoke_field_edited(model as i32, field, text.into());
        }
    }
    assert_eq!(window.get_winner(), 2);
    assert_eq!(coefficient(&window, 0), "2.00004");
    assert_eq!(coefficient(&window, 1), "2.00002");
    assert_eq!(
        window.get_ranking().row_data(0).unwrap().coefficient,
        "2.00002"
    );
    assert_eq!(
        window.get_ranking().row_data(1).unwrap().coefficient,
        "2.00004"
    );
}

#[test]
fn mobile_ui_callbacks_rendering_and_resizing() {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    // create_window is intentionally memory-only: no test touches real app storage.
    let window = create_window().unwrap();
    window.show().unwrap();
    assert_eq!(window.get_models().row_count(), 2);
    assert_eq!(window.get_ranking().row_count(), 0);
    for model in window.get_models().iter() {
        assert_eq!(model.fields.row_count(), 5);
        assert_eq!(model.coefficient, "—");
    }
    for (index, text) in ["3", "15", "3.75", "0.3", "80"].iter().enumerate() {
        window.invoke_field_edited(0, index as i32, (*text).into());
    }
    window.invoke_field_edited(1, 1, "20".into());
    assert_eq!(window.get_winner(), 0);
    assert_eq!(window.get_ranking_title(), "价格系数预览");
    assert!(window.get_models().row_data(1).unwrap().estimate);
    assert!(window
        .get_ranking()
        .iter()
        .all(|row| row.place.is_empty() && !row.best && row.saving.is_empty()));
    window.invoke_field_edited(1, 0, "0".into());
    window.invoke_field_edited(1, 4, "0".into());
    assert_eq!(window.get_winner(), 1);
    assert_eq!(window.get_ranking_title(), "价格排名");
    assert!(!window.get_models().row_data(1).unwrap().estimate);
    assert_eq!(coefficient(&window, 0), "6.84");
    assert_eq!(coefficient(&window, 1), "20");
    assert!(window.get_models().row_data(2).is_none());
    assert!(window.get_models().row_data(3).is_none());
    assert!(window.get_ranking().row_data(0).unwrap().best);
    assert_eq!(
        window.get_ranking().row_data(0).unwrap().coefficient,
        "6.84"
    );
    assert_eq!(
        window
            .get_models()
            .row_data(0)
            .unwrap()
            .fields
            .row_data(4)
            .unwrap()
            .value,
        "80"
    );
    snapshot(&adapter, "light", 390, 844);
    snapshot(&adapter, "narrow", 320, 640);
    assert_toolbar(&window, 320.0, 640.0);
    snapshot(&adapter, "keyboard", 390, 360);
    assert_toolbar(&window, 390.0, 360.0);
    window.set_dark_mode(true);
    snapshot(&adapter, "dark", 390, 844);
    assert!(window.global::<Theme>().get_dark());
    window.invoke_field_edited(0, 4, "101".into());
    assert_eq!(coefficient(&window, 0), "—");
    assert_eq!(coefficient(&window, 1), "20");
    assert!(!window
        .get_models()
        .row_data(0)
        .unwrap()
        .fields
        .row_data(4)
        .unwrap()
        .error
        .is_empty());
    snapshot(&adapter, "invalid", 390, 844);
    window.invoke_field_edited(0, 4, "８０％".into());
    assert_eq!(coefficient(&window, 0), "6.84");
    window.invoke_name_edited(1, "第二个模型".into());
    assert_eq!(window.get_models().row_data(1).unwrap().name, "第二个模型");
    window.invoke_clear_model_requested(1);
    assert_eq!(coefficient(&window, 1), "—");
    assert_eq!(window.get_ranking().row_count(), 1);
    assert_eq!(coefficient(&window, 0), "6.84");
    window.invoke_clear_requested();
    assert!(window.get_show_clear_confirmation());
    assert_eq!(window.get_ranking().row_count(), 1);
    window.invoke_clear_confirmed();
    assert_eq!(window.get_ranking().row_count(), 0);
    for model in window.get_models().iter() {
        assert_eq!(model.coefficient, "—");
        for row in model.fields.iter() {
            assert!(row.value.is_empty() && row.error.is_empty());
        }
    }

    window.set_dark_mode(false);
    window.set_text_size(12);
    snapshot(&adapter, "small-toolbar", 320, 640);
    assert_toolbar(&window, 320.0, 640.0);
    window.set_text_size(14);
    window.invoke_field_edited(1, 0, "8".into());
    snapshot(&adapter, "before-clear-click", 390, 844);
    assert_toolbar(&window, 390.0, 844.0);
    click(
        &adapter,
        window.get_clear_all_button_x(),
        window.get_clear_all_button_y(),
    );
    assert!(window.get_show_clear_confirmation());
    assert_eq!(
        coefficient(&window, 1),
        "8",
        "request does not clear prices"
    );
    snapshot(&adapter, "confirm-clear", 390, 844);
    click_confirm_clear(&adapter, &window);
    assert_eq!(
        window.get_ranking().row_count(),
        0,
        "real confirm click empties ranking"
    );
    assert_eq!(coefficient(&window, 1), "—");
    snapshot(&adapter, "cleared", 390, 844);
    // Fixed two-row toolbar at scale 1: Settings, About, Clear all.
    click(
        &adapter,
        window.get_settings_button_x(),
        window.get_settings_button_y(),
    );
    assert!(window.get_show_settings());
    snapshot(&adapter, "settings", 390, 844);
    // Observe actual clicked values while forwarding the normal settings contract.
    let settings_calls = Rc::new(Cell::new(0));
    let observed = Rc::new(Cell::new((false, 14)));
    let calls = settings_calls.clone();
    let values = observed.clone();
    let weak = window.as_weak();
    window.on_settings_edited(move |dark, size| {
        calls.set(calls.get() + 1);
        values.set((dark, size));
        if let Some(window) = weak.upgrade() {
            window.set_dark_mode(dark);
            window.set_text_size(size);
        }
    });
    click(&adapter, 180.0, window.get_theme_button_y());
    assert!(window.get_dark_mode());
    assert!(window.global::<Theme>().get_dark());
    assert_eq!(observed.get(), (true, 14));
    click(
        &adapter,
        window.get_larger_button_x(),
        window.get_larger_button_y(),
    );
    assert_eq!(window.get_text_size(), 15);
    assert_eq!(observed.get(), (true, 15));
    assert_eq!(settings_calls.get(), 2);
    window.set_text_size(14);
    assert_touch_target(
        "settings_close_button",
        [
            window.get_settings_close_button_x(),
            window.get_settings_close_button_y(),
            window.get_settings_close_button_width(),
            window.get_settings_close_button_height(),
        ],
        [390.0, 844.0],
    );
    click(
        &adapter,
        window.get_settings_close_button_x(),
        window.get_settings_close_button_y(),
    );
    assert!(!window.get_show_settings());
    click(
        &adapter,
        window.get_about_button_x(),
        window.get_about_button_y(),
    );
    assert!(window.get_show_about());
    snapshot(&adapter, "about-click", 390, 844);
    let project_opened = Rc::new(Cell::new(false));
    let opened = project_opened.clone();
    window.on_open_project_requested(move || opened.set(true));
    click(&adapter, 180.0, window.get_project_button_y());
    assert!(
        project_opened.get(),
        "project button calls external browser callback"
    );
    assert_touch_target(
        "about_close_button",
        [
            window.get_about_close_button_x(),
            window.get_about_close_button_y(),
            window.get_about_close_button_width(),
            window.get_about_close_button_height(),
        ],
        [390.0, 844.0],
    );
    click(
        &adapter,
        window.get_about_close_button_x(),
        window.get_about_close_button_y(),
    );
    assert!(!window.get_show_about());

    top(&adapter, &window, 844.0);
    snapshot(&adapter, "input-start", 390, 844);
    let field_y = window.get_first_field_y();
    assert!(
        field_y > window.get_scroll_top() && field_y < 800.0,
        "first input is visible: {field_y}"
    );
    click(&adapter, 180.0, field_y);
    key(&adapter, "7");
    assert_eq!(
        window.get_first_field_text(),
        "7",
        "visible editor receives typed value"
    );
    assert_eq!(
        coefficient(&window, 0),
        "7",
        "real input event changes coefficient"
    );
    click(
        &adapter,
        window.get_first_clear_x(),
        window.get_first_clear_y(),
    );
    assert_eq!(coefficient(&window, 0), "—", "real per-model clear button");
    assert_eq!(window.get_ranking().row_count(), 0);
    snapshot(&adapter, "typed-per-model-cleared", 390, 844);
    assert!(
        window.get_first_field_text().is_empty(),
        "per-model clear must empty the visible editor after actual typing"
    );
    click(
        &adapter,
        window.get_first_clear_x(),
        window.get_first_clear_y(),
    );
    assert!(
        window.get_first_field_text().is_empty(),
        "repeat clear is a no-op"
    );
    click(
        &adapter,
        window.get_first_undo_clear_x(),
        window.get_first_undo_clear_y(),
    );
    snapshot(&adapter, "typed-per-model-restored", 390, 844);
    assert_eq!(window.get_first_field_text(), "7");
    assert!(window
        .get_clear_states()
        .row_data(0)
        .unwrap()
        .feedback
        .contains("已恢复"));
    click(
        &adapter,
        window.get_first_clear_x(),
        window.get_first_clear_y(),
    );
    snapshot(&adapter, "typed-per-model-cleared-again", 390, 844);
    // Repeated edits after clearing must keep both directions alive, including
    // external model changes while the editor is focused and invalid text.
    click(&adapter, 180.0, window.get_first_field_y());
    key(&adapter, "9");
    assert_eq!(window.get_first_field_text(), "9");
    assert_eq!(coefficient(&window, 0), "9");
    window.invoke_field_edited(0, 0, "12".into());
    snapshot(&adapter, "focused-external-update", 390, 844);
    assert_eq!(window.get_first_field_text(), "12");
    key(&adapter, "\u{f72b}"); // End
    key(&adapter, "\u{0008}");
    key(&adapter, "\u{0008}");
    key(&adapter, "-");
    key(&adapter, "3");
    assert_eq!(window.get_first_field_text(), "-3");
    assert_eq!(coefficient(&window, 0), "—");
    click(
        &adapter,
        window.get_clear_all_button_x(),
        window.get_clear_all_button_y(),
    );
    click_confirm_clear(&adapter, &window);
    snapshot(&adapter, "typed-all-cleared", 390, 844);
    assert!(
        window.get_first_field_text().is_empty(),
        "clear-all must empty an edited invalid field on screen"
    );
    assert_eq!(window.get_ranking().row_count(), 0);
    click(&adapter, 180.0, window.get_first_field_y());
    key(&adapter, "4");
    assert_eq!(window.get_first_field_text(), "4");
    assert_eq!(coefficient(&window, 0), "4");
    click(
        &adapter,
        window.get_clear_all_button_x(),
        window.get_clear_all_button_y(),
    );
    click_confirm_clear(&adapter, &window);
    snapshot(&adapter, "typed-all-cleared-again", 390, 844);
    assert!(
        window.get_first_field_text().is_empty(),
        "repeated clear-all must stay synchronized"
    );
    // Exercise text editing, not only an invoked Rust callback.
    click(&adapter, 180.0, window.get_first_name_y());
    key(&adapter, "甲");
    assert!(window.get_models().row_data(0).unwrap().name.contains('甲'));
    window.invoke_name_edited(0, "甲".repeat(29).into());
    snapshot(&adapter, "name-limit-start", 390, 844);
    click(&adapter, 180.0, window.get_first_name_y());
    key(&adapter, "\u{f72b}"); // End: append to the model name, independent of click cursor position.
    key(&adapter, "乙");
    assert_eq!(window.get_first_name_text().chars().count(), 30);
    key(&adapter, "丙"); // The rejected 31st character must not remain in the visible editor.
    assert_eq!(window.get_first_name_text().chars().count(), 30);
    assert_eq!(
        window.get_first_name_text(),
        window.get_models().row_data(0).unwrap().name
    );
    key(&adapter, "\u{f72b}");
    for _ in 0..30 {
        key(&adapter, "\u{0008}");
    }
    assert!(
        window.get_first_name_text().is_empty(),
        "clearing a name must not force its fallback display name into the editor"
    );
    assert!(window.get_models().row_data(0).unwrap().name.is_empty());
    key(&adapter, "新");
    key(&adapter, "名");
    assert_eq!(window.get_first_name_text(), "新名");
    assert_eq!(window.get_models().row_data(0).unwrap().name, "新名");
    window.invoke_name_edited(0, "模型1".into());
    // Slint changed callbacks run on the next event/render, not in a Rust setter.
    snapshot(&adapter, "external-name-updated", 390, 844);
    assert_eq!(
        window.get_first_name_text(),
        "模型1",
        "external name changes remain synchronized after normalization"
    );
    snapshot(&adapter, "real-input", 390, 844);
    let before = window.get_content_offset();
    drag(&adapter, 20.0, 760.0, 330.0);
    assert!(
        window.get_content_offset() < before - 100.0,
        "finger drag must move content"
    );
    for _ in 0..30 {
        drag(&adapter, 20.0, 760.0, 330.0);
    }
    let bottom = window.get_content_visible_height() - window.get_content_height();
    assert!(
        window.get_content_offset() <= bottom + 2.0,
        "rankings and bottom content are reachable"
    );
    snapshot(&adapter, "drag-bottom", 390, 844);
    top(&adapter, &window, 844.0);
    snapshot(&adapter, "drag-top", 390, 844);
    let input_y = window.get_first_field_y();
    drag(&adapter, 180.0, input_y, window.get_scroll_top() + 20.0);
    assert!(
        window.get_content_offset() < -80.0,
        "editable field must not trap vertical drags"
    );
    snapshot(&adapter, "keyboard-drag-start", 390, 360);
    top(&adapter, &window, 360.0);
    assert!(
        window.get_content_visible_height() > 150.0,
        "keyboard-sized viewport remains useful"
    );
    for _ in 0..100 {
        drag(&adapter, 20.0, 335.0, window.get_scroll_top() + 20.0);
    }
    let keyboard_bottom = window.get_content_visible_height() - window.get_content_height();
    assert!(
        window.get_content_offset() <= keyboard_bottom + 2.0,
        "bottom reachable in keyboard viewport"
    );
    snapshot(&adapter, "keyboard-drag-bottom", 390, 360);

    // Unbroken Chinese names wrap instead of eliding; all pages scale together.
    for index in 0..2 {
        window.invoke_name_edited(
            index,
            "这是一个用于验证窄屏大字号仍然完整换行显示的超长中文模型名称"
                .repeat(3)
                .into(),
        );
    }
    window.set_text_size(20);
    window.set_dark_mode(false);
    snapshot(&adapter, "large-long-light", 320, 640);
    assert_toolbar(&window, 320.0, 640.0);
    assert!((window.global::<Theme>().get_scale() - 20.0 / 14.0).abs() < 0.01);
    top(&adapter, &window, 640.0);
    snapshot(&adapter, "large-long-top", 320, 640);
    window.set_dark_mode(true);
    snapshot(&adapter, "large-long-dark", 320, 640);
    window.set_show_settings(true);
    snapshot(&adapter, "settings-large-keyboard", 390, 360);
    assert_touch_target(
        "settings-close-large",
        [
            window.get_settings_close_button_x(),
            window.get_settings_close_button_y(),
            window.get_settings_close_button_width(),
            window.get_settings_close_button_height(),
        ],
        [390.0, 360.0],
    );
    assert!(window.get_settings_height() > window.get_settings_visible_height());
    for _ in 0..40 {
        drag(&adapter, 20.0, 330.0, 120.0);
    }
    assert!(
        window.get_settings_offset()
            <= window.get_settings_visible_height() - window.get_settings_height() + 2.0
    );
    snapshot(&adapter, "settings-bottom", 390, 360);
    window.set_show_settings(false);
    window.set_show_about(true);
    snapshot(&adapter, "about-large-keyboard", 390, 360);
    assert_touch_target(
        "about-close-large",
        [
            window.get_about_close_button_x(),
            window.get_about_close_button_y(),
            window.get_about_close_button_width(),
            window.get_about_close_button_height(),
        ],
        [390.0, 360.0],
    );
    assert!(window.get_about_height() > window.get_about_visible_height());
    for _ in 0..40 {
        drag(&adapter, 20.0, 330.0, 120.0);
    }
    assert!(
        window.get_about_offset()
            <= window.get_about_visible_height() - window.get_about_height() + 2.0
    );
    snapshot(&adapter, "about-bottom", 390, 360);
    window.hide().unwrap();
}
