//! All that an agent of the person does in the Studio: what it is told about looks, what it sees of them, and the
//! tools that it works with.

pub mod about;
pub mod bench;
pub mod changes;
pub mod deeds;
pub mod desk;
pub mod drawing;
pub mod guide;
pub mod names;
pub mod programs;
pub mod reading;
pub mod said;
pub mod stickers;
pub mod told;
pub mod tools;
pub mod values;
pub mod wholes;
pub mod window;

#[cfg(test)]
pub(crate) mod tests;

use self::bench::Bench;
use self::desk::Desk;
use self::said::together;
use self::tools::changing::{changing, undoing};
use self::tools::drawing::drawing;
use self::tools::guide::guiding;
use self::tools::judging::judging;
use self::tools::looking::{drawing_of, picturing, reading, seeing};
use self::tools::person::{asking, finishing};
use self::tools::studio::{adding, beginning, making, mirroring};
use crate::does;
use crate::sdk::agents::{Caller, Told, Tool};
use serde_json::Value as Json;
use std::rc::Rc;

/// All tools for one look, in the order in which they are mostly needed. Each says first what has happened since the
/// agent's last call.
#[must_use]
pub fn tools_for(desk: Rc<dyn Desk>) -> Vec<Tool> {
    let bench = Rc::new(Bench::new(desk));
    let all = [
        guiding(),
        picturing(&bench),
        seeing(&bench),
        reading(&bench),
        drawing_of(&bench),
        changing(&bench),
        drawing(&bench),
        beginning(&bench),
        making(&bench),
        adding(&bench),
        mirroring(&bench),
        judging(&bench),
        asking(&bench),
        undoing(&bench),
        finishing(&bench),
    ];
    all.into_iter().map(|tool| told(&bench, tool)).collect()
}

/// `tool`, which says first what has happened since the agent's last call.
fn told(bench: &Rc<Bench>, tool: Tool) -> Tool {
    tool.instead(|tool| {
        does!([bench, tool] |given: Json, caller: Caller| {
            let news = bench.news().await?;
            let answer = tool.call(given, caller).await;
            bench.leaves();
            let Told { text, pictures } = answer?;
            Ok(Told { text: together(&[&news, &text]), pictures })
        })
    })
}
