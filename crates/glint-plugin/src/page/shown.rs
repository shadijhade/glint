//! A page as it was shown once: what Glint draws of it, and what Glint can call there.

use super::{
    Block, Button, Cell, Does, Drawn, Draws, Dropped, Entry, Field, Leaf, List, MOST_BARS, MOST_BESIDE, MOST_BLOCKS,
    MOST_CHOICES, MOST_COLUMNS, MOST_ENTRIES, MOST_FIELDS, MOST_HANDLES, MOST_ON_WHEEL, MOST_ROWS, MOST_TABS,
    MOST_TEXT, Pick, Pictured, Pressed, Tabs, View, Wheeled, With,
};
use crate::fault::{Done, Fault};
use crate::js;
use crate::page::cell::writes;
use crate::picture::Seen;
use crate::talk::{Going, whole};
use crate::wire::written_with;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// What Glint presses when the person has filled in or ticked something: then all fields and lists are looked at.
const CHANGE: &str = "change";

/// How a list's things are drawn: by which key, each of them, and the path of the first file in each.
type DrawnList = (&'static str, Rows, Vec<Option<String>>);

/// A block as Glint reads it, as JSON.
type Written = Vec<u8>;

/// Tiles, or the rows of a table, as JSON with a comma between them: a page can have thousands, and is drawn for each thing
/// that the person does there.
#[derive(Default)]
struct Rows {
    text: Vec<u8>,
    /// Where each of them ends.
    ends: Vec<usize>,
}

impl Rows {
    fn add(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        if !self.ends.is_empty() {
            self.text.push(b',');
        }
        write(&mut self.text);
        self.ends.push(self.text.len());
    }

    fn each(&self) -> impl Iterator<Item = &[u8]> {
        let mut begin = 0;
        self.ends.iter().map(move |end| {
            let row = self.text.get(begin..*end).unwrap_or_default();
            begin = end + 1;
            row
        })
    }

    /// All of them as one list.
    fn written(&self) -> Written {
        listed(&[&self.text])
    }
}

/// What a page says of a field.
pub struct Said {
    /// What is in it, as Glint tells it.
    pub says: Json,
    /// What is called for a change of it.
    pub change: Option<With<Json>>,
}

/// What a page says of its tiles or its table.
pub struct Listed {
    /// How each tile or row is written: those that look the same have the same. It is only there where somebody has to hear
    /// of other ticks.
    looks: Rows,
    /// Which of them the page says are ticked.
    pub says: Option<Vec<usize>>,
    /// Whether only one can be.
    pub is_one: bool,
    /// What is called when others are ticked.
    pub change: Option<With<Vec<usize>>>,
}

/// A page as it was shown once: what Glint draws of it, and what Glint can call there.
pub struct Shown {
    /// What Glint reads, as JSON. `None` once something newer is shown.
    pub text: Option<Vec<u8>>,
    /// The bytes of its pictures. In `text` each has its part of them.
    pub pictures: Vec<u8>,
    /// What its buttons, tiles and pictures call, by the names that Glint has for that.
    pub functions: HashMap<String, Does>,
    /// Its fields, by their ids.
    pub fields: BTreeMap<String, Said>,
    /// Its tiles, by their ids.
    pub lists: BTreeMap<String, Listed>,
    /// The ids of its blocks and the names of its functions.
    names: HashSet<String>,
    text_length: usize,
    count: usize,
    is_beside: bool,
    is_moving: bool,
}

impl Shown {
    /// What `view` makes, as it is shown now. `is_moving` says whether the person is moving what is in a picture.
    ///
    /// # Errors
    ///
    /// When there is more on it than a page can have, or two things with one id.
    pub fn of(view: &View, is_moving: bool) -> Done<Self> {
        let mut shown = Self {
            text: None,
            pictures: Vec::new(),
            functions: HashMap::new(),
            fields: BTreeMap::new(),
            lists: BTreeMap::new(),
            names: HashSet::new(),
            text_length: 0,
            count: 0,
            is_beside: false,
            is_moving,
        };
        let Leaf { title, blocks } = view();
        let blocks = shown.blocks(blocks)?;
        let mut page = Map::new();
        put(&mut page, "title", title);
        shown.text = Some(written_with(&page, &[("blocks", &listed(&blocks))]));
        Ok(shown)
    }

    /// Something newer is shown now. What the person did before they saw that is still to be told.
    pub fn ages(&mut self) {
        self.text = None;
        self.pictures = Vec::new();
    }

    /// Whether nobody can tell it from `other`.
    #[must_use]
    pub fn is_like(&self, other: &Self) -> bool {
        self.text.is_some() && self.text == other.text && self.pictures == other.pictures
    }

    /// The rows of the list `id` that have these `numbers`, as a text. It is the same for as long as they look the
    /// same.
    #[must_use]
    pub fn looks_of(&self, id: &str, numbers: Option<&[usize]>) -> Vec<u8> {
        let (Some(list), Some(numbers)) = (self.lists.get(id), numbers) else {
            return Vec::new();
        };
        if numbers.is_empty() {
            return Vec::new();
        }
        let mut is_meant = vec![false; list.looks.ends.len()];
        for number in numbers {
            if let Some(is_meant) = is_meant.get_mut(*number) {
                *is_meant = true;
            }
        }
        // Those that look the same are told apart by their order.
        let mut alike: HashMap<&[u8], usize> = HashMap::with_capacity(is_meant.len());
        let mut looks: Vec<(&[u8], usize)> = Vec::with_capacity(numbers.len());
        for (look, is_meant) in list.looks.each().zip(is_meant) {
            let before = alike.entry(look).or_default();
            if is_meant {
                looks.push((look, *before));
            }
            *before += 1;
        }
        looks.sort_unstable();
        let mut text = Vec::with_capacity(list.looks.text.len());
        for (look, before) in looks {
            text.extend_from_slice(look);
            text.push(b' ');
            writes(&mut text, &before.into());
            text.push(b'\n');
        }
        text
    }

    /// The blocks in `list`. There can be lists in it too, and nothing for what isn't there just now.
    fn blocks(&mut self, list: Vec<Block>) -> Done<Vec<Written>> {
        let mut flat = Vec::new();
        flatten(list, &mut flat);
        let mut blocks: Vec<Written> = Vec::new();
        // Fields one after another are one form, and buttons one line.
        let mut gathers: Option<Gathers> = None;
        for block in flat {
            let kind = match &block {
                Block::Field(_) => "form",
                Block::Button(_) => "buttons",
                _ => "",
            };
            blocks.extend(gathers.take_if(|gathers| gathers.kind != kind).map(Gathers::written));
            if gathers.is_none() && !kind.is_empty() {
                let id = self.name(kind, None)?;
                let each = Vec::new();
                gathers = Some(Gathers { kind, id, each });
            }
            let one = match block {
                Block::Field(field) => self.field(field)?,
                Block::Button(button) => self.button(button)?,
                other => {
                    blocks.extend(self.block(other)?);
                    continue;
                }
            };
            if let Some(gathers) = &mut gathers {
                gathers.each.push(one);
                if kind == "form" {
                    check_count(gathers.each.len(), MOST_FIELDS, "fields one after another")?;
                }
            }
        }
        blocks.extend(gathers.map(Gathers::written));
        self.count += blocks.len();
        check_count(self.count, MOST_BLOCKS, "blocks on a page")?;
        Ok(blocks)
    }

    /// The `block` as Glint reads it, unless there is nothing in it.
    fn block(&mut self, block: Block) -> Done<Option<Written>> {
        let written = match block {
            Block::Nothing | Block::Many(_) | Block::Field(_) | Block::Button(_) => return Ok(None),
            Block::Text(text) => {
                self.text_length += text.len();
                check_count(self.text_length, MOST_TEXT, "bytes of text on a page")?;
                json!({ "id": self.name("text", None)?, "text": text })
            }
            Block::Note { note, tone } => {
                let mut written = Map::new();
                written.insert("note".into(), json!(note));
                put(&mut written, "tone", tone);
                written.insert("id".into(), json!(self.name("note", None)?));
                Json::Object(written)
            }
            Block::Facts(facts) => return Ok(self.facts(facts)?.map(text_of)),
            Block::Bars(bars, most) => self.bars(bars, most)?,
            Block::List(list) => {
                let kind = match list.draws {
                    Draws::Tiles(_) => "tiles",
                    Draws::Table { .. } => "table",
                };
                let id = self.name(kind, list.id.clone())?;
                let list = self.list(*list, &id)?;
                let id = Map::from_iter([("id".to_owned(), json!(id))]);
                return Ok(Some(written_with(&id, &[(kind, &list)])));
            }
            Block::Picture(picture) => {
                let id = self.name("picture", picture.id.clone())?;
                let picture = self.pictured(picture, &id)?;
                json!({ "id": id, "picture": picture })
            }
            Block::Compare { before, after, alt } => {
                let id = self.name("compare", None)?;
                let both = [self.picture(&before), self.picture(&after)];
                json!({ "id": id, "compare": both, "alt": alt })
            }
            Block::Columns(columns) => {
                check_count(columns.len(), MOST_BESIDE, "columns side by side")?;
                if self.is_beside {
                    return Err(Fault::broken("Columns can't be in others"));
                }
                let id = self.name("columns", None)?;
                self.is_beside = true;
                let mut written = Vec::new();
                for column in columns {
                    let blocks = self.blocks(column)?;
                    if !blocks.is_empty() {
                        written.push(listed(&blocks));
                    }
                }
                self.is_beside = false;
                if written.is_empty() {
                    return Ok(None);
                }
                let id = Map::from_iter([("id".to_owned(), json!(id))]);
                return Ok(Some(written_with(&id, &[("columns", &listed(&written))])));
            }
            Block::Tabs(tabs) => {
                let id = self.name("tabs", None)?;
                let tabs = self.tabbed(tabs, &id)?;
                json!({ "id": id, "tabs": tabs })
            }
            Block::Dropped(dropped) => {
                let id = self.name("dropped", None)?;
                let Dropped { label, types, press } = dropped;
                let mut written = Map::new();
                written.insert("label".into(), json!(label));
                put(&mut written, "types", types);
                let press = self.function(id.clone(), move |pressed: Pressed| press(pressed.items));
                written.insert("press".into(), json!(press));
                json!({ "id": id, "dropped": written })
            }
            Block::Wheel(wheel) => {
                let id = self.name("surface", wheel.id.clone())?;
                let wheel = self.wheeled(wheel, &id)?;
                json!({ "id": id, "surface": wheel })
            }
            Block::Changed(changed) => {
                let id = self.name("changed", None)?;
                let changed = self.function(id.clone(), move |_| changed());
                json!({ "id": id, "changed": changed })
            }
            Block::Other(mut block) => {
                let Some(written) = block.as_object_mut() else {
                    return Err(Fault::broken(format!("This is no block of a page: {block}")));
                };
                let own = written.get("id").and_then(Json::as_str).map(str::to_owned);
                let kind = written.keys().find(|key| *key != "id").cloned().unwrap_or_default();
                let id = self.name(&kind, own)?;
                written.insert("id".into(), json!(id));
                block
            }
        };
        Ok(Some(text_of(written)))
    }

    /// What there is to say of something, unless nothing of it is known.
    fn facts(&mut self, facts: Vec<(String, Cell)>) -> Done<Option<Json>> {
        let id = self.name("facts", None)?;
        let facts = facts.into_iter().filter(|(_, cell)| !cell.is_empty());
        let facts: Vec<Json> = facts.map(|(name, cell)| json!([name, cell.written()])).collect();
        check_count(facts.len(), MOST_ROWS, "facts")?;
        Ok((!facts.is_empty()).then(|| json!({ "id": id, "facts": facts })))
    }

    fn bars(&mut self, bars: Vec<(String, Cell)>, most: Option<f64>) -> Done<Json> {
        let id = self.name("bars", None)?;
        check_count(bars.len(), MOST_BARS, "bars")?;
        let longest = most.unwrap_or_else(|| bars.iter().map(|(_, cell)| cell.amount()).fold(0.0, f64::max));
        let bars = bars.into_iter().map(|(name, cell)| {
            let long = if longest == 0.0 { 0.0 } else { cell.amount() / longest };
            json!([name, cell.written(), js::num(long)])
        });
        Ok(json!({ "id": id, "bars": bars.collect::<Vec<Json>>() }))
    }

    /// What is drawn for each of a list's things, by the key that Glint has for it, and the path of the first file in each row
    /// of a table. What goes for all of them is put into `written`.
    fn drawn(&mut self, draws: Draws, written: &mut Map<String, Json>) -> Done<DrawnList> {
        let (heads, rows, groups) = match draws {
            Draws::Tiles(tiles) => {
                let mut each = Rows::default();
                for tile in tiles {
                    let mut one = Map::new();
                    put(&mut one, "picture", tile.picture.map(|picture| self.picture(&picture)));
                    put(&mut one, "title", tile.title);
                    put(&mut one, "detail", tile.detail);
                    each.add(|text| text.extend_from_slice(&text_of(Json::Object(one))));
                }
                return Ok(("each", each, Vec::new()));
            }
            Draws::Table { heads, rows, groups } => (heads, rows, groups),
        };
        check_count(heads.len(), MOST_COLUMNS, "columns of a table")?;
        let heads = heads.into_iter().map(|head| {
            let mut column = Map::new();
            column.insert("title".into(), json!(head.title));
            put(&mut column, "kind", head.kind);
            Json::Object(column)
        });
        written.insert("columns".into(), heads.collect());
        if let Some(groups) = groups {
            let groups = groups.into_iter().map(|(number, title)| json!([number, title]));
            written.insert("groups".into(), groups.collect());
        }
        let file_in = |row: &Vec<Cell>| row.iter().find_map(Cell::path).map(str::to_owned);
        let paths = rows.iter().map(file_in).collect();
        let mut each = Rows::default();
        for row in rows {
            each.add(|text| {
                text.push(b'[');
                for (number, cell) in row.iter().enumerate() {
                    if number > 0 {
                        text.push(b',');
                    }
                    cell.write(text);
                }
                text.push(b']');
            });
        }
        Ok(("rows", each, paths))
    }

    fn list(&mut self, list: List, id: &str) -> Done<Written> {
        let List {
            draws,
            more,
            pick,
            picked,
            change,
            open,
            menu,
            stands,
            order,
            total,
            ..
        } = list;
        let mut written = more;
        let (key, each, firsts) = self.drawn(draws, &mut written)?;
        put(
            &mut written,
            "pick",
            pick.map(|pick| if pick == Pick::One { "one" } else { "many" }),
        );
        put(&mut written, "picked", picked.clone());
        if change.is_some() {
            written.insert("change".into(), json!(CHANGE));
        }
        if let Some(open) = open {
            let open = self.function(format!("open {id}"), move |pressed: Pressed| match pressed.row {
                Some(row) => open(row),
                None => Box::pin(async { Ok(()) }),
            });
            written.insert("open".into(), json!(open));
        }
        // The files and folders that the rows stand for.
        let (mut items, mut stands_for_any) = (vec![b'['], false);
        for (number, one) in stands.into_iter().flatten().enumerate() {
            if number > 0 {
                items.push(b',');
            }
            // The first file in a row is what it stands for: that needn't be said twice.
            let first = firsts.get(number).and_then(Option::as_deref);
            match one.filter(|one| first != Some(one.path())) {
                Some(one) => {
                    one.write(&mut items)?;
                    stands_for_any = true;
                }
                None => items.extend_from_slice(b"null"),
            }
        }
        items.push(b']');
        let entries = self.menu(menu, id)?;
        if !entries.is_empty() {
            written.insert("menu".into(), Json::Array(entries));
        }
        if let Some(order) = order {
            let order = self.function(format!("order {id}"), move |pressed: Pressed| {
                order(pressed.order.unwrap_or_default())
            });
            written.insert("order".into(), json!(order));
        }
        put(&mut written, "total", total);
        let rows = each.written();
        let mut ready: Vec<(&str, &[u8])> = vec![(key, &rows)];
        if stands_for_any {
            ready.push(("items", &items));
        }
        let mut written = Json::Object(written);
        whole(&mut written);
        let list = written.as_object().map(|written| written_with(written, &ready));
        self.lists.insert(
            id.to_owned(),
            Listed {
                looks: if change.is_some() { each } else { Rows::default() },
                says: picked,
                is_one: pick == Some(Pick::One),
                change,
            },
        );
        Ok(list.unwrap_or_default())
    }

    /// The `menu` of the rows of the list `id`.
    fn menu(&mut self, menu: Vec<Entry>, id: &str) -> Done<Vec<Json>> {
        check_count(menu.len(), MOST_ENTRIES, "entries of a menu")?;
        let mut entries = Vec::new();
        for (number, entry) in menu.into_iter().enumerate() {
            let Entry {
                label,
                icon,
                is_danger,
                press,
                without,
            } = entry;
            let mut one = Map::new();
            one.insert("label".into(), json!(label));
            put(&mut one, "icon", icon);
            if is_danger {
                one.insert("danger".into(), json!(true));
            }
            let press = self.function(format!("menu {number} {id}"), move |pressed: Pressed| {
                match pressed.row {
                    Some(row) => press(row),
                    None => Box::pin(async { Ok(()) }),
                }
            });
            one.insert("press".into(), json!(press));
            if !without.is_empty() {
                one.insert("without".into(), json!(without));
            }
            entries.push(Json::Object(one));
        }
        Ok(entries)
    }

    fn tabbed(&mut self, tabs: Tabs, id: &str) -> Done<Json> {
        let Tabs { open, each, change } = tabs;
        check_count(each.len(), MOST_TABS, "tabs")?;
        if open >= each.len() {
            return Err(Fault::broken(format!(
                "No tab has the number {open}, which is to be open"
            )));
        }
        let written: Vec<Json> = each
            .into_iter()
            .map(|(label, icon)| {
                let mut tab = Map::new();
                tab.insert("label".into(), json!(label));
                put(&mut tab, "icon", icon);
                Json::Object(tab)
            })
            .collect();
        let chosen = self.function(format!("tab {id}"), move |pressed: Pressed| match pressed.row {
            Some(row) => change(row),
            None => Box::pin(async { Ok(()) }),
        });
        Ok(json!({ "open": open, "each": written, "change": chosen }))
    }

    fn wheeled(&mut self, wheel: Wheeled, id: &str) -> Done<Json> {
        let Wheeled {
            handles,
            turns,
            is_together,
            held,
            moved,
            relit,
            ..
        } = wheel;
        check_count(handles.len(), MOST_ON_WHEEL, "handles on a wheel")?;
        let mut written = Map::new();
        written.insert("kind".into(), json!("wheel"));
        let handles = handles.into_iter().map(|handle| {
            json!({
                "across": handle.across,
                "down": handle.down,
                "light": handle.light,
                "label": handle.label,
                "sets": handle.sets,
            })
        });
        written.insert("handles".into(), handles.collect());
        if !turns.is_empty() {
            written.insert("turns".into(), json!(turns));
        }
        if is_together {
            written.insert("together".into(), json!(true));
        }
        put(&mut written, "held", held);
        if let Some(moved) = moved {
            let moved = self.function(format!("move {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let handle = by.get("handle").and_then(Json::as_u64).unwrap_or(0);
                moved((
                    usize::try_from(handle).unwrap_or(0),
                    number_in(by, "across"),
                    number_in(by, "down"),
                ))
            });
            written.insert("move".into(), json!(moved));
        }
        if let Some(relit) = relit {
            let relit = self.function(format!("relight {id}"), move |pressed: Pressed| {
                relit(pressed.by.as_f64().unwrap_or(0.0))
            });
            written.insert("relight".into(), json!(relit));
        }
        Ok(Json::Object(written))
    }

    fn pictured(&mut self, pictured: Pictured, id: &str) -> Done<Json> {
        let Pictured {
            picture,
            alt,
            handles,
            drag,
            pan,
            zoom,
            moved,
            draw,
            ..
        } = pictured;
        check_count(handles.len(), MOST_HANDLES, "handles on a picture")?;
        let Json::Object(mut written) = self.picture(&picture(self.is_moving)) else {
            return Err(Fault::broken("A picture is written as an object"));
        };
        written.insert("alt".into(), json!(alt));
        if let Some(drag) = drag {
            let drag = self.function(format!("drag {id}"), move |pressed: Pressed| {
                drag((number_at(&pressed.by, 0), number_at(&pressed.by, 1)))
            });
            written.insert("drag".into(), json!(drag));
        }
        if let Some(pan) = pan {
            let pan = self.function(format!("pan {id}"), move |pressed: Pressed| {
                pan((number_at(&pressed.by, 0), number_at(&pressed.by, 1)))
            });
            written.insert("pan".into(), json!(pan));
        }
        if let Some(zoom) = zoom {
            let zoom = self.function(format!("zoom {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                zoom((number_in(by, "times"), number_in(by, "across"), number_in(by, "down")))
            });
            written.insert("zoom".into(), json!(zoom));
        }
        if !handles.is_empty() {
            let handles = handles.into_iter().map(|handle| {
                let mut one = Map::new();
                one.insert("across".into(), json!(handle.across));
                one.insert("down".into(), json!(handle.down));
                put(&mut one, "label", handle.label);
                put(&mut one, "color", handle.color);
                put(&mut one, "step", handle.step);
                Json::Object(one)
            });
            written.insert("handles".into(), handles.collect());
        }
        if let Some(moved) = moved {
            let moved = self.function(format!("move {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let handle = by.get("handle").and_then(Json::as_u64).unwrap_or(0);
                moved((
                    usize::try_from(handle).unwrap_or(0),
                    number_in(by, "across"),
                    number_in(by, "down"),
                ))
            });
            written.insert("move".into(), json!(moved));
        }
        if let Some(draw) = draw {
            let draw = self.function(format!("draw {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let line = by
                    .get("line")
                    .and_then(Json::as_array)
                    .map(|line| line.iter().map(|at| (number_at(at, 0), number_at(at, 1))).collect());
                draw(Drawn {
                    line: line.unwrap_or_default(),
                    begins: by.get("begins").and_then(Json::as_bool).unwrap_or(false),
                    ends: by.get("ends").and_then(Json::as_bool).unwrap_or(false),
                })
            });
            written.insert("draw".into(), json!(draw));
        }
        Ok(Json::Object(written))
    }

    fn field(&mut self, field: Field) -> Done<Json> {
        let Field {
            kind,
            id,
            label,
            value,
            of,
            change,
            wrong,
            more,
        } = field;
        let id = match id {
            Some(own) if self.fields.contains_key(&own) => {
                return Err(Fault::broken(format!("Two things on one page have the id \"{own}\"")));
            }
            Some(own) => own,
            None => free_name(&label, |name| self.fields.contains_key(name)),
        };
        if let Some(of) = &of {
            if of.is_empty() {
                return Err(Fault::broken(format!("There is nothing to choose from in \"{label}\"")));
            }
            check_count(of.len(), MOST_CHOICES, "choices")?;
        }
        let says = says_of(kind, &value, &more, of.as_deref())?;
        let mut written = more;
        written.insert("kind".into(), json!(kind));
        written.insert("id".into(), json!(id));
        written.insert("label".into(), json!(label));
        written.insert("value".into(), says.clone());
        if let Some(of) = of {
            let choices = of.into_iter().map(|(value, label)| {
                let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                json!({ "value": value, "label": label })
            });
            written.insert("of".into(), choices.collect());
        }
        put(&mut written, "wrong", wrong);
        if change.is_some() {
            written.insert("change".into(), json!(CHANGE));
        }
        self.fields.insert(id, Said { says, change });
        Ok(Json::Object(written))
    }

    fn button(&mut self, button: Button) -> Done<Json> {
        let Button { label, press, more } = button;
        let mut written = more;
        written.insert("label".into(), json!(label));
        if let Some(press) = press {
            let name = self.name("press", None)?;
            let press = self.function(name, move |pressed: Pressed| press(pressed.filled));
            written.insert("press".into(), json!(press));
        }
        Ok(Json::Object(written))
    }

    fn picture(&mut self, picture: &Seen) -> Json {
        let pictures = &mut self.pictures;
        picture.written(&mut |data| {
            pictures.extend_from_slice(data);
            (pictures.len() - data.len(), data.len())
        })
    }

    /// Has Glint `call` the function that has this `name`.
    fn function(&mut self, name: String, call: impl Fn(Pressed) -> Going<Done> + 'static) -> String {
        self.functions.insert(name.clone(), Rc::new(call));
        name
    }

    /// A name that nothing else on the page has: the `own` one that the page gave it, or else this `name`.
    fn name(&mut self, name: &str, own: Option<String>) -> Done<String> {
        let free = match own {
            Some(own) if self.names.contains(&own) => {
                return Err(Fault::broken(format!("Two things on one page have the id \"{own}\"")));
            }
            Some(own) => own,
            None => free_name(name, |name| self.names.contains(name)),
        };
        self.names.insert(free.clone());
        Ok(free)
    }
}

/// `list` without the lists in it, and without what is nothing.
fn flatten(list: Vec<Block>, flat: &mut Vec<Block>) {
    for block in list {
        match block {
            Block::Nothing => {}
            Block::Many(more) => flatten(more, flat),
            one => flat.push(one),
        }
    }
}

/// Fields or buttons one after another, which are one block.
struct Gathers {
    kind: &'static str,
    id: String,
    each: Vec<Json>,
}

impl Gathers {
    fn written(self) -> Written {
        text_of(json!({ "id": self.id, self.kind: self.each }))
    }
}

/// `value` as JSON.
fn text_of(mut value: Json) -> Written {
    whole(&mut value);
    let mut text = Vec::new();
    writes(&mut text, &value);
    text
}

/// A list of what is written already, as JSON.
fn listed(each: &[impl AsRef<[u8]>]) -> Written {
    let mut text = vec![b'['];
    for (number, one) in each.iter().enumerate() {
        if number > 0 {
            text.push(b',');
        }
        text.extend_from_slice(one.as_ref());
    }
    text.push(b']');
    text
}

/// `name`, with a number when it `is_taken`.
fn free_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_owned();
    let mut number = 2;
    while is_taken(&free) {
        free = format!("{name} {number}");
        number += 1;
    }
    free
}

