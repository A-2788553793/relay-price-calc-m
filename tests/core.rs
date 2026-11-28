use relay_price_calc_m::calc::{
    compare, format_coefficient, is_equal, parse_number, rank, saving_percent, Prices, Verdict,
};
use relay_price_calc_m::model::{FormState, ModelInput, FIELDS, MODEL_COUNT};

fn prices(values: [f64; 5]) -> Prices {
    Prices {
        input: values[0],
        output: values[1],
        cache_write: values[2],
        cache_read: values[3],
        cache_rate_percent: values[4],
    }
}

fn input(values: [&str; 5]) -> ModelInput {
    ModelInput {
        values: values.map(|value| value.to_owned()),
        ..ModelInput::default()
    }
}

fn form_with_coefficients(first: &str, second: &str) -> FormState {
    let mut form = FormState::default();
    for (index, value) in [first, second].into_iter().enumerate() {
        if !value.is_empty() {
            form.models[index].values = ["0", value, "", "", "0"].map(String::from);
        }
    }
    form
}

fn assert_close(actual: f64, expected: f64) {
    assert!(actual.is_finite(), "expected a finite result, got {actual}");
    assert!(
        (actual - expected).abs() <= expected.abs() * 1e-14,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn upstream_updated_example_has_coefficient_6_84() {
    // (3 + 15) * 20% + (0.3 + 3.75) * 80% = 6.84.
    let example = prices([3.0, 15.0, 3.75, 0.3, 80.0]);
    assert_eq!(example.validate(), Ok(()));
    assert_close(example.coefficient().unwrap(), 6.84);
    assert_eq!(format_coefficient(example.coefficient().unwrap()), "6.84");
    assert_close(
        input(["3", "15", "3.75", "0.3", "80"])
            .coefficient()
            .unwrap(),
        6.84,
    );
}

#[test]
fn cache_rate_boundaries_and_intermediate_values_follow_the_formula() {
    for (rate, expected) in [(0.0, 18.0), (25.0, 14.5125), (80.0, 6.84), (100.0, 4.05)] {
        let value = prices([3.0, 15.0, 3.75, 0.3, rate]);
        assert_eq!(value.validate(), Ok(()), "cache rate {rate}");
        assert_close(value.coefficient().unwrap(), expected);
    }
}

#[test]
fn each_price_uses_the_updated_cache_weight() {
    for (field, expected) in [(0, 8.0), (1, 8.0), (2, 2.0), (3, 2.0)] {
        let mut values = [0.0; 5];
        values[field] = 10.0;
        values[4] = 20.0;
        assert_close(prices(values).coefficient().unwrap(), expected);
    }
}

#[test]
fn updated_formula_changes_the_winner_against_an_output_only_model() {
    let form = FormState {
        models: [
            input(["3", "15", "3.75", "0.3", "80"]),
            input(["0", "10", "", "", "0"]),
        ],
    };
    assert_eq!(form.coefficient_text(0), "6.84");
    assert_eq!(form.summary().winner, 1);
    assert!(form.summary().detail.contains("31.6%"));
}

#[test]
fn zero_prices_stay_zero_at_every_cache_rate() {
    for rate in [0.0, 0.5, 50.0, 100.0] {
        assert_eq!(prices([0.0, 0.0, 0.0, 0.0, rate]).coefficient(), Ok(0.0));
    }
}

#[test]
fn prices_reject_non_finite_numbers_in_every_field() {
    for (field, name) in FIELDS.iter().enumerate() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut values = [0.0; 5];
            values[field] = bad;
            let value = prices(values);
            let expected = format!("“{name}”不是有效数字");
            assert_eq!(
                value.validate().unwrap_err(),
                expected,
                "field {field}, {bad}"
            );
            assert_eq!(value.coefficient().unwrap_err(), expected);
        }
    }
}

#[test]
fn prices_reject_negative_numbers_in_every_field() {
    for (field, name) in FIELDS.iter().enumerate() {
        let mut values = [0.0; 5];
        values[field] = -0.01;
        let value = prices(values);
        let expected = format!("“{name}”不能是负数");
        assert_eq!(value.validate().unwrap_err(), expected);
        assert_eq!(value.coefficient().unwrap_err(), expected);
    }
}

#[test]
fn cache_rate_cannot_exceed_one_hundred_percent() {
    for rate in [100.000001, 101.0, f64::MAX] {
        let value = prices([0.0, 0.0, 0.0, 0.0, rate]);
        assert_eq!(value.validate().unwrap_err(), "“平均缓存率”不能超过 100%");
        assert_eq!(
            value.coefficient().unwrap_err(),
            "“平均缓存率”不能超过 100%"
        );
    }
}

#[test]
fn coefficient_rejects_overflow_after_validating_finite_inputs() {
    for values in [
        [f64::MAX, f64::MAX, 0.0, 0.0, 0.0],
        [0.0, 0.0, f64::MAX, f64::MAX, 100.0],
        // Match upstream evaluation order: the sums overflow even at zero weight.
        [f64::MAX, f64::MAX, 0.0, 0.0, 100.0],
        [0.0, 0.0, f64::MAX, f64::MAX, 0.0],
        [f64::MAX, f64::MAX, f64::MAX, f64::MAX, 50.0],
    ] {
        let value = prices(values);
        assert_eq!(value.validate(), Ok(()), "{values:?}");
        assert_eq!(value.coefficient().unwrap_err(), "数值过大，无法计算");
    }
}

