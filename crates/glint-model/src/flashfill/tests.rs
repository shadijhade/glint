use super::*;

#[test]
fn rewrites_compact_date_and_city_from_one_example() {
    let inputs = vec![
        "IMG_20260412_Tokyo.jpg".to_string(),
        "IMG_20260501_Kyoto.jpg".to_string(),
        "IMG_20260515_New_York.jpg".to_string(),
    ];
    let rule = synthesize(
        &[Example {
            index: 0,
            from: inputs[0].clone(),
            to: "2026-04-12 - Tokyo.jpg".to_string(),
        }],
        &inputs,
    )
    .expect("should synthesize date + city rule");

    assert_eq!(rule.apply(&inputs[0], 0), "2026-04-12 - Tokyo.jpg");
    assert_eq!(rule.apply(&inputs[1], 1), "2026-05-01 - Kyoto.jpg");
    assert_eq!(rule.apply(&inputs[2], 2), "2026-05-15 - New York.jpg");
}

#[test]
fn infers_sequence_numbering_and_lowercase_extension() {
    let inputs = vec![
        "DSC_0042_holiday.JPG".to_string(),
        "DSC_0043_beach.JPG".to_string(),
        "DSC_0044_sunset.JPG".to_string(),
    ];
    let rule = synthesize(
        &[
            Example {
                index: 0,
                from: inputs[0].clone(),
                to: "holiday_01.jpg".to_string(),
            },
            Example {
                index: 1,
                from: inputs[1].clone(),
                to: "beach_02.jpg".to_string(),
            },
        ],
        &inputs,
    )
    .expect("should synthesize sequence rule");

    assert_eq!(rule.apply(&inputs[0], 0), "holiday_01.jpg");
    assert_eq!(rule.apply(&inputs[1], 1), "beach_02.jpg");
    assert_eq!(rule.apply(&inputs[2], 2), "sunset_03.jpg");
}

#[test]
fn infers_custom_arithmetic_sequence_from_two_examples() {
    let inputs = vec![
        "shot_a.png".to_string(),
        "shot_b.png".to_string(),
        "shot_c.png".to_string(),
    ];
    let rule = synthesize(
        &[
            Example {
                index: 0,
                from: inputs[0].clone(),
                to: "scene_010.png".to_string(),
            },
            Example {
                index: 1,
                from: inputs[1].clone(),
                to: "scene_020.png".to_string(),
            },
        ],
        &inputs,
    )
    .expect("should synthesize step-10 sequence");

    assert_eq!(rule.apply(&inputs[2], 2), "scene_030.png");
}

#[test]
fn swaps_tokens_and_preserves_compound_tar_extension() {
    let inputs = vec!["Artist - Song.mp3".to_string(), "Bach - Fugue.mp3".to_string()];
    let rule = synthesize(
        &[Example {
            index: 0,
            from: inputs[0].clone(),
            to: "Song (Artist).mp3".to_string(),
        }],
        &inputs,
    )
    .expect("should swap tokens");
    assert_eq!(rule.apply(&inputs[1], 1), "Fugue (Bach).mp3");

    let tars = vec![
        "proj_20260102_alpha.tar.gz".to_string(),
        "proj_20260103_beta.tar.gz".to_string(),
    ];
    let tar_rule = synthesize(
        &[Example {
            index: 0,
            from: tars[0].clone(),
            to: "alpha_2026-01-02.tar.gz".to_string(),
        }],
        &tars,
    )
    .expect("should preserve .tar.gz");
    assert_eq!(tar_rule.apply(&tars[1], 1), "beta_2026-01-03.tar.gz");
}

#[test]
fn handles_unicode_and_arabic_names() {
    let inputs = vec![
        "ملف_20260412_تقرير.pdf".to_string(),
        "ملف_20260501_فاتورة.pdf".to_string(),
    ];
    let rule = synthesize(
        &[Example {
            index: 0,
            from: inputs[0].clone(),
            to: "2026-04-12 - تقرير.pdf".to_string(),
        }],
        &inputs,
    )
    .expect("should synthesize Arabic example");
    assert_eq!(rule.apply(&inputs[1], 1), "2026-05-01 - فاتورة.pdf");
}

#[test]
fn contradictory_examples_return_none() {
    let inputs = vec!["a_1.txt".to_string(), "b_2.txt".to_string()];
    // Completely unrelated target strings with no common structural program.
    let rule = synthesize(
        &[
            Example {
                index: 0,
                from: inputs[0].clone(),
                to: "zebra.txt".to_string(),
            },
            Example {
                index: 1,
                from: inputs[1].clone(),
                to: "mountain.txt".to_string(),
            },
        ],
        &inputs,
    );
    assert!(rule.is_none());
}

