//! What there is to say against many fonts, with the CSS for a web page, and the folders that they are sorted into.

use super::gather;
use crate::font::sort::{self, Finding, Known, Layout, Move, css_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, Pick, Stands, View, ui};
use glint_plugin::plan::plan;
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// The most fonts that a command is for.
const MOST: usize = 500;

/// What the fonts say of themselves that a command is for, and how many files have none.
async fn known(call: &Stay) -> Done<(Vec<Known>, usize)> {
    let items = gather::items_in(call, &call.items, MOST).await?;
    let items = gather::some(items, || say!("No readable font files were found here"))?;
    let (fonts, failed) = gather::known(call, items).await?;
    let fonts = gather::some(fonts, || say!("None of these font files could be read"))?;
    Ok((fonts, failed))
}

/// What there is to say against fonts.
struct Audit {
    call: Stay,
    fonts: Vec<Known>,
    failed: usize,
    findings: Vec<Finding>,
    /// Which of its parts is open: what was found, the CSS, or all fonts.
    open: RefCell<usize>,
    /// Where the files are on the web page.
    begins: RefCell<String>,
}

/// Looks through the fonts that the person chose, or those in a folder.
pub async fn audit(call: Stay) -> Done<Option<View>> {
    let (fonts, failed) = known(&call).await?;
    let audit = Rc::new(Audit {
        findings: sort::findings(&fonts),
        fonts,
        failed,
        open: RefCell::new(0),
        begins: RefCell::new("./fonts/".into()),
        call,
    });
    Ok(ui::view(move || audit.page()))
}

impl Audit {
    fn css(&self) -> String {
        css_of(
            self.fonts.iter().map(|font| (&font.item, &font.facts)),
            &self.begins.borrow(),
        )
    }

    /// Writes the CSS into the folder that was chosen, or beside the first font.
    async fn saves(&self) -> Done {
        let first = self.call.item()?;
        let place = if first.is_folder {
            first.inside("fonts.css")
        } else {
            first.beside("fonts.css")?
        };
        let written = place.write(self.css().as_bytes(), false).await?;
        self.call.notify(&say!("Saved {name}", name = &written.name));
        self.call.reveal(&written.path).await
    }

    async fn copies(&self) -> Done {
        self.call.copy(&self.css()).await?;
        self.call.notify(&say!("Copied @font-face CSS"));
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (fonts, me, open) = (&self.fonts, Rc::clone(self), *self.open.borrow());
        let families: HashSet<String> = fonts.iter().map(|font| font.facts.family.to_lowercase()).collect();
        let count = |of: fn(&Known) -> bool| Cell::from(fonts.iter().filter(|font| of(font)).count());
        let size = fonts.iter().map(|font| font.item.size).sum();
        let icon = |icon: &str| Some(icon.to_owned());
        let tabs = vec![
            (say!("Audit ({n})", n = self.findings.len()), icon("shield-alert")),
            ("@font-face CSS".to_owned(), icon("code")),
            (say!("All fonts"), icon("list")),
        ];
        let open_part = match open {
            0 => self.found(),
            1 => self.for_web(),
            _ => self.all(),
        };
        ui::page(
            say!("Font Audit ({n} fonts)", n = fonts.len()),
            vec![
                ui::tabs(
                    open,
                    tabs,
                    does!([me] |tab: usize| {
                        *me.open.borrow_mut() = tab;
                        Ok(())
                    }),
                ),
                ui::columns(vec![
                    vec![ui::facts(vec![
                        (say!("Fonts"), fonts.len().into()),
                        (say!("Families"), families.len().into()),
                    ])],
                    vec![ui::facts(vec![
                        (say!("Variable"), count(|font| font.facts.is_variable())),
                        (say!("Open license"), count(|font| font.facts.license.is_open())),
                    ])],
                    vec![ui::facts(vec![
                        (say!("Total size"), Cell::size(size)),
                        (say!("Unreadable"), (self.failed > 0).then_some(self.failed).into()),
                    ])],
                ]),
                open_part,
                ui::button(say!("Copy CSS"), does!([me] || { me.copies().await }))
                    .icon("copy")
                    .into(),
                ui::button(say!("Save fonts.css"), does!([me] || { me.saves().await }))
                    .main()
                    .icon("save")
                    .into(),
            ],
        )
    }

    fn found(&self) -> Block {
        if self.findings.is_empty() {
            return ui::note_in(say!("No web, licensing, or duplicate issues found."), "good");
        }
        ui::table(self.findings.clone())
            .id("audit-table")
            .stands(|one| Some(Stands::of(&one.item)))
            .column(say!("Font"), |one| Cell::from(&one.item))
            .column(say!("Finding"), |one| Cell::chip(&one.issue).tone(one.tone))
            .column(say!("Recommendation"), |one| one.advice.clone())
            .into()
    }

    fn for_web(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let begins = ui::input(say!("URL prefix"), &*self.begins.borrow())
            .id("css-prefix")
            .more("code", true)
            .on_text(does!([me] |begins: String| {
                *me.begins.borrow_mut() = begins;
                Ok(())
            }));
        vec![begins.into(), ui::code(&self.css(), "css")].into()
    }

