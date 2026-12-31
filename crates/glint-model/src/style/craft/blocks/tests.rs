use super::super::super::shader::Inputs;
use super::super::super::{BackdropPreset, Color};
use super::*;
use std::collections::HashSet;

/// Numbers that are as good as any others, the same ones each time.
struct Throws(u64);

impl Throws {
    /// One from 0 to less than `below`.
    fn below(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % below.max(1)
    }

    fn block(&mut self) -> Block {
        let kind = BlockKind::ALL[self.below(BlockKind::ALL.len())];
        let mut block = Block::new(kind);
        for (nth, dial) in kind.dials().iter().enumerate() {
            let way = usize::try_from(dial.most - dial.least).unwrap() + 1;
            block = block.with_dial(nth, dial.least + i32::try_from(self.below(way)).unwrap());
        }
        for nth in 0..kind.inks() {
            let own =
                Color([self.below(256), self.below(256), self.below(256)].map(|part| u8::try_from(part).unwrap()));
            let ink = NAMED
                .get(self.below(NAMED.len() + 1))
                .map_or(Source::Color(own), |(ink, _)| *ink);
            block = block.with_ink(nth, ink);
        }
        block
    }
}

/// Glint's colors for a dark window, in which each is another.
fn colors() -> [[f32; 3]; 5] {
    [
        [20, 24, 40],
        [90, 140, 255],
        [255, 90, 160],
        [255, 200, 80],
        [240, 170, 60],
    ]
    .map(|part| Inputs::parts(Color(part)))
}

/// How many colors that differ to the eye there are in a small picture of `program`.
fn colors_in(program: &ShaderProgram) -> usize {
    let dots = program.picture(48, 30, &Inputs::still(1.6, colors()));
    let all: HashSet<[u8; 3]> = dots
        .chunks(4)
        .map(|dot| [dot[0] / 16, dot[1] / 16, dot[2] / 16])
        .collect();
    all.len()
}

#[test]
fn each_block_is_found_again_in_the_program_that_it_makes_wherever_its_dials_are() {
    for kind in BlockKind::ALL {
        let usual = Block::new(*kind);
        let mut all = vec![usual];
        for (nth, dial) in kind.dials().iter().enumerate() {
            assert!(
                dial.least <= dial.usual && dial.usual <= dial.most,
                "{kind:?} {}",
                dial.name
            );
            all.extend((dial.least..=dial.most).map(|at| usual.with_dial(nth, at)));
        }
        for block in all {
            let chain = Chain::new(vec![block]).expect("there is room for one");
            assert_eq!(Chain::of(&chain.program()), Some(chain), "{block:?}");
        }
        assert_eq!(
            usual.with_dial(0, i32::MAX).dial(0),
            kind.dials().first().map_or(0, |dial| dial.most)
        );
    }
}

#[test]
fn the_blocks_of_a_picture_are_found_again_in_its_program_and_in_its_file() {
    let mut throws = Throws(7);
    let (mut most, mut full) = (0, 0);
    for _ in 0..4000 {
        let mut chain = Chain::default();
        for _ in 0..throws.below(24) {
            let block = throws.block();
            let mut blocks = chain.blocks().to_vec();
            blocks.insert(throws.below(blocks.len() + 1), block);
            match Chain::new(blocks) {
                Some(longer) => chain = longer,
                None => full += 1,
            }
        }
        let program = chain.program();
        assert_eq!(program.steps().len(), chain.steps());
        assert_eq!(Chain::of(&program).as_ref(), Some(&chain), "{chain:?}");
        let said = serde_json::to_value(&program).unwrap();
        let read = ShaderProgram::read(&said).expect("what is written is read");
        assert_eq!(Chain::of(&read).as_ref(), Some(&chain), "{said}");
        most = most.max(chain.blocks().len());
    }
    assert!(most >= 12 && full > 100, "long ones were tried too: {most}, {full}");
}