#[test]
fn rows_a_rival_reading_would_name_differently_are_in_doubt() {
    let inputs: Vec<String> = ["a_b.txt", "c_d.txt", "x_y_z.txt"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let example = Example {
        index: 0,
        from: inputs[0].clone(),
        to: "b.txt".to_string(),
    };
    let (rule, doubt) = synthesize_with_doubt(std::slice::from_ref(&example), &inputs).expect("a rule");
    // The same rule `synthesize` gives.
    assert_eq!(Some(rule), synthesize(std::slice::from_ref(&example), &inputs));
    // The second token counted from the start or the last counted from the end: the same for names with two
    // words, different for the one with three.
    assert_eq!(doubt, vec![false, false, true]);
}

#[test]
fn nothing_is_in_doubt_when_every_name_is_an_example_or_one_shape() {
    let inputs: Vec<String> = ["a_b.txt", "c_d.txt"].iter().map(ToString::to_string).collect();
    let example = Example {
        index: 0,
        from: inputs[0].clone(),
        to: "b.txt".to_string(),
    };
    let (_, doubt) = synthesize_with_doubt(&[example], &inputs).expect("a rule");
    assert_eq!(doubt, vec![false, false]);
    assert!(synthesize_with_doubt(&[], &inputs).is_none());
}

fn example(index: usize, from: &str, to: &str) -> Example {
    Example {
        index,
        from: from.to_string(),
        to: to.to_string(),
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn one_example_numbers_the_rest_from_its_position() {
    let inputs = names(&["DSC_0042_holiday.JPG", "DSC_0043_beach.JPG", "DSC_0044_sunset.JPG"]);
    let rule = synthesize(&[example(0, &inputs[0], "holiday_01.jpg")], &inputs).expect("a numbered rule");
    assert_eq!(rule.apply(&inputs[1], 1), "beach_02.jpg");
    assert_eq!(rule.apply(&inputs[2], 2), "sunset_03.jpg");
}

#[test]
fn two_examples_with_the_same_number_keep_it() {
    let inputs = names(&["a_x.txt", "b_y.txt", "c_z.txt"]);
    let rule = synthesize(
        &[example(0, &inputs[0], "x_05.txt"), example(1, &inputs[1], "y_05.txt")],
        &inputs,
    )
    .expect("a rule with a fixed number");
    assert_eq!(rule.apply(&inputs[2], 2), "z_05.txt");
}

#[test]
fn a_falling_step_keeps_its_sign_in_the_description() {
    let falling = describe_atoms(&[Atom::Seq {
        start: 9,
        step: -2,
        pad: 2,
    }]);
    assert_eq!(falling, "{n=9-2i:02}");
    let rising = describe_atoms(&[Atom::Seq {
        start: 9,
        step: 2,
        pad: 2,
    }]);
    assert_eq!(rising, "{n=9+2i:02}");
}

#[test]
fn numbers_that_fall_by_a_step_keep_falling() {
    let inputs = names(&["a_x.txt", "b_y.txt", "c_z.txt", "d_w.txt"]);
    let rule = synthesize(
        &[example(0, &inputs[0], "x_9.txt"), example(1, &inputs[1], "y_7.txt")],
        &inputs,
    )
    .expect("a counting-down rule");
    assert_eq!(rule.apply(&inputs[2], 2), "z_5.txt");
    assert_eq!(rule.apply(&inputs[3], 3), "w_3.txt");
}

#[test]
fn numbers_no_step_gets_from_one_row_to_the_next_make_no_rule() {
    let inputs = names(&["a_x.txt", "b_y.txt", "c_z.txt"]);
    // 1 at row 0 and 2 at row 2: half a step a row.
    assert!(
        synthesize(
            &[example(0, &inputs[0], "x_1.txt"), example(2, &inputs[2], "z_2.txt")],
            &inputs
        )
        .is_none()
    );
    // Two different numbers for the same row.
    assert!(
        synthesize(
            &[example(0, &inputs[0], "x_1.txt"), example(0, &inputs[1], "y_2.txt")],
            &inputs
        )
        .is_none()
    );
    // Letters where the second example should have its number.
    assert!(
        synthesize(
            &[example(0, &inputs[0], "x_1.txt"), example(1, &inputs[1], "y_b.txt")],
            &inputs
        )
        .is_none()
    );
}
