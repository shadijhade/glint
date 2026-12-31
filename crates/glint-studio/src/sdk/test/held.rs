//! What a person has in front of them on a page beside what the studio says: what is in its fields, and which of its
//! tiles are ticked. It goes on from one state of the page to the next by Glint's own rules
//! (`glint_model::plugins::page`).

use super::flat;
use glint_model::plugins::page::{Page, Ticks, Tiles, What};
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What is in the fields of a page and ticked on it.
#[derive(Default)]
pub(super) struct Held {
    /// The ids of the fields that are there, in their order.
    fields: Vec<String>,
    /// What is in each field, and what the studio said last that is there.
    filled: HashMap<String, Json>,
    said: HashMap<String, Json>,
    /// The tiles that are there, by their ids.
    lists: Vec<(String, List)>,
    /// The presses, by the numbers of their calls, and which of them tells last of each field and list.
    pub(super) presses: Vec<u64>,
    changed: HashMap<String, u64>,
}

/// Some tiles.
struct List {
    tiles: Arc<Tiles>,
    ticks: Ticks,
    /// The order that the person has put them in, until the page is shown with it.
    asked: Option<Vec<usize>>,
}

impl Held {
    /// Takes what is `shown` now, which Glint reads as `page`. A call `is_over` once the studio has answered it.
    pub(super) fn takes(&mut self, shown: &Json, page: &Page, is_over: impl Fn(u64) -> bool) {
        let untold = self.untold(is_over);
        let blocks = flat(&shown["blocks"]);
        let forms = blocks.iter().filter_map(|block| block.get("form")?.as_array());
        self.fields.clear();
        for field in forms.flatten() {
            let (id, value) = (field["id"].as_str().unwrap_or_default().to_owned(), &field["value"]);
            let is_late = untold.contains(&id);
            let is_choice = |held: &Json| {
                let of = field.get("of").and_then(Json::as_array);
                of.is_none_or(|of| of.iter().any(|choice| choice["value"] == *held))
            };
            let is_there = self.filled.get(&id).is_some_and(is_choice);
            if !is_there || (!is_late && self.said.get(&id) != Some(value)) {
                self.filled.insert(id.clone(), value.clone());
            }
            if !is_late {
                self.said.insert(id.clone(), value.clone());
            }
            self.fields.push(id);
        }
        let mut lists = Vec::new();
        for block in page.each_block() {
            let What::Tiles(tiles) = &block.what else { continue };
            let before = self.lists.iter().position(|(id, _)| *id == block.id);
            let list = match before.map(|at| self.lists.swap_remove(at).1) {
                Some(mut before) => {
                    let asked = before.asked.take().filter(|order| before.tiles.is_put(order, tiles));
                    let stood = asked.map_or_else(
                        || before.tiles.stood(tiles),
                        |order| order.into_iter().map(Some).collect(),
                    );
                    before.ticks.take(&tiles.does, untold.contains(&block.id), &stood);
                    List {
                        tiles: Arc::clone(tiles),
                        ..before
                    }
                }
                None => List {
                    tiles: Arc::clone(tiles),
                    ticks: Ticks::new(&tiles.does),
                    asked: None,
                },
            };
            lists.push((block.id.clone(), list));
        }
        self.lists = lists;
    }

    /// The ids of the fields and lists that the person has changed without the studio having heard of it: it hears of
    /// one thing after another. What it says of those is too old.
    fn untold(&mut self, is_over: impl Fn(u64) -> bool) -> HashSet<String> {
        self.presses.retain(|press| !is_over(*press));
        let waiting = self.presses.get(1..).unwrap_or_default();
        let is_untold = self.changed.iter().filter(|(_, press)| waiting.contains(press));
        is_untold.map(|(id, _)| id.clone()).collect()
    }

    /// The press with this number tells of what the person has changed in the field or the list `id`.
    pub(super) fn changes(&mut self, id: &str, press: u64) {
        self.changed.insert(id.to_owned(), press);
    }

    /// What is in the fields, by their ids.
    pub(super) fn fields(&self) -> Map<String, Json> {
        let held = self.fields.iter();
        held.map(|id| (id.clone(), self.filled.get(id).cloned().unwrap_or(Json::Null)))
            .collect()
    }

    /// The numbers of the tiles that are ticked, by the ids of those that have any to tick.
    pub(super) fn ticked(&self) -> Map<String, Json> {
        let lists = self.lists.iter();
        lists
            .map(|(id, list)| (id.clone(), json!(list.ticks.numbers())))
            .collect()
    }

    /// The person puts `value` in the field `id`.
    pub(super) fn fill(&mut self, id: &str, value: Json) {
        self.filled.insert(id.to_owned(), value);
    }

    /// The person has just the tiles with these `numbers` ticked in the list `id`.
    pub(super) fn tick(&mut self, id: &str, numbers: &[usize]) {
        let list = self.lists.iter_mut().find(|(own, _)| own == id);
        let (_, list) = list.unwrap_or_else(|| panic!("no tiles have the id \"{id}\""));
        list.ticks.turn_all(list.tiles.each.len(), false);
        for number in numbers {
            assert!(list.ticks.turn(*number), "nothing can be ticked in \"{id}\"");
        }
    }

    /// The person puts the tiles of the list `id` in this `order`.
    pub(super) fn order(&mut self, id: &str, order: &[usize]) {
        if let Some((_, list)) = self.lists.iter_mut().find(|(own, _)| own == id) {
            list.asked = Some(order.to_vec());
        }
    }

    /// The ids of all lists, in their order.
    pub(super) fn lists(&self) -> Vec<String> {
        self.lists.iter().map(|(id, _)| id.clone()).collect()
    }
}
