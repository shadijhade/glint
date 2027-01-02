//! Finds the subtitles that lie beside a video, also in a folder that is there for them.

use super::languages::normalized;
use super::types::{SUBTITLE_TYPES, Sidecar};
use crate::names;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, item_at};
use glint_plugin::letters::is_space;

/// What a folder with subtitles is called.
const FOLDERS: [&str; 4] = ["subs", "subtitles", "subtitle", "captions"];

/// The subtitles of `video`, and how many lines each has if that `is_counted`. A folder that can't be read has none.
pub async fn beside(video: &Item, is_counted: bool) -> Vec<Sidecar> {
    let mut found = Vec::new();
    if all_beside(video, is_counted, &mut found).await.is_err() {
        return Vec::new();
    }
    names::sort_by(&mut found, |sidecar| &sidecar.name);
    found
}

async fn all_beside(video: &Item, is_counted: bool, found: &mut Vec<Sidecar>) -> Done {
    if video.parent().is_empty() {
        return Ok(());
    }
    let Some(parent) = item_at(video.parent()).await?.filter(|parent| parent.is_folder) else {
        return Ok(());
    };
    let stem = video.stem().to_lowercase();
    let all = parent.list().await?;
    for entry in all.iter().filter(|entry| is_subtitle(entry)) {
        if let Some(words) = rest_of(entry, &stem) {
            found.push(read(entry, &Words::read(&words), None, is_counted).await);
        }
    }
    let is_for_them = |entry: &&Item| entry.is_folder && FOLDERS.contains(&entry.name.to_lowercase().as_str());
    for folder in all.iter().filter(is_for_them) {
        // Those of a folder that can't be read stay out.
        let Ok(inside) = folder.list().await else { continue };
        for entry in inside.iter().filter(|entry| is_subtitle(entry)) {
            let own = rest_of(entry, &stem).map(|words| Words::read(&words));
            // There a file can be called by its language alone.
            let words = own.or_else(|| Some(Words::read(&entry.stem().to_lowercase())).filter(Words::say_something));
            if let Some(words) = words {
                found.push(read(entry, &words, Some(&folder.name), is_counted).await);
            }
        }
    }
    Ok(())
}

fn is_subtitle(entry: &Item) -> bool {
    !entry.is_folder && SUBTITLE_TYPES.contains(&entry.kind().as_str())
}

/// What a file is called more than the video `stem`, if it is for that.
fn rest_of(entry: &Item, stem: &str) -> Option<String> {
    let name = entry.stem().to_lowercase();
    let rest = name.strip_prefix(stem)?;
    (rest.is_empty() || rest.starts_with(['.', '_', '-'])).then(|| rest.to_owned())
}

async fn read(entry: &Item, words: &Words, folder: Option<&str>, is_counted: bool) -> Sidecar {
    let kind = entry.kind();
    let format = match kind.as_str() {
        "srt" => "SubRip (SRT)",
        "ass" => "ASS",
        "ssa" => "SSA",
        "vtt" => "WebVTT",
        "sub" => "MicroDVD / VobSub",
        "idx" => "VobSub Index",
        "sup" => "PGS (SUP)",
        _ => "Lyrics (LRC)",
    };
    Sidecar {
        name: entry.name.clone(),
        path: entry.path.clone(),
        format: format.to_owned(),
        size: entry.size,
        language: words.language.clone(),
        is_forced: words.is_forced,
        is_for_deaf: words.is_for_deaf,
        cues: if is_counted { cues_in(entry, &kind).await } else { None },
        folder: folder.map(str::to_owned),
    }
}

/// What the name of a file with subtitles says of them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Words {
    language: Option<String>,
    is_forced: bool,
    is_for_deaf: bool,
}

impl Words {
    fn read(text: &str) -> Self {
        let mut words = Self::default();
        let is_between = |sign: char| is_space(sign) || "._-()[]".contains(sign);
        for word in text.split(is_between).filter(|word| !word.is_empty()) {
            match word {
                "forced" | "signs" | "foreign" => words.is_forced = true,
                "sdh" | "hi" | "cc" => words.is_for_deaf = true,
                _ if words.language.is_some() => {}
                _ => words.language = language_of(word),
            }
        }
        words
    }

    fn say_something(&self) -> bool {
        *self != Self::default()
    }
}

/// The language that a word or a code stands for.
fn language_of(word: &str) -> Option<String> {
    let code = match word {
        "english" => "en",
        "arabic" => "ar",
        "german" | "deutsch" => "de",
        "spanish" | "espanol" => "es",
        "french" | "francais" => "fr",
        "italian" => "it",
        "japanese" => "ja",
        "korean" => "ko",
        "chinese" => "zh",
        "russian" => "ru",
        "portuguese" => "pt",
        "polish" => "pl",
        "turkish" => "tr",
        "hebrew" => "he",
        "dutch" => "nl",
        "swedish" => "sv",
        "norwegian" => "no",
        "finnish" => "fi",
        "hindi" => "hi",
        "persian" | "farsi" => "fa",
        "ukrainian" => "uk",
        _ => {
            let is_code = matches!(word.len(), 2 | 3) && word.bytes().all(|byte| byte.is_ascii_lowercase());
            return is_code.then(|| normalized(word)).flatten();
        }
    };
    Some(code.to_owned())
}

/// How many lines are spoken in a small file with text.
async fn cues_in(entry: &Item, kind: &str) -> Option<f64> {
    if entry.is_online || entry.size == 0.0 || entry.size > 1_048_576.0 {
        return None;
    }
    let count = match kind {
        "srt" | "vtt" => entry.text().await.ok()?.matches("-->").count(),
        "ass" | "ssa" => {
            let text = entry.text().await.ok()?;
            let lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']);
            lines.filter(|line| line.starts_with("Dialogue:")).count()
        }
        _ => return None,
    };
    (count > 0).then(|| nearest_f64(count))
}
