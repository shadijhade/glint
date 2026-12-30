use super::*;
use serde_json::json;

/// The window's color, its accent, its second color, its light and its folders, for a picture to be made in.
const COLORS: [[f32; 3]; 5] = [
    [0.1, 0.1, 0.2],
    [1., 0.3, 0.5],
    [0.2, 0.8, 1.],
    [1., 0.9, 0.5],
    [0.9, 0.7, 0.2],
];

fn program(said: &Value) -> ShaderProgram {
    ShaderProgram::read(said).unwrap_or_else(|why| panic!("{said}: {why}"))
}

/// The color `said` gives the dot at `uv` of a square picture that stands still.
fn at(said: &Value, uv: [f32; 2]) -> [f32; 3] {
    program(said).at(&Inputs::still(1., COLORS).at(uv))
}

fn near(one: [f32; 3], other: [f32; 3]) -> bool {
    one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.002)
}

#[test]
fn a_program_is_read_as_it_is_written() {
    let said = json!([
        ["fbm", "r1", "p", 2.5, 4],
        ["circle", "r2", "p", [0.25, -0.5], 0.3],
        ["smoothstep", "r2", 0.01, -0.01, "r2"],
        ["mix", "r3", "@window", "#ff4d8d", "r1"],
        ["line", "r4", "uv", [0, 0, 1, 1], 0.02],
        ["mix", "r0", "r3", "@glow", "r2"],
        ["add", "r0", "r0", [0, 0, 0.125, 1]],
        ["rotate", "r5", "pointer", "time"],
        ["sub", "r6", "scroll", "@folder"],
        ["min", "r7", "@accent", "@second"]
    ]);
    let read = program(&said);
    assert_eq!(read.steps().len(), 10);
    assert_eq!(serde_json::to_value(&read).unwrap(), said);
    assert_eq!(serde_json::from_value::<ShaderProgram>(said).unwrap(), read);
    // Four alike are one number, and nothing is written after the last that says something.
    let short = program(&json!([
        ["add", "r0", [2, 2, 2, 2], [1, 0, 0, 0]],
        ["set", "r1", [0.5]]
    ]));
    assert_eq!(
        serde_json::to_value(&short).unwrap(),
        json!([["add", "r0", 2, [1, 0]], ["set", "r1", [0.5, 0]]])
    );
}

#[test]
fn what_is_no_program_says_why() {
    let why = |said: Value| ShaderProgram::read(&said).unwrap_err();
    assert_eq!(why(json!([])), ShaderError::Length);
    assert_eq!(why(json!("aurora")), ShaderError::NotAStep);
    assert_eq!(why(Value::from(vec![json!(["set", "r0", 1]); 33])), ShaderError::Length);
    assert_eq!(
        why(json!([["blur", "r0", "uv"]])),
        ShaderError::NoSuchStep("blur".to_owned())
    );
    assert_eq!(why(json!([["set", "r8", "uv"]])), ShaderError::Register);
    assert_eq!(why(json!([["set", "x", "uv"]])), ShaderError::Register);
    assert_eq!(why(json!([["set", "r0", "r9"]])), ShaderError::Value);
    assert_eq!(why(json!([["set", "r0", "r01"]])), ShaderError::Value);
    assert_eq!(why(json!([["mix", "r0", "uv", "p"]])), ShaderError::Values("mix", 3));
    assert_eq!(why(json!([["abs", "r0", "uv", "p"]])), ShaderError::Values("abs", 1));
    assert_eq!(why(json!([["set", "r0", "@sky"]])), ShaderError::Value);
    assert_eq!(why(json!([["set", "r0", 1e9]])), ShaderError::Value);
    assert_eq!(why(json!([["set", "r0", [1, 2, 3, 4, 5]]])), ShaderError::Value);
    assert_eq!(why(json!([["set", "r0", true]])), ShaderError::Value);
    assert_eq!(why(json!([7])), ShaderError::NotAStep);
    let many: Vec<Value> = (0..17)
        .map(|nth| json!(["add", "r0", nth, f64::from(nth) + 0.5]))
        .collect();
    assert_eq!(why(Value::from(many)), ShaderError::Numbers);
    // A step that takes a register there is none of is no step, however it came to be.
    let step = Op {
        code: OpCode::Set,
        out: 0,
        takes: [Source::Reg(8), Source::NONE, Source::NONE],
    };
    assert_eq!(ShaderProgram::new(vec![step]), Err(ShaderError::Register));
}