#[test]
fn finite_extremes_and_inactive_cache_components_do_not_overflow() {
    for (values, expected) in [
        ([f64::MAX, 0.0, 0.0, 0.0, 0.0], f64::MAX),
        ([f64::MAX, 1.0, 2.0, 3.0, 100.0], 5.0),
        ([1.0, 3.0, 2.0, f64::MAX, 0.0], 4.0),
    ] {
        assert_close(prices(values).coefficient().unwrap(), expected);
    }
}

#[test]
fn blank_input_is_zero_including_unicode_whitespace() {
    for text in ["", " ", "\t\n", "　", " \t　\n"] {
        assert_eq!(parse_number(text), Ok(0.0), "{text:?}");
    }
}

#[test]
fn parser_accepts_decimal_exponent_fullwidth_and_percent_notation() {
    for (text, expected) in [
        ("16.59", 16.59),
        (" 16.59 ", 16.59),
        ("１２３４５６７８９０", 1_234_567_890.0),
        ("１６．５９", 16.59),
        ("１６。５９", 16.59),
        ("　８０％　", 80.0),
        ("80%", 80.0),
        ("80 %", 80.0),
        ("８０%", 80.0),
        ("80％", 80.0),
        ("０．５％", 0.5),
        (".5", 0.5),
        ("5.", 5.0),
        ("+2.5", 2.5),
        ("1e-12", 1e-12),
    ] {
        assert_close(parse_number(text).unwrap(), expected);
    }
}

#[test]
fn parser_rejects_invalid_and_non_finite_numbers() {
    for text in [
        "abc",
        "1,000",
        "1 2",
        "1.2.3",
        ".",
        "1%2",
        "%1",
        "%",
        "％％",
        " ％ ",
        "80%%",
        "８０％%",
        "80 % %",
        "１．２。３",
        "NaN",
        "nan",
        "inf",
        "+inf",
        "-inf",
        "Infinity",
        "1e309",
        "-1e309",
    ] {
        let error = parse_number(text).expect_err(text);
        assert!(error.contains("不是有效数字"), "{text:?}: {error}");
    }
}

#[test]
fn parsing_a_negative_number_does_not_bypass_business_validation() {
    assert_eq!(parse_number(" -1.5 "), Ok(-1.5));
    for field in 0..FIELDS.len() {
        let mut value = ModelInput::default();
        value.values[field] = "-1.5".into();
        assert_eq!(value.field_error(field), "不能是负数");
        assert!(value.coefficient().is_err());
    }
    assert_eq!(prices([-0.0; 5]).coefficient(), Ok(0.0));
}

#[test]
fn compare_accepts_exact_equality_and_relative_epsilon_at_multiple_scales() {
    for value in [
        0.0,
        -0.0,
        f64::from_bits(1),
        1e-200,
        1.0,
        16.59,
        1e200,
        f64::MAX,
    ] {
        assert_eq!(compare(value, value), Verdict::Equal, "{value}");
    }
    for scale in [1e-200, 1.0, 1e200] {
        let near = scale * (1.0 + 5e-13);
        assert_ne!(scale, near, "the epsilon case must not be exactly equal");
        assert_eq!(compare(scale, near), Verdict::Equal, "scale {scale}");
        assert_eq!(compare(near, scale), Verdict::Equal, "scale {scale}");
    }
}

#[test]
fn compare_distinguishes_values_outside_relative_epsilon_in_both_directions() {
    for scale in [1e-200, 1.0, 1e200] {
        let higher = scale * (1.0 + 2e-12);
        assert_eq!(compare(scale, higher), Verdict::Model1Cheaper, "{scale}");
        assert_eq!(compare(higher, scale), Verdict::Model2Cheaper, "{scale}");
    }
}

#[test]
fn compare_does_not_treat_tiny_nonzero_values_as_zero_or_equal() {
    for (lower, higher) in [
        (0.0, f64::from_bits(1)),
        (0.0, 1e-300),
        (1e-300, 2e-300),
        (1e-15, 2e-15),
    ] {
        assert_eq!(compare(lower, higher), Verdict::Model1Cheaper);
        assert_eq!(compare(higher, lower), Verdict::Model2Cheaper);
    }
}

#[test]
fn coefficient_formatting_trims_rounds_and_preserves_tiny_nonzero_values() {
    for (value, expected) in [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (1000.0, "1000"),
        (1.2, "1.2"),
        (16.59, "16.59"),
        (16.59001, "16.59"),
        (1.23456, "1.2346"),
        (1.99999, "2"),
        (0.0001, "0.0001"),
        (0.00009999, "9.999e-5"),
        (1e-8, "1.000e-8"),
        (1e-300, "1.000e-300"),
        (-1e-8, "-1.000e-8"),
        (1e308, "1.000e308"),
    ] {
        assert_eq!(format_coefficient(value), expected, "{value}");
    }
}

#[test]
fn empty_model_input_has_no_errors_and_a_zero_coefficient() {
    for model in [ModelInput::default(), input(["", " ", "\t", "　", "\n"])] {
        for field in 0..FIELDS.len() {
            assert_eq!(model.field_error(field), "");
        }
        assert_eq!(model.coefficient(), Ok(0.0));
    }
}

#[test]
fn model_input_normalizes_all_fields_before_calculating() {
    let model = input(["３", "１５", "３．７５", "０。３", "８０％"]);
    for field in 0..FIELDS.len() {
        assert_eq!(model.field_error(field), "");
    }
    assert_close(model.coefficient().unwrap(), 6.84);
}

