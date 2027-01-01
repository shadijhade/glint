//! The preview of a font: a text in it, its glyphs, what it says of itself, and the CSS for a web page.

use super::kept::{Block, Keeps, Kept, Preset, Sample, Tab};
use crate::font::container::{Format, Outlines};
use crate::font::facts::{Facts, Script, weight_name};
use crate::font::license::License;
use crate::font::sort::css_of;
use crate::font::{self, Font, draw};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{self, Cell, Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// How many glyphs are shown at once, and the most of all that a font has.
const ON_PAGE: usize = 48;
const MOST_OF_ALL: usize = 4_800;

/// How large a WOFF2 is at most that is ready for the web, and how large any font is that isn't.
const SMALL: f64 = 120.0 * 1_024.0;
const LARGE: f64 = 250.0 * 1_024.0;

impl Preset {
    /// The text that it is.
    const fn text(self) -> &'static str {
        match self {
            Self::Pangram => "The quick brown fox jumps over the lazy dog",
            Self::Alphabet => "ABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz\n0123456789",
            Self::Code => "const ratio = (a !== b) => a >= 0 ? [1lI, 0O] : { ok: true };",
            Self::Numbers => "0123456789  $1,248.50  €940.00  +42.8%  2026-12-29",
            Self::Arabic => "أبجد هوز حطي كلمن سعفص قرشت ثخذ ضظغ 0123456789",
            Self::Cyrillic => "Съешь же ещё этих мягких французских булок, да выпей чаю",
            Self::Greek => "Ταχίστη αλώπηξ βαφής ψημένη γη, δρασκελίζει υπέρ νωθρού κυνός",
            Self::Hebrew => "דג סקרן שט בים מאוכזב ולפתע מצא חברה 0123456789",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Pangram => say!("Pangram"),
            Self::Alphabet => say!("Alphabet & Digits"),
            Self::Code => say!("Code sample"),
            Self::Numbers => say!("Numbers & Currency"),
            Self::Arabic => say!("Arabic"),
            Self::Cyrillic => say!("Cyrillic"),
            Self::Greek => say!("Greek"),
            Self::Hebrew => say!("Hebrew"),
        }
    }

    /// The script that a font needs for it, if it isn't Latin.
    const fn script(self) -> Option<Script> {
        match self {
            Self::Arabic => Some(Script::Arabic),
            Self::Cyrillic => Some(Script::Cyrillic),
            Self::Greek => Some(Script::Greek),
            Self::Hebrew => Some(Script::Hebrew),
            Self::Pangram | Self::Alphabet | Self::Code | Self::Numbers => None,
        }
    }

    /// Whether there is anything to see of it in a font that says this of itself.
    fn is_for(self, facts: &Facts) -> bool {
        self.script().is_none_or(|script| facts.has(script))
    }

    /// The one that shows most of a font.
    fn best_for(facts: &Facts) -> Self {
        if facts.is_mono {
            return Self::Code;
        }
        let own = [Self::Arabic, Self::Cyrillic, Self::Greek, Self::Hebrew];
        let own = own.into_iter().find(|preset| preset.is_for(facts));
        own.filter(|_| !facts.has(Script::Latin)).unwrap_or(Self::Pangram)
    }
}

impl Block {
    fn label(self) -> String {
        match self {
            Self::Basic => say!("Basic Latin"),
            Self::Signs => say!("Digits & Punctuation"),
            Self::LatinExtended => say!("Latin Extended"),
            Self::Symbols => say!("Symbols & Arrows"),
            Self::Greek => say!("Greek"),
            Self::Cyrillic => say!("Cyrillic"),
            Self::Arabic => say!("Arabic"),
            Self::Hebrew => say!("Hebrew"),
            Self::All => say!("All mapped glyphs"),
        }
    }