#[test]
fn every_step_has_a_name_of_its_own_and_takes_one_to_three_values() {
    assert!(OpCode::ALL.len() <= 32);
    for (code, number) in OpCode::ALL.iter().zip(0_u32..) {
        assert_eq!(code.number(), number);
        assert_eq!(OpCode::named(code.slot()), Some(*code));
        assert!((1..=3).contains(&code.takes()), "{}", code.slot());
    }
    assert_eq!(OpCode::named("jump"), None);
}

#[test]
fn the_steps_make_what_they_say() {
    assert!(near(at(&json!([["set", "r0", "@accent"]]), [0.3, 0.3]), COLORS[1]));
    assert!(near(at(&json!([["set", "r0", "#ff0000"]]), [0.3, 0.3]), [1., 0., 0.]));
    assert!(near(
        at(&json!([["mix", "r0", "@window", "@accent", 0.5]]), [0.5, 0.5]),
        [0.55, 0.2, 0.35]
    ));
    // Where the dot is: from the start and the top, and from the middle.
    assert!(near(at(&json!([["set", "r0", "uv"]]), [0.25, 0.75]), [0.25, 0.75, 0.]));
    assert!(near(at(&json!([["abs", "r0", "p"]]), [0.25, 1.]), [0.5, 1., 0.]));
    // A circle in the middle: white inside, black outside.
    let disk = json!([["circle", "r1", "p", [0, 0], 0.5], ["step", "r0", "r1", 0]]);
    assert!(near(at(&disk, [0.5, 0.5]), [1.; 3]));
    assert!(near(at(&disk, [0.95, 0.5]), [0.; 3]));
    let boxed = json!([["box", "r1", "p", [0, 0], [0.5, 0.25]], ["step", "r0", "r1", 0]]);
    assert!(near(at(&boxed, [0.7, 0.55]), [1.; 3]));
    assert!(near(at(&boxed, [0.5, 0.7]), [0.; 3]));
    let ring = json!([["ring", "r1", "p", [0, 0], [0.5, 0.1]], ["step", "r0", "r1", 0]]);
    assert!(near(at(&ring, [0.75, 0.5]), [1.; 3]));
    assert!(near(at(&ring, [0.5, 0.5]), [0.; 3]));
    let line = json!([["line", "r1", "uv", [0, 0, 1, 1], 0.05], ["step", "r0", "r1", 0]]);
    assert!(near(at(&line, [0.4, 0.4]), [1.; 3]));
    assert!(near(at(&line, [0.9, 0.1]), [0.; 3]));
    // Numbers by themselves.
    let sum = json!([
        ["add", "r1", 0.25, 0.5],
        ["mul", "r1", "r1", 2],
        ["sub", "r1", "r1", 1],
        ["set", "r0", "r1"]
    ]);
    assert!(near(at(&sum, [0.; 2]), [0.5; 3]));
    assert!(
        near(at(&json!([["div", "r0", 1, 0]]), [0.; 2]), [0.; 3]),
        "nothing is divided by nothing"
    );
    assert!(near(at(&json!([["pow", "r0", -0.5, 2]]), [0.; 2]), [0.25; 3]));
    assert!(near(at(&json!([["fract", "r0", 2.75]]), [0.; 2]), [0.75; 3]));
    assert!(near(
        at(&json!([["clamp", "r0", [2, -1, 0.5], 0, 1]]), [0.; 2]),
        [1., 0., 0.5]
    ));
    assert!(near(
        at(&json!([["smoothstep", "r0", 0, 1, [0.5, -3, 9]]]), [0.; 2]),
        [0.5, 0., 1.]
    ));
    assert!(
        near(at(&json!([["smoothstep", "r0", 1, 0, 0.25]]), [0.; 2]), [0.84375; 3]),
        "the other way round"
    );
    assert!(near(
        at(&json!([["pick", "r0", [0.1, 0.2, 0.3, 0.4], 2]]), [0.; 2]),
        [0.3; 3]
    ));
    assert!(near(
        at(&json!([["vec", "r0", 0.1, 0.2, 0.3]]), [0.; 2]),
        [0.1, 0.2, 0.3]
    ));
    assert!(near(at(&json!([["length", "r0", [0.3, 0.4]]]), [0.; 2]), [0.5; 3]));
    assert!(near(
        at(&json!([["dot", "r0", [0.5, 0.5], [1, 0.5]]]), [0.; 2]),
        [0.75; 3]
    ));
    assert!(near(
        at(&json!([["rotate", "r0", [1, 0], std::f64::consts::FRAC_PI_2]]), [0.; 2]),
        [0., 1., 0.]
    ));
    assert!(near(at(&json!([["polar", "r0", [0, 0.5]]]), [0.; 2]), [0.5, 0.75, 0.]));
    assert!(near(at(&json!([["sinCos", "r0", [0, 0]]]), [0.; 2]), [0., 1., 0.]));
    assert!(near(
        at(&json!([["palette", "r0", 0, [0, 0.25, 0.5], 1]]), [0.; 2]),
        [1., 0.5, 0.]
    ));
    // What the last step leaves in the first register is kept to what a screen has.
    assert!(near(at(&json!([["set", "r0", [7, -7, 0.5]]]), [0.; 2]), [1., 0., 0.5]));
}