#[test]
fn a_program_that_was_made_another_way_has_no_blocks() {
    for preset in BackdropPreset::ALL {
        assert_eq!(Chain::of(preset.program()), None, "{preset:?}");
    }
    let read = |said: &str| ShaderProgram::read(&serde_json::from_str(said).unwrap()).unwrap();
    let begins = r#"["set", "r0", "@window"], ["set", "r1", "p"]"#;
    assert_eq!(Chain::of(&read(&format!("[{begins}]"))), Some(Chain::default()));
    // No dial is there, and no block is half there.
    for other in [
        r#"["fold", "r1", "r1", 90]"#,
        r#"["fold", "r1", "r1", 6.5]"#,
        r#"["fold", "r2", "r1", 6]"#,
        r#"["mul", "r3", "time", 0.1]"#,
    ] {
        assert_eq!(Chain::of(&read(&format!("[{begins}, {other}]"))), None, "{other}");
    }
}

#[test]
fn a_block_is_put_in_taken_out_moved_and_changed() {
    let chain = Start::Hills.chain();
    let kinds = |chain: &Chain| chain.blocks().iter().map(Block::kind).collect::<Vec<_>>();
    let [drift, clouds, lines, paint] = kinds(&chain)[..] else {
        panic!("{chain:?}")
    };
    let more = chain.added(1, BlockKind::Swirl).expect("there is room");
    assert_eq!(kinds(&more), [drift, BlockKind::Swirl, clouds, lines, paint]);
    assert_eq!(more.removed(1), chain);
    assert_eq!(kinds(&chain.moved(0, 2)), [clouds, lines, drift, paint]);
    assert_eq!(kinds(&chain.moved(3, 0)), [paint, drift, clouds, lines]);
    assert_eq!(chain.moved(9, 0), chain);
    assert_eq!(chain.moved(1, 99).blocks().last().map(Block::kind), Some(clouds));
    let other = Block::new(BlockKind::Paint).with_ink(0, Source::Glow).with_dial(0, 5);
    assert_eq!(chain.with(3, other).map(|chain| chain.blocks()[3]), Some(other));
    assert_eq!(chain.with(9, other), None);
    // What is no color is none for a block, and no block has more colors than its kind.
    assert_eq!(other.with_ink(0, Source::Time), other);
    assert_eq!((other.with_ink(1, Source::Glow), other.ink(1)), (other, None));
    // It is full at some time, and says so before.
    let mut full = chain;
    while full.has_room(BlockKind::Wave) {
        full = full.added(usize::MAX, BlockKind::Wave).expect("it had room");
    }
    assert_eq!(full.added(0, BlockKind::Wave), None);
    assert!(full.steps() <= ShaderProgram::MOST && full.steps() + BlockKind::Wave.steps() > ShaderProgram::MOST);
}

#[test]
fn a_picture_to_begin_with_shows_something_and_so_does_each_block_of_it() {
    let mut pictures = HashSet::new();
    for start in Start::ALL {
        let chain = start.chain();
        assert_eq!(
            chain.blocks().is_empty(),
            *start == Start::Empty,
            "{start:?} has no room"
        );
        let program = chain.program();
        assert!(
            pictures.insert(program.picture(48, 30, &Inputs::still(1.6, colors()))),
            "{start:?} is another one"
        );
        if *start == Start::Empty {
            assert_eq!(colors_in(&program), 1);
            continue;
        }
        assert!(colors_in(&program) >= 4, "{start:?}: {} colors", colors_in(&program));
        for nth in 0..chain.blocks().len() {
            let shown = chain.shown(nth).unwrap_or_else(|| panic!("{start:?}: block {nth}"));
            assert!(colors_in(&shown) >= 2, "{start:?}: block {nth} shows nothing");
        }
        assert_eq!(chain.shown(chain.blocks().len()), None);
    }
}