    /// Whether `character` is in it.
    fn has(self, character: u32) -> bool {
        match self {
            Self::Basic => matches!(character, 0x41..=0x5a | 0x61..=0x7a),
            Self::Signs => matches!(character, 0x21..=0x40 | 0x5b..=0x60 | 0x7b..=0x7e),
            Self::LatinExtended => (0xa0..=0x24f).contains(&character),
            Self::Symbols => (0x2000..=0x2bff).contains(&character),
            Self::Greek => (0x370..=0x3ff).contains(&character),
            Self::Cyrillic => (0x400..=0x4ff).contains(&character),
            Self::Arabic => (0x600..=0x6ff).contains(&character),
            Self::Hebrew => (0x590..=0x5ff).contains(&character),
            Self::All => character > 0x20,
        }
    }

    /// The characters in it that the font has.
    fn of(self, font: &Font) -> Vec<u32> {
        let most = if self == Self::All { MOST_OF_ALL } else { usize::MAX };
        let all = font.characters().into_iter();
        all.filter(|character| self.has(*character)).take(most).collect()
    }

    /// The one that a font has most to show in.
    fn best_for(font: &Font) -> Self {
        let blocks = [
            (0x41, Self::Basic),
            (0x627, Self::Arabic),
            (0x410, Self::Cyrillic),
            (0x391, Self::Greek),
            (0x5d0, Self::Hebrew),
        ];
        let block = blocks.iter().find(|(letter, _)| font.glyph(*letter) > 0);
        block.map_or(Self::All, |(_, block)| *block)
    }
}

/// A font, and how it is shown.
struct Shown {
    item: Item,
    keeps: Rc<Keeps>,
    font: RefCell<Rc<Font>>,
    now: RefCell<Now>,
}

/// What the person has set for this font. What of that stays for the next one is in `kept`.
struct Now {
    kept: Kept,
    face: usize,
    /// The text, and the one of those that are there that it began with.
    preset: Preset,
    text: String,
    block: Block,
    /// What they look for among the glyphs, and how many pages on they are.
    query: String,
    page: usize,
}

impl Now {
    /// How `font` is shown, if the preview is set so. What it has nothing to show in isn't taken from there.
    fn of(font: &Font, kept: Kept) -> Self {
        let facts = &font.facts;
        let (preset, text) = match &kept.sample {
            Some(Sample::Own(text)) => (Preset::best_for(facts), text.clone()),
            Some(Sample::Preset(preset)) if preset.is_for(facts) => (*preset, preset.text().to_owned()),
            _ => {
                let preset = Preset::best_for(facts);
                (preset, preset.text().to_owned())
            }
        };
        let block = kept.block.filter(|block| !block.of(font).is_empty());
        Self {
            face: 0,
            preset,
            text,
            block: block.unwrap_or_else(|| Block::best_for(font)),
            query: String::new(),
            page: 0,
            kept,
        }
    }
}

/// Shows the font that `look` is for.
pub async fn font(look: Stay, keeps: Rc<Keeps>) -> Done<Option<View>> {
    let item = look.item()?;
    let font = font::open(&item, 0).await?;
    let kept = keeps.get().await?;
    let shown = Rc::new(Shown {
        now: RefCell::new(Now::of(&font, kept)),
        font: RefCell::new(Rc::new(font)),
        item,
        keeps,
    });
    Ok(ui::view(move || shown.page(&look)))
}

impl Shown {
    /// Changes how the font is shown. What of that stays for the next one is kept.
    fn sets(&self, set: impl FnOnce(&mut Now)) {
        let mut now = self.now.borrow_mut();
        set(&mut now);
        self.keeps.set(now.kept.clone());
    }

    /// Shows another font of the same file.
    async fn turns_to(&self, face: usize) -> Done {
        let font = font::open(&self.item, face).await?;
        *self.font.borrow_mut() = Rc::new(font);
        self.sets(|now| {
            now.face = face;
            now.page = 0;
        });
        Ok(())
    }

