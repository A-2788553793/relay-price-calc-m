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
    slint::android::init_with_event_listener(app.clone(), move |event| {
        if matches!(
            event,
            PollEvent::Main(MainEvent::InitWindow { .. } | MainEvent::GainedFocus)
        ) {
            android::request_window_refresh_rate(&refresh_app);
        }
    })
    .expect("Android 界面初始化失败");
    app::run_android(app).expect("手机界面运行失败");
}