#[test]
fn noise_is_the_same_for_the_same_place_and_never_out_of_its_bounds() {
    for step in ["noise", "worley"] {
        let said = json!([[step, "r0", "p", 6]]);
        let mut seen = Vec::new();
        for nth in 0..40_u8 {
            let uv = [f32::from(nth) / 40., f32::from(nth % 7) / 7.];
            let [one, ..] = at(&said, uv);
            assert_eq!(at(&said, uv), [one; 3], "{step}");
            assert!((0. ..=1.).contains(&one), "{step}: {one}");
            seen.push(one);
        }
        let (least, most) = seen
            .iter()
            .fold((1_f32, 0_f32), |(least, most), one| (least.min(*one), most.max(*one)));
        assert!(most - least > 0.3, "{step} is no flat color: {least} to {most}");
    }
    let fine = json!([
        ["fbm", "r0", "p", 3, 5],
        ["warp", "r1", "p", 0.5],
        ["fold", "r2", "r1", 6]
    ]);
    let [one, ..] = at(&fine, [0.2, 0.7]);
    assert!((0. ..=1.).contains(&one));
}

#[test]
fn a_picture_that_reads_no_time_stands_still() {
    let still = program(&json!([["fbm", "r0", "p", 2, 3]]));
    let goes = program(&json!([["add", "r1", "p", "time"], ["noise", "r0", "r1", 2]]));
    assert!(!still.moves() && goes.moves());
    assert!(goes.reads(Source::Time) && !goes.reads(Source::Pointer));
    let with = Inputs::still(1.6, COLORS).at([0.3, 0.6]);
    assert_eq!(still.at(&with), still.at(&Inputs { time: 9., ..with }));
    assert_ne!(goes.at(&with), goes.at(&Inputs { time: 9., ..with }));
    let follows = program(&json!([
        ["circle", "r1", "uv", "pointer", 0.1],
        ["step", "r0", "r1", 0]
    ]));
    assert!(follows.moves());
    // Larger shapes: the same picture, seen from nearer.
    let near_by = Inputs { zoom: 2., ..with };
    let disk = program(&json!([["circle", "r1", "p", [0, 0], 0.5], ["step", "r0", "r1", 0]]));
    assert_eq!(disk.at(&with.at([0.75, 0.5])), [0.; 3]);
    assert_eq!(disk.at(&near_by.at([0.75, 0.5])), [1.; 3]);
}

