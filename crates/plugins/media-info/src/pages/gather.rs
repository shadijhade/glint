//! Finds all videos and sounds among what the person has chosen, also in folders, and looks at each.

use crate::media::inspect::inspect;
use crate::media::types::{AUDIO_TYPES, Report, VIDEO_TYPES, Wanted, is_media};
use crate::names;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Finds, Item, find};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::collections::HashSet;
use std::rc::Rc;

/// A file, and what it says of itself.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The file.
    pub item: Item,
    /// What it says.
    pub report: Rc<Report>,
}

/// What was found.
pub struct Gathered {
    /// Each file that could be read, by its path.
    pub entries: Vec<Entry>,
    /// How many couldn't.
    pub failures: usize,
    /// What the person chose first. What is written goes into it or beside it.
    pub anchor: Item,
    /// Whether there was a folder among what they chose.
    pub has_folder: bool,
}

/// What is looked for in each file.
#[derive(Debug, Clone, Copy)]
pub struct Looks {
    /// Its picture. `None` is only where it is the only one.
    pub for_cover: Option<bool>,
    /// The subtitles beside it, in the same way.
    pub for_sidecars: Option<bool>,
}

/// Looks at everything that the page is for.
pub async fn gather(stay: &Stay, looks: Looks) -> Done<Gathered> {
    let (files, has_folder) = files_in(stay).await?;
    if files.is_empty() {
        return Err(Fault::said(say!("No supported video or audio files were found")));
    }
    let (count, is_single) = (nearest_f64(files.len()), files.len() == 1);
    let wanted = Wanted {
        is_quick: false,
        has_cover: looks.for_cover.unwrap_or(is_single),
        has_sidecars: looks.for_sidecars.unwrap_or(is_single),
    };
    let (mut entries, mut failures) = (Vec::with_capacity(files.len()), 0);
    for (number, item) in files.into_iter().enumerate() {
        stay.progress(Some((nearest_f64(number), count)), Some(&item.name))
            .await?;
        match inspect(&item, wanted).await {
            Ok(report) => entries.push(Entry {
                item,
                report: Rc::new(report),
            }),
            Err(fault) if fault.is_for_person() => failures += 1,
            Err(fault) => return Err(fault),
        }
    }
    stay.progress(Some((count, count)), None).await?;
    Ok(Gathered {
        entries,
        failures,
        anchor: stay.item()?,
        has_folder,
    })
}

/// The files, each once and by their paths, and whether a folder was looked through for them.
async fn files_in(stay: &Stay) -> Done<(Vec<Item>, bool)> {
    let (mut seen, mut files, mut has_folder) = (HashSet::new(), Vec::new(), false);
    let mut add = |files: &mut Vec<Item>, item: Item| {
        if !item.is_folder && is_media(&item.kind()) && seen.insert(item.path.to_lowercase()) {
            files.push(item);
        }
    };
    let types = [VIDEO_TYPES.as_slice(), AUDIO_TYPES.as_slice()].concat();
    for item in &stay.items {
        if !item.is_folder {
            add(&mut files, item.clone());
            continue;
        }
        has_folder = true;
        stay.progress(None, Some(&say!("Scanning {name}", name = &item.name)))
            .await?;
        let finds = Finds {
            types: &types,
            ..Finds::default()
        };
        let mut found = find(item, finds).await?;
        while let Some(one) = found.next().await? {
            add(&mut files, one);
            if files.len().is_multiple_of(100) {
                let far = say!("Found {n} media files", n = files.len());
                stay.progress(None, Some(&far)).await?;
            }
        }
    }
    names::sort_by(&mut files, |file| &file.path);
    Ok((files, has_folder))
}
