//! What is taken of an agent's changes, and what comes of a theme with them, is what it was in the script.

use super::{drawings_in, taken, with_drawing};
use crate::making::chance::hash_of;
use crate::making::js::{stringify, tidy};
use crate::making::options::before;
use crate::making::poster::tests::compare;
use crate::making::record::Record;
use crate::making::theme::Theme;
use serde_json::{Map, Value as Json, json};

const GOLD: &str = include_str!("../../gold/agent_changes.txt");

/// The themes that something is changed in, which are at the beginning of the list.
fn bases() -> Vec<Theme> {
    let lines = GOLD.lines().filter_map(|line| line.strip_prefix("base\t[]\t"));
    lines.map(|line| serde_json::from_str(line).expect("a theme")).collect()
}

/// What Glint has read of the drawings: all but one, each with something that shows that it was read.
fn read_of(changes: &Map<String, Json>) -> Record<String> {
    let drawings = drawings_in(changes);
    let read = drawings.iter().filter(|(name, _)| *name != "unread");
    read.map(|(name, svg)| (name, format!("{svg}<!-- read -->"))).collect()
}

#[test]
fn what_an_agent_wants_to_have_otherwise_is_taken_as_the_script_took_it() {
    let _before = before::go_back();
    let bases = bases();
    let base_of = |nth: &Json| {
        let nth = nth.as_u64().and_then(|nth| usize::try_from(nth).ok());
        &bases[nth.expect("a place")]
    };
    let gone = std::cell::Cell::new(0);
    compare(GOLD, |tag, asked| match tag {
        "base" => {
            gone.set(gone.get() + 1);
            Json::Object(bases[gone.get() - 1].clone())
        }
        "changes" | "thrown" => {
            let (base, changes) = (base_of(&asked[0]), asked[1].as_object().expect("changes"));
            let wanted = taken(changes, base, &read_of(changes));
            let other = tidy(Json::Object(wanted.on(&bases[2])));
            let names: Vec<String> = drawings_in(changes).keys().map(Into::into).collect();
            json!([
                names,
                wanted.done,
                wanted.refused,
                wanted.notes,
                wanted.on(base),
                hash_of(&stringify(&other)),
            ])
        }
        "with" => {
            let name = asked[1].as_str().expect("a name");
            Json::Object(with_drawing(base_of(&asked[0]), name, asked[2].as_str()))
        }
        _ => panic!("no such tag: {tag}"),
    });
}