#[test]
fn field_errors_are_localized_and_do_not_leak_to_other_fields() {
    for (field, name) in FIELDS.iter().enumerate() {
        for (text, expected) in [
            ("oops", "请输入有效数字"),
            ("NaN", "请输入有效数字"),
            ("-1", "不能是负数"),
        ] {
            let mut model = ModelInput::default();
            model.values[field] = text.into();
            for other in 0..FIELDS.len() {
                assert_eq!(
                    model.field_error(other),
                    if other == field { expected } else { "" }
                );
            }
            assert_eq!(
                model.coefficient().unwrap_err(),
                format!("{name}：{expected}")
            );
        }
    }
    let model = input(["101", "101", "101", "101", "１００．１％"]);
    for field in 0..4 {
        assert_eq!(
            model.field_error(field),
            "",
            "price fields are not percentages"
        );
    }
    assert_eq!(model.field_error(4), "不能超过 100%");
    assert_eq!(
        model.coefficient().unwrap_err(),
        "平均缓存率：不能超过 100%"
    );
}

#[test]
fn field_error_handles_unknown_indexes() {
    for field in [5, 6, usize::MAX] {
        assert_eq!(ModelInput::default().field_error(field), "未知字段");
    }
}

#[test]
fn model_input_reports_the_first_bad_field_in_field_order() {
    let mut model = input(["bad", "-2", "", "", "101"]);
    assert_eq!(model.coefficient().unwrap_err(), "输入：请输入有效数字");
    model.values[0].clear();
    assert_eq!(model.coefficient().unwrap_err(), "输出：不能是负数");
    model.values[1].clear();
    assert_eq!(
        model.coefficient().unwrap_err(),
        "平均缓存率：不能超过 100%"
    );
    model.values[4] = "100".into();
    assert_eq!(model.coefficient(), Ok(0.0));
}

#[test]
fn model_input_propagates_arithmetic_overflow_without_fabricating_a_number() {
    let model = input(["1e308", "1e308", "", "", "0"]);
    for field in 0..FIELDS.len() {
        assert_eq!(
            model.field_error(field),
            "",
            "each input is individually finite"
        );
    }
    assert_eq!(model.coefficient().unwrap_err(), "数值过大，无法计算");
}

#[test]
fn default_form_has_two_distinct_names_and_no_participating_models() {
    let form = FormState::default();
    assert_eq!(MODEL_COUNT, 2);
    assert_eq!(form.models.len(), 2);
    assert_eq!(
        form.models.each_ref().map(|model| model.name.as_str()),
        ["模型1", "模型2"]
    );
    for (index, model) in form.models.iter().enumerate() {
        assert_eq!(model.name, format!("模型{}", index + 1));
        assert!(model.is_empty());
        assert_eq!(form.model_name(index), model.name);
        assert_eq!(form.coefficient_text(index), "—");
    }
    assert!(form.ranking().is_empty());
    assert_eq!(form.summary().winner, 0);
    assert_eq!(form.summary().headline, "至少填写两个模型才能比较");
}

#[test]
fn setting_each_field_recalculates_coefficients_and_winners_immediately() {
    let mut form = FormState::default();
    for (model, field, text, first, second, winner) in [
        (0, 0, "3", 3.0, 0.0, 0),
        (0, 1, "15", 18.0, 0.0, 0),
        (0, 2, "3.75", 18.0, 0.0, 0),
        (0, 3, "0.3", 18.0, 0.0, 0),
        (0, 4, "80", 6.84, 0.0, 0),
        (1, 1, "20", 6.84, 20.0, 0),
        (1, 0, "0", 6.84, 20.0, 0),
        (1, 4, "0", 6.84, 20.0, 1),
        (1, 1, "10", 6.84, 10.0, 1),
        (0, 4, "100", 4.05, 10.0, 1),
        (1, 1, "4.05", 4.05, 4.05, 0),
        (0, 1, "", 4.05, 4.05, 0),
        (0, 2, "", 0.3, 4.05, 0),
        (0, 2, "0", 0.3, 4.05, 1),
    ] {
        form.set(model, field, text.into());
        assert_eq!(form.models[model].values[field], text);
        assert_close(form.models[0].coefficient().unwrap(), first);
        assert_close(form.models[1].coefficient().unwrap(), second);
        assert_eq!(form.coefficient_text(0), format_coefficient(first));
        assert_eq!(
            form.coefficient_text(1),
            if form.models[1].is_empty() {
                "—".into()
            } else {
                format_coefficient(second)
            }
        );
        assert_eq!(
            form.summary().winner,
            winner,
            "after setting {model}/{field} to {text}"
        );
    }
}

#[test]
fn both_models_can_be_edited_and_become_the_unique_winner() {
    for index in 0..MODEL_COUNT {
        let mut form = form_with_coefficients("10", "10");
        form.set(index, 1, "3".into());
        assert_eq!(form.summary().winner, (index + 1) as i32);
        assert_eq!(form.ranking()[0].index, index);
        assert_eq!(form.coefficient_text(index), "3");
    }
}

#[test]
fn setting_unknown_indexes_leaves_the_form_unchanged() {
    let mut form = form_with_coefficients("3", "4");
    let before = form.clone();
    for model in [2, 3, usize::MAX] {
        form.set(model, 0, "bad".into());
        form.clear_model(model);
        form.rename(model, "bad".into());
        assert_eq!(form, before, "out-of-range model {model}");
        assert_eq!(form.summary(), before.summary());
        assert_eq!(form.ranking(), before.ranking());
        assert_eq!(form.coefficient_text(model), "—");
        assert!(!form.model_name(model).is_empty());
    }
    for (model, field) in [(0, 5), (1, 5), (0, usize::MAX), (usize::MAX, usize::MAX)] {
        form.set(model, field, "bad".into());
        assert_eq!(form, before);
        assert_eq!(form.summary(), before.summary());
    }
}

