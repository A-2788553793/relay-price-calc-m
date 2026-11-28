//! Android 系统浏览器与窗口刷新率接口；不需要额外权限。
use jni::{
    objects::{JObject, JValue},
    JavaVM,
};

pub(crate) type RefreshState = std::sync::Arc<std::sync::Mutex<RefreshRequest>>;

#[derive(Clone, Copy, Default)]
pub(crate) enum RefreshRequest {
    #[default]
    Pending,
    WindowUnavailable,
    DisplayQueryFailed,
    NoHigherMode,
    WindowSubmitted(f32),
    WindowRequestFailed(f32),
}

/// Submit only a window preference and do not block the native event loop.
pub(crate) fn request_window_refresh_rate(app: &slint::android::AndroidApp, state: RefreshState) {
    let ui_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let request = apply_window_refresh_rate(&ui_app);
        *state.lock().unwrap() = request;
    }));
}

fn apply_window_refresh_rate(app: &slint::android::AndroidApp) -> RefreshRequest {
    let Ok(display) = display_info(app) else {
        return RefreshRequest::DisplayQueryFailed;
    };
    let Some(rate) = crate::refresh_rate::choose(&display.same_resolution_rates) else {
        return RefreshRequest::NoHigherMode;
    };
    match set_window_refresh_rate(app, rate) {
        Ok(true) => RefreshRequest::WindowSubmitted(rate),
        Ok(false) => RefreshRequest::WindowUnavailable,
        Err(_) => RefreshRequest::WindowRequestFailed(rate),
    }
}

