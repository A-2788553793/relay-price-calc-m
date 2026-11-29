#![cfg(all(feature = "ui", not(target_os = "android")))]
//! The Android cursor handle is drawn by Java at the cursor position sent with
//! input-method requests. MinimalSoftwareWindow drops those requests, so this
//! test window records them.

use i_slint_core::window::{InputMethodRequest, WindowAdapterInternal};
use relay_price_calc_m::app::create_window;
use slint::{
    platform::{
        software_renderer::SoftwareRenderer, Platform, PointerEventButton, Renderer, WindowAdapter,
        WindowEvent,
    },
    ComponentHandle, PhysicalSize, Rgb8Pixel, Window, WindowSize,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

struct ImeWindow {
    window: Window,
    renderer: SoftwareRenderer,
    size: Cell<PhysicalSize>,
    /// Window y of the text cursor in every Enable/Update request.
    cursor_y: RefCell<Vec<f32>>,
}

impl WindowAdapter for ImeWindow {
    fn window(&self) -> &Window {
        &self.window
    }
    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
    fn size(&self) -> PhysicalSize {
        self.size.get()
    }
    fn set_size(&self, size: WindowSize) {
        let scale = self.window.scale_factor();
        self.size.set(size.to_physical(scale));
        self.window.dispatch_event(WindowEvent::Resized {
            size: size.to_logical(scale),
        });
    }
    fn internal(&self, _: i_slint_core::InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

impl WindowAdapterInternal for ImeWindow {
    fn input_method_request(&self, request: InputMethodRequest) {
        if let InputMethodRequest::Enable(props) | InputMethodRequest::Update(props) = request {
            self.cursor_y.borrow_mut().push(props.cursor_rect_origin.y);
        }
    }
}

struct Headless(Rc<ImeWindow>);
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn render(adapter: &ImeWindow, width: u32, height: u32) {
    adapter.set_size(PhysicalSize::new(width, height).into());
    slint::platform::update_timers_and_animations();
    let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
    adapter.renderer.render(&mut pixels, width as usize);
}

#[test]
fn cursor_handle_follows_an_editor_scrolled_above_the_soft_keyboard() {
    let adapter = Rc::new_cyclic(|weak: &Weak<ImeWindow>| ImeWindow {
        window: Window::new(weak.clone()),
        renderer: SoftwareRenderer::new(),
        size: Cell::default(),
        cursor_y: RefCell::default(),
    });
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).unwrap();
    let window = create_window().unwrap();
    window.show().unwrap();
    render(&adapter, 390, 844);

    let field_y = window.get_first_field_y();
    let position = slint::LogicalPosition::new(120.0, field_y);
    for event in [
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    ] {
        adapter.window.dispatch_event(event);
    }
    render(&adapter, 390, 844);
    let shown = *adapter.cursor_y.borrow().last().expect("focus enables IME");

    // The keyboard shrinks the window; the form scrolls the editor into view.
    let height = (field_y - 40.0).max(320.0) as u32;
    render(&adapter, 390, height);
    let moved = window.get_first_field_y() - field_y;
    assert!(moved < -1.0, "the form scrolled the editor up");
    let handle = *adapter.cursor_y.borrow().last().unwrap();
    assert!(
        (handle - (shown + moved)).abs() < 0.5,
        "IME cursor y {handle} must follow the editor ({shown} + {moved})"
    );

    // Unmoved, unchanged editors do not spam the input method.
    let sent = adapter.cursor_y.borrow().len();
    render(&adapter, 390, height);
    assert_eq!(adapter.cursor_y.borrow().len(), sent);
    window.hide().unwrap();
}