#[test]
fn invalid_form_fields_only_exclude_the_affected_model() {
    for bad_model in 0..MODEL_COUNT {
        for field in 0..FIELDS.len() {
            let mut form = form_with_coefficients("3", "4");
            let before = form.clone();
            form.set(bad_model, field, "bad".into());
            assert_eq!(form.models[bad_model].field_error(field), "请输入有效数字");
            assert_eq!(form.coefficient_text(bad_model), "—");
            assert_eq!(form.ranking().len(), MODEL_COUNT - 1);
            assert!(!form.ranking().iter().any(|entry| entry.index == bad_model));
            assert_eq!(form.summary().winner, -1);
            assert_eq!(form.summary().headline, "请先修正标红的数值");
            assert_eq!(form.ranking()[0].index, 1 - bad_model);
            assert!(form
                .summary()
                .detail
                .contains("有 1 个模型数值有误，未参与比较"));
            for other in 0..MODEL_COUNT {
                if other != bad_model {
                    assert_eq!(form.models[other], before.models[other]);
                    assert_eq!(form.coefficient_text(other), before.coefficient_text(other));
                }
            }
        }
    }
}

#[test]
fn fixing_invalid_input_restores_live_comparison_in_every_model() {
    for bad_model in 0..MODEL_COUNT {
        for (field, bad) in [(0, "bad"), (1, "-1"), (4, "101")] {
            let mut form = form_with_coefficients("3", "4");
            let baseline = form.clone();
            form.set(bad_model, field, bad.into());
            assert_eq!(form.coefficient_text(bad_model), "—");
            form.set(
                bad_model,
                field,
                baseline.models[bad_model].values[field].clone(),
            );
            assert_eq!(form, baseline);
            assert_eq!(form.summary(), baseline.summary());
            assert_eq!(form.ranking(), baseline.ranking());
        }
    }
}

#[test]
fn clear_removes_all_values_and_errors_but_preserves_all_names() {
    for invalid in [false, true] {
        let mut form = form_with_coefficients("3", "4");
        for index in 0..MODEL_COUNT {
            form.rename(index, format!("自定义{index}"));
        }
        if invalid {
            form.set(1, 4, "101".into());
        }
        let names = form.models.each_ref().map(|model| model.name.clone());
        for _ in 0..2 {
            form.clear();
            assert!(form.ranking().is_empty());
            assert_eq!(form.summary(), FormState::default().summary());
            assert_eq!(
                form.models.each_ref().map(|model| model.name.clone()),
                names
            );
            for index in 0..MODEL_COUNT {
                assert_eq!(form.coefficient_text(index), "—");
                assert!(form.models[index].values.iter().all(String::is_empty));
                for field in 0..FIELDS.len() {
                    assert_eq!(form.models[index].field_error(field), "");
                }
            }
        }
    }
}

#[test]
fn clear_model_preserves_its_name_and_every_other_model() {
    for index in 0..MODEL_COUNT {
        let mut form = form_with_coefficients("3", "4");
        form.rename(index, "保留名字".into());
        form.set(index, 4, "bad".into());
        let before = form.clone();
        for _ in 0..2 {
            form.clear_model(index);
            assert_eq!(form.models[index].name, "保留名字");
            assert!(form.models[index].is_empty());
            assert_eq!(form.coefficient_text(index), "—");
            for other in 0..MODEL_COUNT {
                if other != index {
                    assert_eq!(form.models[other], before.models[other]);
                }
            }
        }
    }
}

#[test]
fn summary_uses_calculated_values_and_relative_epsilon_for_equality() {
    let mut mixed = FormState::default();
    mixed.models[0] = input(["2", "3", "", "", "0"]);
    mixed.models[1] = input(["", "", "2", "3", "100"]);
    for (form, expected) in [
        (form_with_coefficients("16.59", "16.59"), "价格系数相同"),
        (
            form_with_coefficients("1", "1.0000000000005"),
            "差值在比较容差内，视为并列",
        ),
        (
            form_with_coefficients("1e-200", "1.0000000000005e-200"),
            "差值在比较容差内，视为并列",
        ),
        (
            form_with_coefficients("1000000000000", "1000000000001"),
            "差值在比较容差内，视为并列",
        ),
        (mixed, "价格系数相同"),
    ] {
        let summary = form.summary();
        assert_eq!(summary.winner, 0);
        assert_eq!(summary.headline, "参与比较的模型一样贵");
        assert_eq!(summary.detail, expected);
        assert!(form
            .ranking()
            .iter()
            .all(|entry| entry.is_best && entry.place == 1 && entry.saving_text == "—"));
    }
}

#[test]
fn summary_finds_either_winner_and_uses_the_more_expensive_model_as_baseline() {
    for (first, second, winner, expected_detail) in [
        ("3", "4", 1, "便宜约 25.0% · 以较贵模型为基准"),
        ("4", "3", 2, "便宜约 25.0% · 以较贵模型为基准"),
        ("1", "4", 1, "便宜约 75.0% · 以较贵模型为基准"),
        ("4", "1", 2, "便宜约 75.0% · 以较贵模型为基准"),
    ] {
        let summary = form_with_coefficients(first, second).summary();
        assert_eq!(summary.winner, winner);
        assert_eq!(summary.headline, format!("模型{winner} 最便宜"));
        assert_eq!(summary.detail, expected_detail);
    }
}

