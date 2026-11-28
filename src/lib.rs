//! relay-price-calc-m 的计算核心及 Android 入口。
pub mod calc;
pub mod model;
pub mod storage;

#[cfg(feature = "ui")]
pub mod app;

#[cfg(all(target_os = "android", feature = "ui"))]
mod android;

#[cfg(any(test, all(target_os = "android", feature = "ui")))]
mod refresh_rate;

#[cfg(all(target_os = "android", feature = "ui"))]
#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    use slint::android::android_activity::{MainEvent, PollEvent};

    let refresh_app = app.clone();
    let refresh_request = android::RefreshState::default();
    let last_request = refresh_request.clone();
    slint::android::init_with_event_listener(app.clone(), move |event| {
        if matches!(
            event,
            PollEvent::Main(MainEvent::InitWindow { .. } | MainEvent::GainedFocus)
        ) {
            #[cfg(feature = "android-refresh-window-120-test")]
            android::request_window_refresh_rate(&refresh_app, last_request.clone());
            #[cfg(not(feature = "android-refresh-window-120-test"))]
            {
                let request = android::request_high_refresh_rate(&refresh_app);
                *last_request.lock().unwrap() = request;
            }
        }
    })
    .expect("Android 界面初始化失败");
    app::run_android(app, refresh_request).expect("手机界面运行失败");
}