#[test]
fn what_a_block_does_is_seen_in_the_picture() {
    let at = |blocks: Vec<Block>, across: f32, down: f32| {
        let chain = Chain::new(blocks).expect("there is room");
        chain.program().at(&Inputs::still(1., colors()).at([across, down]))
    };
    let block = Block::new;
    let (window, accent) = (colors()[0], colors()[1]);
    let near = |one: [f32; 3], other: [f32; 3]| one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.01);
    let paint = block(BlockKind::Paint).with_dial(0, 100);
    // A disk is in the middle, and beside it nothing: moved aside, it is where it was moved to.
    let disk = block(BlockKind::Disk).with_dial(0, 30).with_dial(1, 1);
    assert!(near(at(vec![disk, paint], 0.5, 0.5), accent) && near(at(vec![disk, paint], 0.9, 0.5), window));
    let aside = block(BlockKind::Aside).with_dial(0, 80).with_dial(1, 0);
    assert!(near(at(vec![aside, disk, paint], 0.9, 0.5), accent));
    // Twice as large, it is where it wasn't.
    let large = block(BlockKind::Zoom).with_dial(0, 300);
    assert!(near(at(vec![large, disk, paint], 0.9, 0.5), accent));
    // The other way round, there is none of it in the middle.
    let turned = block(BlockKind::Turned);
    assert!(
        near(at(vec![disk, turned, paint], 0.5, 0.5), window) && near(at(vec![disk, turned, paint], 0.9, 0.5), accent)
    );
    // From side to side it is nothing at the top and all at the foot, and a quarter of a turn on at the sides.
    let slope = block(BlockKind::Slope);
    assert!(near(at(vec![slope, paint], 0.5, 0.), window) && near(at(vec![slope, paint], 0.5, 1.), accent));
    // It fades to where nothing is left.
    let fade = block(BlockKind::Fade).with_dial(0, 60).with_dial(1, 20);
    let all = [block(BlockKind::Disk).with_dial(0, 200), fade, paint];
    assert!(near(at(all.to_vec(), 0.5, 0.1), accent) && near(at(all.to_vec(), 0.5, 0.7), window));
    // What was painted before a new layer is still there under what comes after it.
    let small = block(BlockKind::Disk).with_dial(0, 10).with_dial(1, 1);
    let second = paint.with_ink(0, Source::Second);
    let two = vec![aside, disk, paint, block(BlockKind::Layer), small, second];
    assert!(near(at(two.clone(), 0.9, 0.5), accent) && near(at(two, 0.5, 0.5), colors()[2]));
}

#[test]
fn a_block_moves_with_what_it_goes_with() {
    use OpCode::{Pick, Set};
    let program = |kind: BlockKind| {
        Chain::new(vec![Block::new(kind), Block::new(BlockKind::Clouds)])
            .unwrap()
            .program()
    };
    for (kind, source) in [
        (BlockKind::Drift, Source::Time),
        (BlockKind::Spin, Source::Time),
        (BlockKind::Pulse, Source::Time),
        (BlockKind::Pointer, Source::Pointer),
        (BlockKind::Scroll, Source::Scroll),
    ] {
        assert!(program(kind).reads(source) && program(kind).moves(), "{kind:?}");
    }
    assert!(!program(BlockKind::Swirl).moves());
    // Every block ends in the register that its group is about, and a step that takes one value says no more.
    for kind in BlockKind::ALL {
        let last = kind.recipe().steps.last().expect("a step").out;
        let about = match kind.group() {
            Group::Paint => 0,
            Group::Place => 1,
            Group::Shape | Group::Change => 2,
        };
        assert_eq!(last, about, "{kind:?}");
        for step in kind.recipe().steps {
            let spare = step.takes.iter().skip(step.code.takes());
            assert!(spare.clone().all(|slot| *slot == Slot::Is(Source::NONE)), "{kind:?}");
            assert!(
                step.code != Pick && step.code != Set || step.takes[0] != Slot::Is(Source::NONE),
                "{kind:?}"
            );
        }
    }
}