#[test]
fn summary_reports_one_hundred_percent_saving_for_zero_versus_positive() {
    for positive in ["3", "1e-15", "1e-300"] {
        for (first, second, winner) in [("0", positive, 1), (positive, "0", 2)] {
            let form = form_with_coefficients(first, second);
            assert_eq!(form.summary().winner, winner);
            assert_eq!(form.summary().detail, "便宜约 100.0% · 以较贵模型为基准");
            assert_eq!(form.ranking()[1].saving_text, "最便宜的比它便宜约 100.0%");
        }
    }
}

#[test]
fn summary_does_not_claim_zero_difference_when_displayed_coefficients_match() {
    for (lower, higher) in [("1", "1.00000000001"), ("1e-200", "1.0000001e-200")] {
        assert_eq!(
            format_coefficient(lower.parse().unwrap()),
            format_coefficient(higher.parse().unwrap())
        );
        for (first, second, winner) in [(lower, higher, 1), (higher, lower, 2)] {
            let form = form_with_coefficients(first, second);
            let displayed = [form.coefficient_text(0), form.coefficient_text(1)];
            assert_ne!(displayed[0], displayed[1]);
            assert!(
                displayed[(winner - 1) as usize].parse::<f64>().unwrap()
                    < displayed[(2 - winner) as usize].parse::<f64>().unwrap()
            );
            assert_eq!(form.summary().winner, winner);
            assert_eq!(form.summary().detail, "便宜不到0.1% · 以较贵模型为基准");
            assert_eq!(form.ranking()[1].saving_text, "最便宜的比它便宜不到0.1%");
            assert!(!form.summary().detail.contains("约 0.0%"));
        }
    }
}

#[test]
fn summary_rounding_distinguishes_tiny_savings_from_a_rounded_tenth_percent() {
    for (lower, expected) in [
        ("49.98", "便宜不到0.1% · 以较贵模型为基准"),
        ("49.97", "便宜约 0.1% · 以较贵模型为基准"),
    ] {
        let summary = form_with_coefficients(lower, "50").summary();
        assert_eq!(summary.winner, 1);
        assert_eq!(summary.detail, expected);
    }
}

#[test]
fn form_overflow_is_excluded_without_corrupting_other_models() {
    for bad_model in 0..MODEL_COUNT {
        let mut form = form_with_coefficients("3", "4");
        let before = form.clone();
        form.set(bad_model, 0, "1e308".into());
        form.set(bad_model, 1, "1e308".into());
        assert_eq!(
            form.models[bad_model].coefficient().unwrap_err(),
            "数值过大，无法计算"
        );
        assert_eq!(form.coefficient_text(bad_model), "—");
        assert_eq!(form.ranking().len(), 1);
        assert_eq!(form.ranking()[0].index, 1 - bad_model);
        assert_eq!(form.summary().winner, -1);
        assert_eq!(form.summary().headline, "数值过大，无法计算");
        assert!(form.summary().detail.contains(&form.model_name(bad_model)));
        assert!(form.summary().detail.contains("有 1 个模型数值有误"));
        assert!(!form.summary().detail.contains("再填写"));
        for other in 0..MODEL_COUNT {
            if other != bad_model {
                assert_eq!(form.models[other], before.models[other]);
            }
        }
        form.models[bad_model] = before.models[bad_model].clone();
        assert_eq!(form.summary().winner, 1);
    }
}

#[test]
fn whitespace_only_values_are_skipped_even_with_a_custom_name() {
    let mut form = FormState::default();
    form.models[0] = input(["", " ", "\t", "　", "\n"]);
    form.rename(0, "只有名字".into());
    assert!(form.models[0].is_empty());
    assert_eq!(form.coefficient_text(0), "—");
    assert!(form.ranking().is_empty());
    assert_eq!(form.summary().winner, 0);
}

#[test]
fn explicit_zero_is_a_valid_participant_but_an_empty_model_is_not() {
    for zero_index in 0..MODEL_COUNT {
        let mut form = FormState::default();
        form.set(zero_index, 1, "0".into());
        let ranked = form.ranking();
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].index, zero_index);
        assert_eq!(ranked[0].coefficient, 0.0);
        assert_eq!(ranked[0].place, 0);
        assert_eq!(form.summary().winner, 0);
        assert_eq!(form.coefficient_text(1 - zero_index), "—");
        assert_eq!(form.coefficient_text(zero_index), "0");
        form.set(1 - zero_index, 1, "5".into());
        assert_eq!(
            form.summary().winner,
            0,
            "an explicit zero is not a complete quote"
        );
        for index in 0..MODEL_COUNT {
            form.set(index, 0, "0".into());
            form.set(index, 4, "0".into());
        }
        assert_eq!(form.ranking().len(), 2);
        assert_eq!(form.summary().winner, (zero_index + 1) as i32);
    }
}