    fn page(self: &Rc<Self>, look: &Stay) -> Leaf {
        let font = Rc::clone(&self.font.borrow());
        let facts = &font.facts;
        let about = format::facts([
            facts.style.clone(),
            format!("{} ({})", facts.weight, weight_name(facts.weight)),
            if facts.is_variable() {
                say!("Variable")
            } else {
                String::new()
            },
            if facts.is_mono {
                say!("Monospace")
            } else {
                String::new()
            },
            say!("{n} glyphs", n = facts.glyphs),
            facts.license.name(),
        ]);
        let tabs = [
            (Tab::Specimen, say!("Specimen"), "type"),
            (Tab::Glyphs, say!("Glyphs"), "grid-3x3"),
            (Tab::Details, say!("Details"), "info"),
            (Tab::Css, "CSS".into(), "code"),
        ];
        let open = self.now.borrow().kept.tab;
        let (me, labels) = (
            Rc::clone(self),
            tabs.iter()
                .map(|(_, label, icon)| (label.clone(), Some((*icon).into()))),
        );
        let tabs = ui::tabs(
            tabs.iter().position(|(tab, ..)| *tab == open).unwrap_or(0),
            labels.collect(),
            does!([me] |tab: usize| {
                let tab = Tab::ALL.get(tab).copied().unwrap_or(Tab::Specimen);
                me.sets(|now| now.kept.tab = tab);
                Ok(())
            }),
        );
        let face = (facts.faces > 1).then(|| {
            let (count, me) = (facts.faces, Rc::clone(self));
            let all = (0..count).map(|face| (face, say!("Face {n} of {total}", n = face + 1, total = count)));
            ui::choices(say!("Collection face"), &self.now.borrow().face, all)
                .id("face")
                .on_change(does!([me] |face: usize| { me.turns_to(face).await }))
        });
        let open = match open {
            Tab::Specimen => self.specimen(&font),
            Tab::Glyphs => self.glyphs(&font),
            Tab::Details => details(facts),
            Tab::Css => self.css(facts, look),
        };
        ui::page(&facts.family, vec![tabs, ui::plain(&about), face.into(), open.into()])
    }

    /// A text in the font, and how it is set.
    fn specimen(self: &Rc<Self>, font: &Font) -> Vec<page::Block> {
        let now = self.now.borrow();
        let (kept, me) = (&now.kept, Rc::clone(self));
        let specimen = draw::Specimen {
            text: now.text.clone(),
            size: kept.size,
            tracking: kept.tracking,
            is_waterfall: kept.is_waterfall,
            has_guides: kept.has_guides,
            is_dark: !kept.is_light,
        };
        let drawn = Picture::of_bytes(draw::specimen(font, &specimen).into_bytes());
        let presets = Preset::ALL.iter().filter(|preset| preset.is_for(&font.facts));
        let presets = presets.map(|preset| (*preset, preset.label()));
        let preset = ui::choices(say!("Preset"), &now.preset, presets)
            .id("preset")
            .on_change(does!([me] |preset: Preset| {
                me.sets(|now| {
                    now.preset = preset;
                    preset.text().clone_into(&mut now.text);
                    now.kept.sample = Some(Sample::Preset(preset));
                });
                Ok(())
            }));
        let size = (!kept.is_waterfall).then(|| {
            ui::slider(say!("Size"), kept.size)
                .id("font-size")
                .min(18.0)
                .max(88.0)
                .step(2.0)
                .more("unit", "px")
                .on_number(does!([me] |size: f64| {
                    me.sets(|now| now.kept.size = size);
                    Ok(())
                }))
        });
        let waterfall = ui::switch(say!("Waterfall"), kept.is_waterfall)
            .id("waterfall")
            .on_switch(does!([me] |is_on: bool| {
                me.sets(|now| now.kept.is_waterfall = is_on);
                Ok(())
            }));
        let guides = (!kept.is_waterfall).then(|| {
            ui::switch(say!("Metric guides"), kept.has_guides)
                .id("guides")
                .on_switch(does!([me] |is_on: bool| {
                    me.sets(|now| now.kept.has_guides = is_on);
                    Ok(())
                }))
        });
        let paper = ui::switch(say!("Light paper"), kept.is_light)
            .id("light-paper")
            .on_switch(does!([me] |is_on: bool| {
                me.sets(|now| now.kept.is_light = is_on);
                Ok(())
            }));
        let tracking = (!kept.is_waterfall).then(|| {
            ui::slider(say!("Tracking"), kept.tracking)
                .id("tracking")
                .min(-40.0)
                .max(160.0)
                .step(10.0)
                .on_number(does!([me] |tracking: f64| {
                    me.sets(|now| now.kept.tracking = tracking);
                    Ok(())
                }))
        });
        vec![
            ui::picture(drawn, &font.facts.full_name).into(),
            ui::input(say!("Sample text"), &now.text)
                .id("sample-text")
                .more("placeholder", say!("Type anything to preview in this font…"))
                .on_text(does!([me] |text: String| {
                    me.sets(|now| {
                        now.text.clone_from(&text);
                        now.kept.sample = Some(Sample::Own(text));
                    });
                    Ok(())
                }))
                .into(),
            ui::columns(vec![vec![preset.into()], vec![size.into()]]),
            ui::columns(vec![vec![waterfall.into()], vec![guides.into()], vec![paper.into()]]),
            tracking.into(),
        ]
    }

