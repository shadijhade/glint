//! What the files of Word and PowerPoint have in common: each is a zip with parts that refer to one another by ids.

use super::markdown::{Block, Line, Look, Marker};
use super::xml::Xml;
use crate::doctext::formats::{Zip, part_in};

/// What a part of a document refers to.
#[derive(Default)]
pub(super) struct Relations(Vec<Relation>);

struct Relation {
    id: String,
    /// What it is to the part, such as `styles`: the end of an address that is another one in each edition of the
    /// format.
    kind: String,
    target: Target,
}

enum Target {
    /// A part of the document, by its name in the zip.
    Part(String),
    /// An address outside of it.
    Address(String),
}

impl Relations {
    /// Those of `part`, or of the document as a whole where that is empty. None, where it doesn't say.
    pub(super) fn of(zip: &mut Zip, part: &str) -> Self {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let gap = if folder.is_empty() { "" } else { "/" };
        let Ok(text) = part_in(zip, &format!("{folder}{gap}_rels/{name}.rels")) else {
            return Self::default();
        };
        let mut relations = Vec::new();
        let mut xml = Xml::new(&text);
        if xml.enter("Relationships").is_some() {
            xml.each(|element| {
                let [Some(id), Some(kind), Some(target)] = ["Id", "Type", "Target"].map(|name| element.get(name))
                else {
                    return;
                };
                let is_outside = element.get("TargetMode").is_some_and(|mode| mode == "External");
                relations.push(Relation {
                    id,
                    kind: kind.rsplit_once('/').map_or(kind.as_str(), |(_, kind)| kind).to_owned(),
                    target: if is_outside {
                        Target::Address(target)
                    } else {
                        Target::Part(part_from(folder, &target))
                    },
                });
            });
        }
        Self(relations)
    }

    /// The main part of the document, and what that refers to. `usual` is where it is, if the document doesn't say.
    pub(super) fn of_main(zip: &mut Zip, usual: &str) -> (String, Self) {
        let document = Self::of(zip, "");
        let main = document.first("officeDocument").unwrap_or(usual).to_owned();
        let relations = Self::of(zip, &main);
        (main, relations)
    }

    /// The part that `id` stands for.
    pub(super) fn part(&self, id: &str) -> Option<&str> {
        self.0.iter().find(|relation| relation.id == id)?.target.part()
    }

    /// The address outside of the document that `id` stands for.
    pub(super) fn address(&self, id: &str) -> Option<&str> {
        match &self.0.iter().find(|relation| relation.id == id)?.target {
            Target::Address(address) => Some(address),
            Target::Part(_) => None,
        }
    }

    /// The first part of the kind `kind`.
    pub(super) fn first(&self, kind: &str) -> Option<&str> {
        self.0.iter().find(|relation| relation.kind == kind)?.target.part()
    }
}

impl Target {
    fn part(&self) -> Option<&str> {
        match self {
            Self::Part(part) => Some(part),
            Self::Address(_) => None,
        }
    }
}

/// The part `target`, which is told from the folder `folder`.
fn part_from(folder: &str, target: &str) -> String {
    let mut pieces: Vec<&str> = Vec::new();
    let folder = if target.starts_with('/') { "" } else { folder };
    for piece in folder.split('/').chain(target.split('/')) {
        match piece {
            "" | "." => {}
            ".." => {
                pieces.pop();
            }
            piece => pieces.push(piece),
        }
    }
    pieces.join("/")
}

/// What is written in the diagram (`SmartArt`) whose data `part` has.
pub(super) fn diagram(zip: &mut Zip, part: &str) -> Vec<Block> {
    let text = part_in(zip, part).unwrap_or_default();
    let mut xml = Xml::new(&text);
    let mut blocks = Vec::new();
    while xml.enter("p").is_some() {
        let mut line = Line::default();
        line.push(&xml.text(), Look::PLAIN);
        let text = line.finish();
        if !text.is_empty() {
            blocks.push(Block::Item(0, Marker::Bullet, text));
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_found_from_the_folder_it_is_told_from() {
        assert_eq!(part_from("word", "media/image1.png"), "word/media/image1.png");
        assert_eq!(part_from("ppt/slides", "../media/image1.png"), "ppt/media/image1.png");
        assert_eq!(part_from("word", "/word/./styles.xml"), "word/styles.xml");
        assert_eq!(part_from("", "word/document.xml"), "word/document.xml");
        assert_eq!(part_from("word", "../../../x"), "x");
    }
}
