//! 表单与展示状态。无 UI 依赖，便于自动测试。
use crate::calc::{format_coefficient, is_equal, parse_input, rank, saving_percent, Prices};
use serde::{Deserialize, Deserializer, Serialize};

pub const MODEL_COUNT: usize = 2;
pub const FIELDS: [&str; 5] = ["输入", "输出", "缓存写入", "缓存读取", "平均缓存率"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelInput {
    pub name: String,
    #[serde(deserialize_with = "deserialize_values")]
    pub values: [String; 5],
}

fn deserialize_values<'de, D>(deserializer: D) -> Result<[String; 5], D::Error>
where
    D: Deserializer<'de>,
{
    let mut values = Vec::<String>::deserialize(deserializer)?.into_iter();
    Ok(std::array::from_fn(|_| values.next().unwrap_or_default()))
}

fn deserialize_models<'de, D>(deserializer: D) -> Result<[ModelInput; MODEL_COUNT], D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct ModelFields {
        name: Option<String>,
        #[serde(deserialize_with = "deserialize_values")]
        values: [String; 5],
    }

    let mut models = Vec::<ModelFields>::deserialize(deserializer)?.into_iter();
    Ok(std::array::from_fn(|index| match models.next() {
        Some(model) => ModelInput {
            name: model.name.unwrap_or_else(|| format!("模型{}", index + 1)),
            values: model.values,
        },
        None => ModelInput {
            name: format!("模型{}", index + 1),
            ..ModelInput::default()
        },
    }))
}

impl ModelInput {
    pub fn is_empty(&self) -> bool {
        self.values.iter().all(|value| value.trim().is_empty())
    }

    fn field_value(&self, index: usize) -> Result<f64, &'static str> {
        let text = self.values.get(index).ok_or("未知字段")?;
        let value = parse_input(text, index == 4).ok_or("请输入有效数字")?;
        if value < 0.0 {
            Err("不能是负数")
        } else if index == 4 && value > 100.0 {
            Err("不能超过 100%")
        } else {
            Ok(value)
        }
    }

    pub fn field_error(&self, index: usize) -> String {
        self.field_value(index).err().unwrap_or_default().into()
    }

    pub fn coefficient(&self) -> Result<f64, String> {
        self.evaluate().coefficient
    }

    fn evaluate(&self) -> EvaluatedModel {
        let fields = std::array::from_fn(|index| self.field_value(index));
        let errors = fields.map(|field| field.err().unwrap_or_default());
        let blank = self.values.each_ref().map(|value| value.trim().is_empty());
        let empty = blank.iter().all(|&field| field);
        let mut needs_rate = false;
        let mut needs_price = false;
        let coefficient = if let Some(index) = errors.iter().position(|error| !error.is_empty()) {
            Err(format!("{}：{}", FIELDS[index], errors[index]))
        } else {
            let [input, output, cache_write, cache_read, cache_rate_percent] =
                fields.map(Result::unwrap);
            let cache_rate = cache_rate_percent / 100.0;
            needs_rate = !empty && blank[4];
            needs_price = !empty
                && ((cache_rate < 1.0 && (blank[0] || blank[1]))
                    || (cache_rate > 0.0 && (blank[2] || blank[3])));
            Prices {
                input,
                output,
                cache_write,
                cache_read,
                cache_rate_percent,
            }
            .coefficient()
        };
        EvaluatedModel {
            field_errors: errors,
            coefficient,
            empty,
            needs_rate,
            needs_price,
        }
    }
}

pub(crate) struct EvaluatedModel {
    pub(crate) field_errors: [&'static str; FIELDS.len()],
    pub(crate) coefficient: Result<f64, String>,
    empty: bool,
    needs_rate: bool,
    needs_price: bool,
}

impl EvaluatedModel {
    fn value(&self) -> Option<f64> {
        if self.empty {
            None
        } else {
            self.coefficient.as_ref().ok().copied()
        }
    }