#[test]
fn the_graphics_card_is_given_each_number_once() {
    let read = program(&json!([
        ["mul", "r1", "p", 2],
        ["add", "r1", "r1", 2],
        ["mix", "r0", "@window", "#ffffff", "r1"],
        ["set", "r7", "time"]
    ]));
    let packed = read.packed();
    assert_eq!(packed.numbers, [[2.; 4], [1.; 4]]);
    assert_eq!(packed.steps.len(), 4);
    let mul = OpCode::Mul.number();
    assert_eq!(packed.steps[0], [mul, 1, Packed::NAMED + 1, Packed::NUMBERS, 0]);
    assert_eq!(packed.steps[1][2..], [1, Packed::NUMBERS, 0]);
    assert_eq!(packed.steps[2][2..], [Packed::NAMED + 5, Packed::NUMBERS + 1, 1]);
    assert_eq!(packed.steps[3][..3], [OpCode::Set.number(), 7, Packed::NAMED + 2]);
}

#[test]
fn glints_own_pictures_are_programs_as_a_theme_writes_them() {
    let with = Inputs::still(1.6, COLORS);
    for preset in BackdropPreset::ALL {
        let said: Value = serde_json::from_str(presets::text(*preset)).unwrap();
        let read = ShaderProgram::read(&said).unwrap_or_else(|why| panic!("{}: {why}", preset.slot()));
        assert_eq!(&read, preset.program(), "{}", preset.slot());
        assert!(read.steps().len() > 5 && read.moves(), "{}", preset.slot());
        // More than one color, and none that a screen has not.
        let picture = read.picture(16, 10, &with);
        assert_eq!(picture.len(), 16 * 10 * 4);
        let first = picture.get(..4).unwrap();
        let dots = picture.as_chunks::<4>().0;
        assert!(dots.iter().any(|dot| dot.as_slice() != first), "{}", preset.slot());
        assert!(dots.iter().all(|dot| dot[3] == 255));
    }
}

#[test]
fn a_picture_is_a_name_or_a_kind_with_what_it_says() {
    let read = |said: Value| serde_json::from_value::<BackdropFx>(said).ok();
    let aurora = read(json!("aurora")).unwrap();
    assert_eq!(aurora, BackdropFx::new(BackdropSource::Preset(BackdropPreset::Aurora)));
    assert_eq!(serde_json::to_value(&aurora).unwrap(), json!("aurora"));
    assert_eq!(read(json!({"kind": "aurora"})), Some(aurora.clone()));
    let grid = read(json!({"kind": "synthGrid", "strength": 80, "speed": 0, "scale": 250})).unwrap();
    assert_eq!((grid.strength.get(), grid.speed.get(), grid.scale.get()), (80, 0, 100));
    assert!(!grid.moves(), "it stands still at no speed");
    assert!(aurora.moves());
    assert_eq!(
        serde_json::to_value(&grid).unwrap(),
        json!({"kind": "synthGrid", "strength": 80, "speed": 0, "scale": 100})
    );
    let own = json!({"kind": "custom", "ops": [["mix", "r0", "@window", "@accent", 0.5]], "strength": 30});
    let custom = read(own.clone()).unwrap();
    assert_eq!(custom.program().steps().len(), 1);
    assert_eq!(serde_json::to_value(&custom).unwrap(), own);
    assert!(!custom.moves());
    for wrong in [
        json!("plasma"),
        json!({"kind": "custom"}),
        json!({"kind": "custom", "ops": []}),
        json!({"ops": [["set", "r0", "uv"]]}),
        json!(7),
    ] {
        assert_eq!(read(wrong.clone()), None, "{wrong}");
    }
    assert!((aurora.pace() - 1.).abs() < 1e-6 && (aurora.zoom() - 1.).abs() < 1e-6);
    assert!((grid.zoom() - 4.).abs() < 1e-4 && grid.pace().abs() < 1e-6);
}