    /// The glyphs of the font, some at a time.
    fn glyphs(self: &Rc<Self>, font: &Font) -> Vec<page::Block> {
        let now = self.now.borrow();
        let me = Rc::clone(self);
        let found = match trimmed(&now.query) {
            "" => now.block.of(font),
            query => meant_by(query, font),
        };
        let pages = found.len().div_ceil(ON_PAGE).max(1);
        let page = now.page.min(pages - 1);
        let here: Vec<u32> = found.iter().skip(page * ON_PAGE).take(ON_PAGE).copied().collect();
        let block = ui::choices(
            say!("Block"),
            &now.block,
            Block::ALL.iter().map(|block| (*block, block.label())),
        );
        let block = block.id("glyph-block").on_change(does!([me] |block: Block| {
            me.sets(|now| {
                (now.block, now.page) = (block, 0);
                now.kept.block = Some(block);
            });
            Ok(())
        }));
        let query = ui::input(say!("Find character or U+hex"), &now.query)
            .id("glyph-query")
            .more("placeholder", "A, €, U+2192")
            .on_text(does!([me] |query: String| {
                me.sets(|now| (now.query, now.page) = (query, 0));
                Ok(())
            }));
        let turns = |label: String, icon: &str, to: usize, is_off: bool| {
            let me = Rc::clone(self);
            let turns = does!(
                [me] || {
                    me.sets(|now| now.page = to);
                    Ok(())
                }
            );
            ui::button(label, turns).icon(icon).off(is_off)
        };
        let turns = (found.len() > ON_PAGE).then(|| {
            vec![
                turns(say!("Previous"), "arrow-left", page.saturating_sub(1), page == 0).into(),
                turns(
                    say!("Next"),
                    "arrow-right",
                    (page + 1).min(pages - 1),
                    page + 1 >= pages,
                )
                .into(),
            ]
        });
        let count = (!found.is_empty()).then(|| {
            let (page, all) = (page + 1, found.len());
            ui::plain(&say!(
                "Page {page} of {total} ({n} glyphs)",
                page = page,
                total = pages,
                n = all
            ))
        });
        vec![
            ui::columns(vec![vec![block.into()], vec![query.into()]]),
            facts_of_one(font, trimmed(&now.query)).map(ui::facts).into(),
            if here.is_empty() {
                ui::note_in(say!("No mapped glyphs in this block."), "info")
            } else {
                let sheet = draw::glyphs(font, &here, !now.kept.is_light).into_bytes();
                ui::picture(Picture::of_bytes(sheet), say!("Glyph map")).into()
            },
            turns.into(),
            count.into(),
        ]
    }

