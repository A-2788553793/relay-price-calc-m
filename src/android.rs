//! Android 系统浏览器与窗口刷新率接口；不需要额外权限。
use jni::{
    objects::{JObject, JValue},
    JavaVM,
};

/// Submit only a window preference and do not block the native event loop.
pub(crate) fn request_window_refresh_rate(app: &slint::android::AndroidApp) {
    let ui_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        apply_window_refresh_rate(&ui_app);
    }));
}

fn apply_window_refresh_rate(app: &slint::android::AndroidApp) {
    let Ok(rates) = same_resolution_rates(app) else {
        return;
    };
    let Some(rate) = crate::refresh_rate::choose(&rates) else {
        return;
    };
    let _ = set_window_refresh_rate(app, rate);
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

fn same_resolution_rates(app: &slint::android::AndroidApp) -> jni::errors::Result<Vec<f32>> {
    // SAFETY: borrowed from the live AndroidApp, as for the browser integration below.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(16, |env| -> jni::errors::Result<Vec<f32>> {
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
        let modes = jni::objects::JObjectArray::from(
            env.call_method(
                &display,
                "getSupportedModes",
                "()[Landroid/view/Display$Mode;",
                &[],
            )?
            .l()?,
        );
        let mut rates = Vec::new();
        for i in 0..env.get_array_length(&modes)? {
            env.with_local_frame(4, |env| -> jni::errors::Result<()> {
                let mode = env.get_object_array_element(&modes, i)?;
                let rate = mode_rate(env, &mode)?;
                if rate.is_finite() && rate > 0.0 && mode_dimensions(env, &mode)? == (width, height)
                {
                    rates.push(rate);
                }
                Ok(())
            })?;
        }
        rates.sort_unstable_by(f32::total_cmp);
        rates.dedup();
        Ok(rates)
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result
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