fn set_window_refresh_rate(
    app: &slint::android::AndroidApp,
    rate: f32,
) -> jni::errors::Result<bool> {
    // SAFETY: AndroidApp owns the live VM and the activity's global reference.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(12, |env| -> jni::errors::Result<bool> {
        let raw_activity = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        // SAFETY: borrow the global reference without letting the local frame own it.
        let activity: &JObject<'_> =
            unsafe { &*(&raw_activity as *const jni::sys::jobject).cast::<JObject<'_>>() };
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        if window.is_null() {
            return Ok(false);
        }
        let current = env
            .call_method(
                &window,
                "getAttributes",
                "()Landroid/view/WindowManager$LayoutParams;",
                &[],
            )?
            .l()?;
        let attrs = env.new_object("android/view/WindowManager$LayoutParams", "()V", &[])?;
        env.call_method(
            &attrs,
            "copyFrom",
            "(Landroid/view/WindowManager$LayoutParams;)I",
            &[JValue::Object(&current)],
        )?;
        env.set_field(&attrs, "preferredRefreshRate", "F", JValue::Float(rate))?;
        env.call_method(
            &window,
            "setAttributes",
            "(Landroid/view/WindowManager$LayoutParams;)V",
            &[JValue::Object(&attrs)],
        )?;
        Ok(true)
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result
}

struct DisplayInfo {
    width: i32,
    height: i32,
    active_mode_rate: f32,
    app_rate: f32,
    same_resolution_rates: Vec<f32>,
    other_resolution_peak: Option<f32>,
}

fn mode_dimensions(
    env: &mut jni::JNIEnv<'_>,
    mode: &JObject<'_>,
) -> jni::errors::Result<(i32, i32)> {
    Ok((
        env.call_method(mode, "getPhysicalWidth", "()I", &[])?.i()?,
        env.call_method(mode, "getPhysicalHeight", "()I", &[])?
            .i()?,
    ))
}

fn mode_rate(env: &mut jni::JNIEnv<'_>, mode: &JObject<'_>) -> jni::errors::Result<f32> {
    env.call_method(mode, "getRefreshRate", "()F", &[])?.f()
}

fn display_info(app: &slint::android::AndroidApp) -> jni::errors::Result<DisplayInfo> {
    // SAFETY: borrowed from the live AndroidApp, as for the browser integration below.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(16, |env| -> jni::errors::Result<DisplayInfo> {
        let raw_activity = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        // SAFETY: borrow AndroidApp's global reference; the frame owns only local references.
        let activity: &JObject<'_> =
            unsafe { &*(&raw_activity as *const jni::sys::jobject).cast::<JObject<'_>>() };
        let wm = env
            .call_method(
                activity,
                "getWindowManager",
                "()Landroid/view/WindowManager;",
                &[],
            )?
            .l()?;
        let display = env
            .call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?
            .l()?;
        let current = env
            .call_method(&display, "getMode", "()Landroid/view/Display$Mode;", &[])?
            .l()?;
        let (width, height) = mode_dimensions(env, &current)?;
        let active_mode_rate = mode_rate(env, &current)?;
        let app_rate = env
            .call_method(&display, "getRefreshRate", "()F", &[])?
            .f()?;
        let modes = jni::objects::JObjectArray::from(
            env.call_method(
                &display,
                "getSupportedModes",
                "()[Landroid/view/Display$Mode;",
                &[],
            )?
            .l()?,
        );
        let mut same_resolution_rates = Vec::new();
        let mut other_resolution_peak: Option<f32> = None;
        for i in 0..env.get_array_length(&modes)? {
            env.with_local_frame(4, |env| -> jni::errors::Result<()> {
                let mode = env.get_object_array_element(&modes, i)?;
                let rate = mode_rate(env, &mode)?;
                if rate.is_finite() && rate > 0.0 {
                    if mode_dimensions(env, &mode)? == (width, height) {
                        same_resolution_rates.push(rate);
                    } else {
                        other_resolution_peak =
                            Some(other_resolution_peak.map_or(rate, |peak| peak.max(rate)));
                    }
                }
                Ok(())
            })?;
        }
        same_resolution_rates.sort_unstable_by(f32::total_cmp);
        same_resolution_rates.dedup();
        Ok(DisplayInfo {
            width,
            height,
            active_mode_rate,
            app_rate,
            same_resolution_rates,
            other_resolution_peak,
        })
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result
}

pub(crate) fn refresh_diagnostics(
    app: &slint::android::AndroidApp,
    request: RefreshRequest,
) -> String {
    let rate_text = |rate: f32| format!("{rate:.2} Hz");
    let status = match request {
        RefreshRequest::Pending => "未触发".into(),
        RefreshRequest::WindowUnavailable => "没有可用窗口".into(),
        RefreshRequest::DisplayQueryFailed => "读取显示模式失败".into(),
        RefreshRequest::NoHigherMode => "同分辨率没有高于 60 Hz 的模式".into(),
        RefreshRequest::WindowSubmitted(rate) => {
            format!("窗口属性 {} 已提交（不代表屏幕已切换）", rate_text(rate))
        }
        RefreshRequest::WindowRequestFailed(rate) => {
            format!("窗口属性 {} 提交失败", rate_text(rate))
        }
    };
    let Ok(display) = display_info(app) else {
        return format!("上次请求：{status}\n当前显示信息读取失败");
    };
    let supported = if display.same_resolution_rates.is_empty() {
        "无".into()
    } else {
        display
            .same_resolution_rates
            .into_iter()
            .map(rate_text)
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let other_peak = display
        .other_resolution_peak
        .map_or_else(|| "无".into(), rate_text);
    format!(
        "上次请求：{status}\n当前模式：{} × {} @ {}\n系统向应用报告：{}\n同分辨率支持：{supported}\n其他分辨率最高：{other_peak}",
        display.width, display.height, rate_text(display.active_mode_rate), rate_text(display.app_rate),
    )
}
pub fn open_project(app: &slint::android::AndroidApp) -> Result<(), String> {
    // SAFETY: VM 与 Activity 由仍存活的 AndroidApp 提供；不获取引用所有权。
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }
        .map_err(|_| "无法连接系统浏览器接口")?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|_| "无法连接系统浏览器接口")?;
    let result = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
        let raw_activity = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        // SAFETY: JObject is repr(transparent) over jobject. Borrow AndroidApp's
        // global reference while app is alive; create a local reference in this frame.
        let borrowed: &JObject<'_> =
            unsafe { &*(&raw_activity as *const jni::sys::jobject).cast::<JObject<'_>>() };
        let activity = env.new_local_ref(borrowed)?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let url = env.new_string(crate::app::PROJECT_URL)?;
        let uri = env
            .call_static_method(
                "android/net/Uri",
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[JValue::Object(url.as_ref())],
            )?
            .l()?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[JValue::Object(action.as_ref()), JValue::Object(&uri)],
        )?;
        env.call_method(
            &activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    });
    if result.is_err() {
        // ActivityNotFound/SecurityException 不能遗留为 pending JNI exception。
        let _ = env.exception_clear();
        return Err("未能打开浏览器，请手动访问关于页项目地址".into());
    }
    Ok(())
}