    /// The CSS for a web page, and what is to be said of the font there.
    fn css(&self, facts: &Facts, look: &Stay) -> Vec<page::Block> {
        let css = css_of([(&self.item, facts)], "./");
        let (code, look) = (ui::code(&css, "css"), look.clone());
        vec![
            for_web(self.item.size, facts.format),
            code,
            ui::button(
                say!("Copy @font-face"),
                does!(
                    [css, look] || {
                        look.copy(&css).await?;
                        look.notify(&say!("Copied @font-face CSS"));
                        Ok(())
                    }
                ),
            )
            .icon("copy")
            .main()
            .into(),
        ]
    }
}

/// The number of the character that is written as "U+2192", "0x2192" or "2192".
fn number_of(query: &str) -> Option<u32> {
    let begins = query
        .get(..2)
        .filter(|begins| matches!(*begins, "U+" | "u+" | "0x" | "0X"));
    let digits = begins.and_then(|begins| query.strip_prefix(begins)).unwrap_or(query);
    let is_number = (4..=6).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    if is_number {
        u32::from_str_radix(digits, 16).ok()
    } else {
        None
    }
}

/// The characters that somebody means by `query`, of those that the font has: one by its number, or each that they wrote.
fn meant_by(query: &str, font: &Font) -> Vec<u32> {
    let has = |character: &u32| font.glyph(*character) > 0;
    if let Some(number) = number_of(query) {
        return Some(number).filter(has).into_iter().collect();
    }
    let mut seen = HashSet::new();
    let characters = query.chars().map(u32::from);
    characters
        .filter(|character| has(character) && seen.insert(*character))
        .collect()
}

/// What there is to say of the one character that `query` means, if the font has it.
fn facts_of_one(font: &Font, query: &str) -> Option<Vec<(String, Cell)>> {
    let mut letters = query.chars();
    let alone = letters.next().filter(|_| letters.next().is_none());
    let character = number_of(query).or_else(|| alone.map(u32::from))?;
    let glyph = Some(font.glyph(character)).filter(|glyph| *glyph > 0)?;
    let bounds = font.outline(glyph).map(|outline| {
        let side = |side: f64| js::text(js::round(side));
        let bounds = outline.bounds;
        let (left, low, right, high) = (
            side(bounds.left),
            side(bounds.low),
            side(bounds.right),
            side(bounds.high),
        );
        format!("{left}, {low} → {right}, {high}")
    });
    Some(vec![
        (say!("Unicode"), Cell::code(format!("U+{character:04X}"))),
        (say!("Glyph ID"), glyph.into()),
        (say!("Advance width"), font.width(glyph).into()),
        (say!("Bounding box"), bounds.into()),
    ])
}