    fn all(&self) -> Block {
        ui::table(self.fonts.clone())
            .id("inventory-table")
            .stands(|one| Some(Stands::of(&one.item)))
            .column(say!("Font"), |one| Cell::from(&one.item))
            .column(say!("Family"), |one| one.facts.family.clone())
            .column(say!("Style"), |one| one.facts.style.clone())
            .column_of("number", say!("Weight"), |one| u32::from(one.facts.weight))
            .column(say!("Format"), |one| one.facts.format.name())
            .column(say!("License"), |one| one.facts.license.name())
            .column_of("size", say!("Size"), |one| one.item.size)
            .into()
    }
}

/// Where fonts are to go.
struct Sorting {
    call: Stay,
    fonts: Vec<Known>,
    /// The folder that all of them go into.
    base: String,
    layout: RefCell<Layout>,
    is_renamed: RefCell<bool>,
    /// The paths of those that stay where they are, as the person wants it.
    left: RefCell<HashSet<String>>,
}

/// Sorts the fonts that the person chose, or those in a folder.
pub async fn fonts(call: Stay) -> Done<Option<View>> {
    let (fonts, _) = known(&call).await?;
    let first = call.item()?;
    let sorting = Rc::new(Sorting {
        base: base_of(&first).to_owned(),
        fonts,
        layout: RefCell::new(Layout::Family),
        is_renamed: RefCell::new(false),
        left: RefCell::default(),
        call,
    });
    Ok(ui::view(move || sorting.page()))
}

/// The folder that fonts are sorted in: the one that was chosen, or the one that the first font is in.
fn base_of(first: &Item) -> &str {
    if first.is_folder { &first.path } else { first.parent() }
}

impl Sorting {
    fn moves(&self) -> Vec<Move> {
        sort::moves(
            &self.fonts,
            &self.base,
            *self.layout.borrow(),
            *self.is_renamed.borrow(),
        )
    }

    /// Those that the person hasn't taken out.
    fn meant(&self, moves: Vec<Move>) -> Vec<Move> {
        let left = self.left.borrow();
        moves.into_iter().filter(|one| !left.contains(&one.item.path)).collect()
    }

    /// Has Glint ask the person for all that is to be done, and do it.
    async fn does(&self) -> Done {
        let moves = self.meant(self.moves());
        let steps = sort::steps_of(&moves, &self.base);
        if steps.is_empty() {
            return Ok(());
        }
        let count = moves.len();
        if plan(&say!("Organize {n} fonts", n = count), &steps).await?.is_empty() {
            return Ok(());
        }
        let done = say!("Organized {n} fonts (press Ctrl+Z in Glint to undo)", n = count);
        self.call.notify(&done);
        self.call.close();
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (moves, me) = (self.moves(), Rc::clone(self));
        let count = self.meant(moves.clone()).len();
        let layouts = [
            (Layout::Family, say!("Family (Inter\\)")),
            (Layout::Foundry, say!("Foundry & Family (Google\\Inter\\)")),
            (Layout::License, say!("License & Family (SIL OFL\\Inter\\)")),
            (Layout::Class, say!("Category & Family (Monospace\\JetBrains Mono\\)")),
        ];
        let layout = ui::choices(say!("Folder layout"), &*self.layout.borrow(), layouts)
            .id("org-layout")
            .on_change(does!([me] |layout: Layout| {
                *me.layout.borrow_mut() = layout;
                me.left.borrow_mut().clear();
                Ok(())
            }));
        let rename = ui::switch(say!("Rename cleanly (Family Style.ext)"), *self.is_renamed.borrow())
            .id("org-rename")
            .on_switch(does!([me] |is_on: bool| {
                *me.is_renamed.borrow_mut() = is_on;
                me.left.borrow_mut().clear();
                Ok(())
            }));
        ui::page(
            say!("Organize fonts"),
            vec![
                ui::columns(vec![vec![layout.into()], vec![rename.into()]]),
                if moves.is_empty() {
                    ui::note_in(say!("All fonts are already organized this way."), "good")
                } else {
                    self.table(moves)
                },
                ui::button(
                    say!("Apply {n} changes…", n = count),
                    does!([me] || { me.does().await }),
                )
                .main()
                .icon("check-check")
                .off(count == 0)
                .into(),
            ],
        )
    }

    fn table(self: &Rc<Self>, moves: Vec<Move>) -> Block {
        let (left, me) = (self.left.borrow(), Rc::clone(self));
        ui::table(moves)
            .id("org-table")
            .column(say!("Font"), |one| Cell::from(&one.item))
            .column(say!("Becomes"), |one| {
                Cell::file(if one.folder.is_empty() {
                    one.name.clone()
                } else {
                    format!("{}\\{}", one.folder, one.name)
                })
            })
            .column(say!("Details"), |one| one.what.clone())
            .group(|one| {
                if one.folder.is_empty() {
                    say!("Rename in place")
                } else {
                    one.folder.clone()
                }
            })
            .stands(|one| Some(Stands::of(&one.item)))
            .pick(Pick::Many)
            .picked(|one| !left.contains(&one.item.path))
            .on_change(does!([me] |picked: Vec<Move>| {
                let kept: HashSet<&str> = picked.iter().map(|one| one.item.path.as_str()).collect();
                let moves = me.moves().into_iter().map(|one| one.item.path);
                *me.left.borrow_mut() = moves.filter(|path| !kept.contains(path.as_str())).collect();
                Ok(())
            }))
            .into()
    }
}
