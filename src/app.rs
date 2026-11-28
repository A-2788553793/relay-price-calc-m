use crate::{
    model::{FormState, FIELDS, MODEL_COUNT},
    storage::{AppConfig, ConfigStore, MAX_TEXT_SIZE, MIN_TEXT_SIZE},
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc};

slint::include_modules!();
pub const PROJECT_URL: &str = "https://github.com/A-2788553793/relay-price-calc-m";

struct UiModels {
    cards: Rc<VecModel<ModelCard>>,
    fields: [Rc<VecModel<PriceField>>; MODEL_COUNT],
    ranking: Rc<VecModel<RankingRow>>,
}

impl UiModels {
    fn new() -> Self {
        let fields = std::array::from_fn(|_| {
            Rc::new(VecModel::from(
                FIELDS
                    .iter()
                    .enumerate()
                    .map(|(index, label)| PriceField {
                        label: (*label).into(),
                        value: "".into(),
                        error: "".into(),
                        unit: if index == 4 { "%".into() } else { "".into() },
                    })
                    .collect::<Vec<_>>(),
            ))
        });
        let cards = Rc::new(VecModel::from(
            fields
                .iter()
                .map(|fields| ModelCard {
                    fields: ModelRc::from(fields.clone()),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ));
        Self {
            cards,
            fields,
            ranking: Rc::new(VecModel::default()),
        }
    }
}

fn refresh(window: &MainWindow, state: &FormState, models: &UiModels) {
    let evaluated = state.evaluate();
    let ranking = &evaluated.ranking;
    for (model_index, model) in models.fields.iter().enumerate() {
        let result = &evaluated.models[model_index];
        for field_index in 0..FIELDS.len() {
            let mut row = model.row_data(field_index).expect("固定五个字段");
            let value = state.models[model_index].values[field_index].as_str();
            let error = result.field_errors[field_index];
            if row.value.as_str() != value || row.error.as_str() != error {
                row.value = value.into();
                row.error = error.into();
                model.set_row_data(field_index, row);
            }
        }
        let mut card = models.cards.row_data(model_index).expect("固定两个模型");
        // Preserve nested model identity and avoid resetting focused editors on every keystroke.
        let name = state.models[model_index].name.as_str();
        let coefficient = evaluated.coefficient_text[model_index].as_str();
        let error = result.coefficient.as_ref().err().map_or("", String::as_str);
        let best = ranking
            .iter()
            .any(|row| row.index == model_index && row.is_best);
        let estimate = result.is_estimate();
        if card.name.as_str() != name
            || card.coefficient.as_str() != coefficient
            || card.error.as_str() != error
            || card.best != best
            || card.estimate != estimate
        {
            card.name = name.into();
            card.coefficient = coefficient.into();
            card.error = error.into();
            card.best = best;
            card.estimate = estimate;
            models.cards.set_row_data(model_index, card);
        }
    }
    let rows = ranking
        .iter()
        .map(|row| RankingRow {
            name: state.model_name(row.index).into(),
            place: if row.place == 0 {
                "".into()
            } else {
                row.place.to_string().into()
            },
            coefficient: evaluated.coefficient_text[row.index].as_str().into(),
            saving: row.saving_text.as_str().into(),
            best: row.is_best,
        })
        .collect::<Vec<_>>();
    if !models.ranking.iter().eq(rows.iter().cloned()) {
        models.ranking.set_vec(rows);
    }
    window.set_ranking_title(if ranking.iter().any(|row| row.place != 0) {
        "价格排名".into()
    } else {
        "价格系数预览".into()
    });
    let summary = evaluated.summary;
    window.set_headline(summary.headline.into());
    window.set_detail(summary.detail.into());
    window.set_winner(summary.winner);
}

fn persist(window: &MainWindow, config: &AppConfig, store: &ConfigStore) {
    match store.save(config) {
        Ok(()) if store.is_persistent() => {
            window.set_storage_status("已自动保存到本机；卸载将清除数据".into())
        }
        Ok(()) => {}
        Err(error) => window.set_storage_status(error.into()),
    }
}

// Undo history is session-only. The cleared and restored prices themselves
// follow the same immediate persistence path as ordinary edits.
#[derive(Default)]
struct ClearProtection {
    undo: [Option<[String; FIELDS.len()]>; MODEL_COUNT],
    feedback: [&'static str; MODEL_COUNT],
}

fn has_prices(form: &FormState, model: usize) -> bool {
    // Spaces are still user input: allow clearing and restoring the exact text.
    form.models[model]
        .values
        .iter()
        .any(|text| !text.is_empty())
}

fn refresh_clear_protection(window: &MainWindow, form: &FormState, clear: &ClearProtection) {
    let states: Vec<_> = (0..MODEL_COUNT)
        .map(|index| {
            let has_prices = has_prices(form, index);
            ClearState {
                has_prices,
                can_undo: !has_prices && clear.undo[index].is_some(),
                feedback: clear.feedback[index].into(),
            }
        })
        .collect();
    window.set_can_clear_all(states.iter().any(|state| state.has_prices));
    if !window.get_clear_states().iter().eq(states.iter().cloned()) {
        window.set_clear_states(ModelRc::new(VecModel::from(states)));
    }
}

/// 测试和桌面预览专用；不会读写真实配置。
pub fn create_window() -> Result<MainWindow, slint::PlatformError> {
    create_window_with_store(ConfigStore::memory())
}

/// 可注入私有目录/临时目录，便于验证从编辑到重开恢复的完整路径。
pub fn create_window_with_store(
    mut store: ConfigStore,
) -> Result<MainWindow, slint::PlatformError> {
    let loaded = store.load();
    let window = MainWindow::new()?;
    window.set_dark_mode(loaded.config.dark_mode);
    window.set_text_size(loaded.config.text_size);
    window.set_storage_status(loaded.notice.into());
    let state = Rc::new(RefCell::new(loaded.config));
    let store = Rc::new(store);
    let models = Rc::new(UiModels::new());
    let clear = Rc::new(RefCell::new(ClearProtection::default()));
    window.set_models(ModelRc::from(models.cards.clone()));
    window.set_ranking(ModelRc::from(models.ranking.clone()));
    refresh(&window, &state.borrow().form, &models);
    refresh_clear_protection(&window, &state.borrow().form, &clear.borrow());

    let weak = window.as_weak();
    let edit_state = state.clone();
    let edit_models = models.clone();
    let edit_store = store.clone();
    let edit_clear = clear.clone();
    window.on_field_edited(move |model, field, text| {
        if model < 0 || model as usize >= MODEL_COUNT || field < 0 || field as usize >= FIELDS.len()
        {
            return;
        }
        let (model, field) = (model as usize, field as usize);
        let mut config = edit_state.borrow_mut();
        if config.form.models[model].values[field] == text.as_str() {
            return;
        }
        let mut clear = edit_clear.borrow_mut();
        clear.feedback[model] = if clear.undo[model].take().is_some() {
            "本组价格已修改，撤销已失效。"
        } else {
            ""
        };
        config.form.set(model, field, text.into());
        if let Some(window) = weak.upgrade() {
            window.set_clear_feedback("".into());
            refresh(&window, &config.form, &edit_models);
            refresh_clear_protection(&window, &config.form, &clear);
            persist(&window, &config, &edit_store);
        }
    });
    let weak = window.as_weak();
    let edit_state = state.clone();
    let edit_models = models.clone();
    let edit_store = store.clone();
    window.on_name_edited(move |model, text| {
        if model < 0 || model as usize >= MODEL_COUNT {
            return;
        }
        let mut config = edit_state.borrow_mut();
        config.form.rename(model as usize, text.into());
        if let Some(window) = weak.upgrade() {
            refresh(&window, &config.form, &edit_models);
            persist(&window, &config, &edit_store);
        }
    });
    let weak = window.as_weak();
    let edit_state = state.clone();
    let edit_models = models.clone();
    let edit_store = store.clone();
    let edit_clear = clear.clone();
    window.on_clear_model_requested(move |model| {
        let Some(window) = weak.upgrade() else { return };
        if model < 0 || model as usize >= MODEL_COUNT || window.get_show_clear_confirmation() {
            return;
        }
        let model = model as usize;
        let mut config = edit_state.borrow_mut();
        if !has_prices(&config.form, model) {
            return;
        }
        let mut clear = edit_clear.borrow_mut();
        clear.undo[model] = Some(std::mem::take(&mut config.form.models[model].values));
        clear.feedback[model] = "已清空本组价格，退出前可撤销。";
        window.set_clear_feedback("".into());
        refresh(&window, &config.form, &edit_models);
        refresh_clear_protection(&window, &config.form, &clear);
        persist(&window, &config, &edit_store);
    });
    let weak = window.as_weak();
    let edit_state = state.clone();
    let edit_models = models.clone();
    let edit_store = store.clone();
    let edit_clear = clear.clone();
    window.on_undo_clear_model_requested(move |model| {
        let Some(window) = weak.upgrade() else { return };
        if model < 0 || model as usize >= MODEL_COUNT || window.get_show_clear_confirmation() {
            return;
        }
        let model = model as usize;
        let mut config = edit_state.borrow_mut();
        if has_prices(&config.form, model) {
            return;
        }
        let mut clear = edit_clear.borrow_mut();
        let Some(values) = clear.undo[model].take() else {
            return;
        };
        config.form.models[model].values = values;
        clear.feedback[model] = "已恢复本组价格。";
        window.set_clear_feedback("".into());
        refresh(&window, &config.form, &edit_models);
        refresh_clear_protection(&window, &config.form, &clear);
        persist(&window, &config, &edit_store);
    });
    let weak = window.as_weak();
    let edit_state = state.clone();
    window.on_clear_requested(move || {
        if let Some(window) = weak.upgrade() {
            if (0..MODEL_COUNT).any(|index| has_prices(&edit_state.borrow().form, index)) {
                window.set_show_clear_confirmation(true);
            }
        }
    });
    let weak = window.as_weak();
    window.on_clear_cancelled(move || {
        if let Some(window) = weak.upgrade() {
            window.set_show_clear_confirmation(false);
        }
    });
    let weak = window.as_weak();
    let edit_state = state.clone();
    let edit_models = models.clone();
    let edit_store = store.clone();
    window.on_clear_confirmed(move || {
        let Some(window) = weak.upgrade() else { return };
        if !window.get_show_clear_confirmation() {
            return;
        }
        window.set_show_clear_confirmation(false);
        let mut config = edit_state.borrow_mut();
        if !(0..MODEL_COUNT).any(|index| has_prices(&config.form, index)) {
            return;
        }
        let mut clear = clear.borrow_mut();
        config.form.clear();
        *clear = ClearProtection::default();
        window.set_clear_feedback("已清空全部价格。".into());
        refresh(&window, &config.form, &edit_models);
        refresh_clear_protection(&window, &config.form, &clear);
        persist(&window, &config, &edit_store);
    });
    let weak = window.as_weak();
    window.on_settings_edited(move |dark, size| {
        let mut config = state.borrow_mut();
        config.dark_mode = dark;
        config.text_size = size.clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE);
        if let Some(window) = weak.upgrade() {
            window.set_dark_mode(config.dark_mode);
            window.set_text_size(config.text_size);
            persist(&window, &config, &store);
        }
    });
    window.on_open_project_requested(|| {});
    Ok(window)
}

pub fn run() -> Result<(), slint::PlatformError> {
    create_window()?.run()
}

#[cfg(target_os = "android")]
pub(crate) fn run_android(
    app: slint::android::AndroidApp,
    refresh_request: crate::android::RefreshState,
) -> Result<(), slint::PlatformError> {
    let store = match app.internal_data_path() {
        Some(path) if path.is_absolute() => ConfigStore::in_directory(path),
        _ => ConfigStore::unavailable("无法取得应用私有目录；自动保存不可用"),
    };
    let window = create_window_with_store(store)?;
    window.set_show_refresh_diagnostics(true);
    let weak = window.as_weak();
    let display_app = app.clone();
    window.on_read_refresh_diagnostics(move || {
        if let Some(window) = weak.upgrade() {
            let last_request = *refresh_request.lock().unwrap();
            let details = crate::android::refresh_diagnostics(&display_app, last_request);
            window.set_refresh_diagnostics(details.into());
        }
    });
    let weak = window.as_weak();
    window.on_open_project_requested(move || {
        if let Err(error) = crate::android::open_project(&app) {
            if let Some(window) = weak.upgrade() {
                window.set_storage_status(error.into());
            }
        }
    });
    window.run()
}