/// What the font says of itself.
fn details(facts: &Facts) -> Vec<page::Block> {
    let metrics = facts.metrics;
    let known = |text: &str| Some(text).filter(|text| !text.is_empty()).map(Cell::from);
    let saved = (facts.unpacked > facts.size)
        .then(|| format!("{}%", js::text(js::round((1.0 - facts.size / facts.unpacked) * 100.0))));
    let outlines = if facts.outlines == Outlines::Cff {
        "CFF PostScript"
    } else {
        "TrueType"
    };
    let license = Cell::chip(facts.license.name()).tone(match facts.license {
        license if license.is_open() => "good",
        License::Commercial => "warn",
        _ => "info",
    });
    let height = |name: &str, height: Option<f64>| {
        height.map_or_else(String::new, |height| format!("{name} {}", js::text(height)))
    };
    let heights = format::facts([
        height("UPM", Some(metrics.units)),
        height("Asc", Some(metrics.ascender)),
        height("Desc", Some(metrics.descender)),
        height("x-h", metrics.x_height),
        height("Cap", metrics.cap_height),
    ]);
    let head = |text: String| ui::text(format!("**{}**", ui::put(&text)));
    let axes = facts.is_variable().then(|| {
        let axes = ui::table(facts.axes.clone())
            .id("axes-table")
            .column_of("code", say!("Tag"), |axis| axis.tag.clone())
            .column(say!("Axis"), |axis| axis.name.clone())
            .column(say!("Range"), |axis| {
                format!("{} – {}", js::text(axis.least), js::text(axis.most))
            })
            .column_of("number", say!("Default"), |axis| axis.usual);
        vec![head(say!("Variable axes")), axes.into()]
    });
    let scripts = (!facts.scripts.is_empty()).then(|| {
        let scripts = facts
            .scripts
            .iter()
            .map(|(script, share)| (script.name().to_owned(), (*share).into()));
        vec![head(say!("Script coverage")), ui::bars(scripts.collect(), Some(100.0))]
    });
    let features = (!facts.features.is_empty()).then(|| {
        let features = ui::table(facts.features.clone())
            .id("features-table")
            .column_of("code", say!("Tag"), String::clone)
            .column(say!("Feature"), |tag| feature_name(tag).to_owned());
        vec![head(say!("OpenType features")), features.into()]
    });
    vec![
        ui::facts(vec![
            (say!("Family"), (&facts.family).into()),
            (
                say!("Style"),
                format!("{} ({} {})", facts.style, facts.weight, weight_name(facts.weight)).into(),
            ),
            (say!("Category"), facts.class.name().into()),
            (say!("Format"), format!("{} ({outlines})", facts.format.name()).into()),
            (say!("File size"), Cell::size(facts.size)),
            (say!("Compression saved"), saved.into()),
            (say!("Glyphs"), facts.glyphs.into()),
            (say!("License"), license),
            (say!("Foundry"), known(&facts.foundry).into()),
            (say!("Designer"), known(&facts.designer).into()),
            (say!("Version"), known(&facts.version).into()),
            (
                say!("PostScript name"),
                known(&facts.id).map(|_| Cell::code(&facts.id)).into(),
            ),
            (say!("Design metrics"), heights.into()),
        ]),
        axes.into(),
        scripts.into(),
        features.into(),
        (!facts.copyright.is_empty())
            .then(|| ui::plain(&facts.copyright))
            .into(),
    ]
}

/// Whether a font is ready for a web page.
fn for_web(size: f64, kind: Format) -> page::Block {
    let written = format::size(size);
    if kind == Format::Woff2 && size <= SMALL {
        return ui::note_in(
            say!("Ready for the web: compact WOFF2 ({size}).", size = written),
            "good",
        );
    }
    if size > LARGE {
        let large = say!(
            "Large for web use ({size}). Consider converting to WOFF2 or subsetting unused characters.",
            size = written
        );
        return ui::note_in(large, "warn");
    }
    let other = say!(
        "Format is {format} ({size}). WOFF2 is recommended for production websites.",
        format = kind.name(),
        size = written
    );
    ui::note_in(other, "info")
}

/// What a feature does that programs call so.
fn feature_name(tag: &str) -> &str {
    match tag {
        "aalt" => "All Alternates",
        "calt" => "Contextual Alternates",
        "case" => "Case-Sensitive Forms",
        "c2sc" => "Caps to Small Caps",
        "dlig" => "Discretionary Ligatures",
        "frac" => "Fractions",
        "hist" => "Historical Forms",
        "hlig" => "Historical Ligatures",
        "kern" => "Kerning",
        "liga" => "Standard Ligatures",
        "lnum" => "Lining Figures",
        "locl" => "Localized Forms",
        "mark" => "Mark Positioning",
        "mkmk" => "Mark-to-Mark Positioning",
        "onum" => "Oldstyle Figures",
        "ordn" => "Ordinals",
        "pnum" => "Proportional Figures",
        "rlig" => "Required Ligatures",
        "salt" => "Stylistic Alternates",
        "sinf" => "Scientific Inferiors",
        "smcp" => "Small Caps",
        "subs" => "Subscript",
        "sups" => "Superscript",
        "swsh" => "Swash",
        "titl" => "Titling",
        "tnum" => "Tabular Figures",
        "zero" => "Slashed Zero",
        other => other,
    }
}