/// Looks whether there are more of `what` than there can be.
fn check_count(count: usize, most: usize, what: &str) -> Done {
    if count > most {
        return Err(Fault::broken(format!("{count} {what}: there can be {most}")));
    }
    Ok(())
}

/// Puts `value` into `written` as `key`, if there is one.
fn put(written: &mut Map<String, Json>, key: &str, value: Option<impl Into<Json>>) {
    if let Some(value) = value {
        written.insert(key.to_owned(), value.into());
    }
}

fn number_at(list: &Json, at: usize) -> f64 {
    list.get(at).and_then(Json::as_f64).unwrap_or(0.0)
}

fn number_in(map: &Json, key: &str) -> f64 {
    map.get(key).and_then(Json::as_f64).unwrap_or(0.0)
}

/// What is in a field of this `kind` when the page says `value`, in the way that Glint tells it. Where that can't be,
/// it is what Glint has in its place. Otherwise it would come back from there as something that the person changed.
fn says_of(kind: &str, value: &Json, more: &Map<String, Json>, choices: Option<&[(Json, String)]>) -> Done<Json> {
    let bound = |key: &str, without: f64| more.get(key).and_then(Json::as_f64).unwrap_or(without);
    let within = |number: f64| {
        number
            .max(bound("min", f64::NEG_INFINITY))
            .min(bound("max", f64::INFINITY))
    };
    Ok(match kind {
        "number" => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map_or(Json::Null, |number| json!(within(number))),
        "slider" => json!(within(value.as_f64().unwrap_or(0.0))),
        "choice" => {
            let choices = choices.unwrap_or_default();
            let written = |value: &Json| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            let said = written(value);
            let chosen = choices
                .iter()
                .find(|(choice, _)| written(choice) == said)
                .or_else(|| choices.first());
            json!(chosen.map(|(choice, _)| written(choice)).unwrap_or_default())
        }
        "switch" => json!(value.as_bool().unwrap_or(false)),
        "color" => json!(color_of(value.as_str().unwrap_or_default())?),
        _ => json!(value.as_str().unwrap_or_default()),
    })
}

/// The color that is `written` as Glint tells it: "#1d4ed8".
fn color_of(written: &str) -> Done<String> {
    let digits = written.strip_prefix('#').unwrap_or(written);
    let is_color = matches!(digits.len(), 3 | 6) && digits.chars().all(|digit| digit.is_ascii_hexdigit());
    if !is_color {
        return Err(Fault::broken(format!(
            "A color is written like \"#1d4ed8\", and not \"{written}\""
        )));
    }
    let digits = digits.to_ascii_lowercase();
    if digits.len() == 3 {
        let twice: String = digits.chars().flat_map(|digit| [digit, digit]).collect();
        return Ok(format!("#{twice}"));
    }
    Ok(format!("#{digits}"))
}