    pub(crate) fn is_estimate(&self) -> bool {
        self.value().is_some() && (self.needs_rate || self.needs_price)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormState {
    #[serde(deserialize_with = "deserialize_models")]
    pub models: [ModelInput; MODEL_COUNT],
}

impl Default for FormState {
    fn default() -> Self {
        Self {
            models: std::array::from_fn(|index| ModelInput {
                name: format!("模型{}", index + 1),
                ..ModelInput::default()
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub headline: String,
    pub detail: String,
    /// -1=存在错误，0=未填/单条/暂估/并列，1..=2=唯一最便宜的模型。
    pub winner: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankingEntry {
    pub index: usize,
    /// 0 表示预览，不参与排名。
    pub place: usize,
    pub coefficient: f64,
    pub is_best: bool,
    pub saving_text: String,
}

/// 保留一位小数，但绝不把真实价差表述为约 0.0%。
fn saving_text(saving: f64) -> String {
    if saving < 0.05 {
        "不到0.1%".into()
    } else {
        format!("约 {saving:.1}%")
    }
}

impl FormState {
    pub fn set(&mut self, model: usize, field: usize, text: String) {
        if let Some(value) = self
            .models
            .get_mut(model)
            .and_then(|model| model.values.get_mut(field))
        {
            *value = text;
        }
    }

    pub fn clear(&mut self) {
        for model in &mut self.models {
            model.values = Default::default();
        }
    }

    pub fn clear_model(&mut self, index: usize) {
        if let Some(model) = self.models.get_mut(index) {
            model.values = Default::default();
        }
    }

    pub fn rename(&mut self, index: usize, text: String) {
        if let Some(model) = self.models.get_mut(index) {
            model.name = text.chars().take(30).collect();
        }
    }

    pub fn model_name(&self, index: usize) -> String {
        let name = self.models.get(index).map_or("", |model| model.name.trim());
        if name.is_empty() {
            format!("模型{}", index.saturating_add(1))
        } else {
            name.chars().take(30).collect()
        }
    }

    pub fn coefficient_text(&self, index: usize) -> String {
        let evaluated = self.evaluate();
        evaluated
            .coefficient_text
            .get(index)
            .cloned()
            .unwrap_or_else(|| "—".into())
    }

    pub fn ranking(&self) -> Vec<RankingEntry> {
        self.evaluate().ranking
    }

    pub fn summary(&self) -> Summary {
        self.evaluate().summary
    }

    pub(crate) fn evaluate(&self) -> FormEvaluation {
        let models = self.models.each_ref().map(ModelInput::evaluate);
        let values = models.each_ref().map(EvaluatedModel::value);
        let mut coefficient_text =
            values.map(|value| value.map(format_coefficient).unwrap_or_else(|| "—".into()));
        let comparison = match values {
            [Some(first), Some(second)] if !models.iter().any(EvaluatedModel::is_estimate) => {
                Some((first, second))
            }
            _ => None,
        };
        let ranking: Vec<RankingEntry> = if let Some((first, second)) = comparison {
            if !is_equal(first, second) && coefficient_text[0] == coefficient_text[1] {
                coefficient_text = distinguish_coefficients(first, second);
            }
            let best = first.min(second);
            rank(&values)
                .into_iter()
                .map(|row| {
                    let is_best = is_equal(row.coefficient, best);
                    RankingEntry {
                        index: row.index,
                        place: if is_best { 1 } else { 2 },
                        coefficient: row.coefficient,
                        is_best,
                        saving_text: if is_best {
                            "—".into()
                        } else {
                            format!(
                                "最便宜的比它便宜{}",
                                saving_text(saving_percent(best, row.coefficient))
                            )
                        },
                    }
                })
                .collect()
        } else {
            // Valid estimates remain visible, in model order, but never get a place or savings.
            values
                .into_iter()
                .enumerate()
                .filter_map(|(index, value)| {
                    value.map(|coefficient| RankingEntry {
                        index,
                        coefficient,
                        place: 0,
                        is_best: false,
                        saving_text: String::new(),
                    })
                })
                .collect()
        };
        let summary = self.summarize(&models, &ranking, comparison);
        FormEvaluation {
            #[cfg(feature = "ui")]
            models,
            coefficient_text,
            ranking,
            summary,
        }
    }

    fn summarize(
        &self,
        models: &[EvaluatedModel; MODEL_COUNT],
        ranking: &[RankingEntry],
        comparison: Option<(f64, f64)>,
    ) -> Summary {
        let failures = models
            .iter()
            .filter(|model| model.coefficient.is_err())
            .count();
        if failures > 0 {
            let field_errors = models
                .iter()
                .any(|model| model.field_errors.iter().any(|error| !error.is_empty()));
            let overflows = models
                .iter()
                .enumerate()
                .filter(|(_, model)| {
                    model.coefficient.is_err() && model.field_errors.iter().all(|e| e.is_empty())
                })
                .map(|(index, _)| self.model_name(index))
                .collect::<Vec<_>>();
            let mut detail = format!("有 {failures} 个模型数值有误，未参与比较");
            if !overflows.is_empty() {
                detail.push_str(&format!(" · {}：数值过大，无法计算", overflows.join("、")));
            }
            return Summary {
                headline: if field_errors {
                    "请先修正标红的数值"
                } else {
                    "数值过大，无法计算"
                }
                .into(),
                detail,
                winner: -1,
            };
        }
        if let Some((first, second)) = comparison {
            if is_equal(first, second) {
                return Summary {
                    headline: "参与比较的模型一样贵".into(),
                    detail: if first == second {
                        "价格系数相同"
                    } else {
                        "差值在比较容差内，视为并列"
                    }
                    .into(),
                    winner: 0,
                };
            }
            let index = ranking[0].index;
            return Summary {
                headline: format!("{} 最便宜", self.model_name(index)),
                detail: format!(
                    "便宜{} · 以较贵模型为基准",
                    saving_text(saving_percent(first.min(second), first.max(second)))
                ),
                winner: (index + 1) as i32,
            };
        }
        let missing = match (
            models.iter().any(|model| model.needs_rate),
            models.iter().any(|model| model.needs_price),
        ) {
            (true, true) => "请补齐缓存率和参与计算的单价（免费请填 0）",
            (true, false) => "请补齐缓存率",
            (false, true) => "请补齐参与计算的单价（免费请填 0）",
            (false, false) => "",
        };
        if ranking.len() == MODEL_COUNT {
            Summary {
                headline: "价格系数暂估，暂不比较".into(),
                detail: format!("空白暂按 0 计算 · {missing}"),
                winner: 0,
            }
        } else {
            let detail = if let Some(entry) = ranking.first() {
                let name = self.model_name(entry.index);
                if models[entry.index].is_estimate() {
                    format!("{name}：空白暂按 0 计算 · {missing}")
                } else {
                    format!("已填写{name}，再填写一个模型即可比较")
                }
            } else {
                "填写价格和缓存率，实时预览价格系数".into()
            };
            Summary {
                headline: "至少填写两个模型才能比较".into(),
                detail,
                winner: 0,
            }
        }
    }
}

pub(crate) struct FormEvaluation {
    #[cfg(feature = "ui")]
    pub(crate) models: [EvaluatedModel; MODEL_COUNT],
    pub(crate) coefficient_text: [String; MODEL_COUNT],
    pub(crate) ranking: Vec<RankingEntry>,
    pub(crate) summary: Summary,
}

fn distinguish_coefficients(first: f64, second: f64) -> [String; MODEL_COUNT] {
    if [first, second]
        .into_iter()
        .all(|x| (1e-4..1e15).contains(&x))
    {
        for digits in 5..=8 {
            let pair = [first, second].map(|x| {
                format!("{x:.digits$}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            });
            if pair[0] != pair[1] {
                return pair;
            }
        }
    }
    // Shortest round-trippable scientific notation also handles extreme values.
    [first, second].map(|x| format!("{x:e}"))
}