#[test]
fn estimates_show_coefficients_without_places_savings_or_a_winner() {
    let mut form = FormState::default();
    form.models[0] = input(["", "", "", "", "80％"]);
    form.models[1] = input(["2", "", "", "", ""]);
    assert_eq!(form.coefficient_text(0), "0");
    assert_eq!(form.coefficient_text(1), "2");
    let summary = form.summary();
    assert_eq!(summary.headline, "价格系数暂估，暂不比较");
    assert_eq!(summary.winner, 0);
    assert!(summary.detail.contains("空白暂按 0"));
    assert!(summary.detail.contains("缓存率"));
    let previews = form.ranking();
    assert_eq!(
        previews.iter().map(|row| row.index).collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(previews
        .iter()
        .all(|row| row.place == 0 && !row.is_best && row.saving_text.is_empty()));
}

#[test]
fn compare_only_requires_explicit_rate_and_prices_with_nonzero_weights() {
    let mut form = FormState::default();
    form.models[0] = input(["0", "2", "", "", "0%"]);
    form.models[1] = input(["", "", "0", "3", "１００％"]);
    assert_eq!(form.summary().winner, 1);
    form.set(0, 4, "0.1".into());
    assert_eq!(form.summary().winner, 0);
    form.set(0, 2, "0".into());
    form.set(0, 3, "0".into());
    assert_eq!(form.summary().winner, 1);
    form.set(0, 4, " ".into());
    assert_eq!(form.summary().winner, 0);
    assert!(form.summary().detail.contains("请补齐缓存率"));
}

#[test]
fn percentage_syntax_is_only_allowed_as_a_single_cache_rate_suffix() {
    let mut form = form_with_coefficients("3", "4");
    for text in ["%", "％％", "80%%"] {
        form.set(0, 4, text.into());
        assert_eq!(form.models[0].field_error(4), "请输入有效数字");
        assert_eq!(form.summary().winner, -1);
        assert_eq!(form.ranking().len(), 1);
    }
    form.set(0, 4, "８０ ％".into());
    assert!(form.models[0].field_error(4).is_empty());
    for field in 0..4 {
        form.set(0, field, "1%".into());
        assert_eq!(form.models[0].field_error(field), "请输入有效数字");
        form.set(0, field, "1".into());
    }
}

#[test]
fn a_single_participant_cannot_be_declared_the_winner() {
    for value in ["0", "3", "1e-300"] {
        for index in 0..MODEL_COUNT {
            let mut form = FormState::default();
            form.set(index, 1, value.into());
            assert_eq!(form.ranking().len(), 1);
            assert_eq!(form.summary().winner, 0);
            assert_eq!(form.summary().headline, "至少填写两个模型才能比较");
            assert!(form.summary().detail.contains(&form.model_name(index)));
        }
    }
}

#[test]
fn insufficient_valid_models_and_errors_use_error_summary_and_counts() {
    for second in ["", "3", "-1", "NaN", "inf"] {
        let form = form_with_coefficients("bad", second);
        let errors = if ["", "3"].contains(&second) { 1 } else { 2 };
        assert_eq!(form.ranking().len(), usize::from(second == "3"));
        assert_eq!(form.summary().winner, -1);
        assert_eq!(form.summary().headline, "请先修正标红的数值");
        assert!(form
            .summary()
            .detail
            .contains(&format!("有 {errors} 个模型数值有误，未参与比较")));
    }
}

#[test]
fn nonexistent_third_and_fourth_models_cannot_affect_two_valid_models() {
    let mut form = form_with_coefficients("3", "4");
    let before = form.clone();
    for index in [2, 3] {
        form.set(index, 1, "bad".into());
        form.rename(index, "不存在".into());
        form.clear_model(index);
        assert_eq!(form, before);
        assert_eq!(form.summary().winner, 1);
        assert_eq!(form.summary().headline, "模型1 最便宜");
        assert_eq!(form.summary().detail, "便宜约 25.0% · 以较贵模型为基准");
        assert_eq!(
            form.ranking()
                .iter()
                .map(|entry| entry.index)
                .collect::<Vec<_>>(),
            [0, 1]
        );
    }
}

#[test]
fn two_model_rankings_assign_places_and_stable_ties() {
    for (values, indexes, places) in [
        (["3", "1"], [1, 0], [1, 2]),
        (["1", "3"], [0, 1], [1, 2]),
        (["2", "2"], [0, 1], [1, 1]),
    ] {
        let ranked = form_with_coefficients(values[0], values[1]).ranking();
        assert_eq!(
            ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
            indexes
        );
        assert_eq!(
            ranked.iter().map(|entry| entry.place).collect::<Vec<_>>(),
            places
        );
        assert!(ranked
            .iter()
            .filter(|entry| entry.is_best)
            .all(|entry| entry.place == 1));
    }
}

#[test]
fn generic_rank_preserves_multi_value_order_and_stable_ties() {
    for (values, indexes) in [
        ([3.0, 1.0, 1.0, 2.0], [1, 2, 3, 0]),
        ([3.0, 2.0, 2.0, 1.0], [3, 1, 2, 0]),
        ([4.0, 3.0, 2.0, 1.0], [3, 2, 1, 0]),
    ] {
        let ranked = rank(&values.map(Some));
        assert_eq!(
            ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
            indexes
        );
    }
}

#[test]
fn tied_named_models_have_no_unique_winner_or_savings() {
    let mut form = form_with_coefficients("1", "1");
    form.rename(0, "乙".into());
    form.rename(1, "丙".into());
    assert_eq!(form.model_name(0), "乙");
    assert_eq!(form.model_name(1), "丙");
    assert_eq!(form.summary().winner, 0);
    assert_eq!(form.summary().headline, "参与比较的模型一样贵");
    assert_eq!(form.summary().detail, "价格系数相同");
    let ranked = form.ranking();
    assert_eq!(ranked.len(), 2);
    assert!(ranked
        .iter()
        .all(|entry| entry.is_best && entry.saving_text == "—"));
}

#[test]
fn both_equal_models_have_no_saving_or_unique_winner() {
    let form = form_with_coefficients("2", "2");
    assert_eq!(form.summary().winner, 0);
    assert_eq!(form.summary().headline, "参与比较的模型一样贵");
    assert_eq!(
        form.ranking()
            .iter()
            .map(|entry| entry.index)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(form
        .ranking()
        .iter()
        .all(|entry| entry.is_best && entry.place == 1 && entry.saving_text == "—"));
}

#[test]
fn near_tie_groups_restore_original_order_without_merging_epsilon_chains() {
    // The generic rank API still accepts more than the two form models.
    let ranked = rank(&[
        Some(1.00000000000075),
        Some(1.0000000000015),
        Some(1.0),
        Some(3.0),
    ]);
    assert_eq!(
        ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
        [0, 2, 1, 3]
    );
    assert!(is_equal(ranked[0].coefficient, ranked[1].coefficient));
    assert!(is_equal(ranked[0].coefficient, ranked[2].coefficient));
    assert!(!is_equal(ranked[1].coefficient, ranked[2].coefficient));
    let form = form_with_coefficients("1.00000000000075", "1");
    assert_eq!(
        form.ranking()
            .iter()
            .map(|entry| entry.index)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(form
        .ranking()
        .iter()
        .all(|entry| entry.is_best && entry.place == 1));
    assert_eq!(form.summary().winner, 0);
    assert_eq!(form.summary().headline, "参与比较的模型一样贵");
}

#[test]
fn later_near_tie_groups_also_use_their_own_minimum_and_restore_order() {
    let ranked = rank(&[
        Some(2.0000000000015),
        Some(1.0),
        Some(2.0),
        Some(2.000000000003),
    ]);
    assert_eq!(
        ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
        [1, 0, 2, 3]
    );
    assert!(!is_equal(ranked[2].coefficient, ranked[3].coefficient));
}

#[test]
fn rank_skips_missing_values_and_handles_empty_input() {
    assert!(rank(&[]).is_empty());
    assert!(rank(&[None, None]).is_empty());
    let ranked = rank(&[Some(3.0), None, Some(1.0), Some(2.0)]);
    assert_eq!(
        ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
        [2, 3, 0]
    );
    assert_eq!(
        ranked
            .iter()
            .map(|entry| entry.coefficient)
            .collect::<Vec<_>>(),
        [1.0, 2.0, 3.0]
    );
}

#[test]
fn approximate_and_exact_ties_preserve_source_order_at_multiple_scales() {
    for scale in [1e-200, 1.0, 1e200] {
        let ranked = rank(&[Some(scale * (1.0 + 5e-13)), Some(scale), Some(scale), None]);
        assert_eq!(
            ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }
}

#[test]
fn equality_helper_matches_compare_and_saving_handles_zero_baselines() {
    for (a, b) in [(0.3, 0.1 + 0.2), (0.0, 0.0), (0.0, 1e-300), (1.0, 2.0)] {
        assert_eq!(is_equal(a, b), compare(a, b) == Verdict::Equal);
    }
    assert_eq!(saving_percent(1.0, 4.0), 75.0);
    assert_eq!(saving_percent(0.0, 1.0), 100.0);
    assert_eq!(saving_percent(1.0, 1.0), 0.0);
    assert_eq!(saving_percent(0.0, 0.0), 0.0);
    assert_eq!(saving_percent(1.0, -1.0), 0.0);
    assert_eq!(saving_percent(2.0, 1.0), -100.0);
}

#[test]
fn ranking_savings_use_true_minimum_even_if_the_first_entry_is_nearly_tied() {
    let ranked = rank(&[Some(1.00000000000075), Some(1.0), Some(2.0)]);
    assert_eq!(ranked[0].index, 0);
    assert!(ranked[0].coefficient > ranked[1].coefficient);
    let best = ranked
        .iter()
        .map(|entry| entry.coefficient)
        .reduce(f64::min)
        .unwrap();
    assert_eq!(best, 1.0);
    assert_eq!(saving_percent(best, ranked[2].coefficient), 50.0);
    let form = form_with_coefficients("1", "2");
    assert_eq!(form.ranking()[1].saving_text, "最便宜的比它便宜约 50.0%");
    assert_eq!(form.summary().detail, "便宜约 50.0% · 以较贵模型为基准");
}

#[test]
fn custom_names_are_displayed_trimmed_with_position_specific_empty_fallbacks() {
    let mut form = form_with_coefficients("4", "1");
    for index in 0..MODEL_COUNT {
        form.rename(index, "　 \t".into());
        assert_eq!(form.model_name(index), format!("模型{}", index + 1));
    }
    form.rename(1, "  自定义最便宜  ".into());
    assert_eq!(form.models[1].name, "  自定义最便宜  ");
    assert_eq!(form.model_name(1), "自定义最便宜");
    assert_eq!(form.summary().headline, "自定义最便宜 最便宜");
    assert_eq!(form.summary().winner, 2);
}

#[test]
fn rename_limits_unicode_characters_without_changing_values_or_other_models() {
    for index in 0..MODEL_COUNT {
        let mut form = form_with_coefficients("4", "1");
        let before = form.clone();
        form.rename(index, "😀中".repeat(20));
        assert_eq!(form.models[index].name, "😀中".repeat(15));
        assert_eq!(form.models[index].name.chars().count(), 30);
        assert_eq!(form.models[index].values, before.models[index].values);
        assert_eq!(form.models[1 - index], before.models[1 - index]);
        form.models[index].name = "长".repeat(50);
        assert_eq!(form.model_name(index).chars().count(), 30);
    }
}

#[test]
fn duplicate_names_do_not_merge_models_or_change_winner_indexes() {
    let mut form = form_with_coefficients("4", "1");
    for index in 0..MODEL_COUNT {
        form.rename(index, "同名".into());
    }
    assert_eq!(form.summary().winner, 2);
    assert_eq!(form.ranking().len(), 2);
}

#[test]
fn serialization_roundtrip_preserves_names_raw_text_and_invalid_values() {
    let mut form = form_with_coefficients(" ８０％ ", "invalid");
    form.rename(1, "自定义😀".into());
    form.models[0].values[2] = "1e-3".into();
    form.models[1].values[3] = "0.30".into();
    form.models[0].values[0] = " \t ".into();
    let json = serde_json::to_string(&form).unwrap();
    assert_eq!(serde_json::from_str::<FormState>(&json).unwrap(), form);
    let model = &form.models[0];
    assert_eq!(
        serde_json::from_str::<ModelInput>(&serde_json::to_string(model).unwrap()).unwrap(),
        *model
    );
}

#[test]
fn deserialization_missing_fields_uses_position_specific_defaults() {
    assert_eq!(
        serde_json::from_str::<FormState>("{}").unwrap(),
        FormState::default()
    );
    assert_eq!(
        serde_json::from_str::<ModelInput>("{}").unwrap(),
        ModelInput::default()
    );
    let form: FormState = serde_json::from_str(r#"{"models":[{}, {"values":["7"]}]}"#).unwrap();
    assert_eq!(form.models[0].name, "模型1");
    assert_eq!(form.models[1].name, "模型2");
    assert_eq!(
        form.models[1].values,
        ["7", "", "", "", ""].map(String::from)
    );
    let short: FormState = serde_json::from_str(r#"{"models":[{}]}"#).unwrap();
    assert_eq!(short.models[1], FormState::default().models[1]);
}

#[test]
fn deserialization_pads_short_arrays_and_truncates_long_arrays() {
    let form: FormState = serde_json::from_str(r#"{"models":[{"name":"A","values":["1","2","3","4","5","6"]},{},{},{},{"name":"ignored"}]}"#).unwrap();
    assert_eq!(form.models[0].name, "A");
    assert_eq!(
        form.models[0].values,
        ["1", "2", "3", "4", "5"].map(String::from)
    );
    assert_eq!(form.models.len(), 2);
    assert_eq!(form.models[1].name, "模型2");
    assert_eq!(
        serde_json::from_str::<FormState>(r#"{"models":[]}"#).unwrap(),
        FormState::default()
    );
    let model: ModelInput = serde_json::from_str(r#"{"values":["a","b"]}"#).unwrap();
    assert_eq!(model.values, ["a", "b", "", "", ""].map(String::from));
}

#[test]
fn two_equal_models_recover_equal_summary_after_each_invalid_model_is_fixed() {
    let mut form = form_with_coefficients("bad", "NaN");
    assert!(form.ranking().is_empty());
    assert_eq!(form.summary().winner, -1);
    form.set(0, 1, "2".into());
    assert_eq!(form.ranking().len(), 1);
    assert_eq!(form.summary().winner, -1);
    assert!(form
        .summary()
        .detail
        .contains("有 1 个模型数值有误，未参与比较"));
    form.set(1, 1, "2".into());
    assert_eq!(form.summary().winner, 0);
    assert_eq!(form.summary().headline, "参与比较的模型一样贵");
    assert_eq!(form.summary().detail, "价格系数相同");
    assert_eq!(form.ranking().len(), 2);
    assert!(form.ranking().iter().all(|entry| entry.is_best));
}

#[test]
fn ranking_does_not_treat_tiny_positive_values_as_zero_or_equal() {
    for (first, second, indexes, saving) in [
        ("2e-300", "0", [1, 0], "最便宜的比它便宜约 100.0%"),
        ("2e-300", "1e-300", [1, 0], "最便宜的比它便宜约 50.0%"),
        ("1e-300", "2e-300", [0, 1], "最便宜的比它便宜约 50.0%"),
    ] {
        let form = form_with_coefficients(first, second);
        let ranked = form.ranking();
        assert_eq!(
            ranked.iter().map(|entry| entry.index).collect::<Vec<_>>(),
            indexes
        );
        assert_eq!(
            ranked.iter().map(|entry| entry.place).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(form.summary().winner, (indexes[0] + 1) as i32);
        assert_eq!(
            form.coefficient_text(0),
            format_coefficient(first.parse().unwrap())
        );
        assert_eq!(
            form.coefficient_text(1),
            format_coefficient(second.parse().unwrap())
        );
        assert_eq!(ranked[1].saving_text, saving);
    }
}

#[test]
fn deserialization_preserves_explicit_empty_names_and_rejects_wrong_types() {
    let form: FormState =
        serde_json::from_str(r#"{"models":[{"name":""},{"name":"  "}]}"#).unwrap();
    assert_eq!(form.models[0].name, "");
    assert_eq!(form.models[1].name, "  ");
    assert_eq!(form.model_name(0), "模型1");
    assert_eq!(form.model_name(1), "模型2");
    for invalid in [
        r#"{"models":false}"#,
        r#"{"models":[{"values":false}]}"#,
        r#"{"models":[{"values":[3]}]}"#,
        r#"{"models":[{"name":3}]}"#,
    ] {
        assert!(
            serde_json::from_str::<FormState>(invalid).is_err(),
            "{invalid}"
        );
    }
}
