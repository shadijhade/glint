//! How the studio makes themes: colors as people see them, chance that can be had again, and all that thinks up,
//! changes, checks and draws a theme. Nothing here talks to Glint or shows a page, except what needs Glint to read a
//! picture.
//!
//! It was written for a script first, whose numbers and texts behave as JavaScript's do. Where a theme, a name's
//! shield or a drawing has to come out as it did there, [`js`], [`math`] and [`letters`] have what behaves the same.
//!
//! The lists in `gold` are what that script made of what the tests are given: Theme Studio 1.7.0, the TypeScript at the
//! tag `theme-studio-1.7.0` of glint-plugins. They are compared to the last letter. A test that puts itself into the
//! state of then (`options::before`) has only what the script knew.

pub mod agent;
pub mod along;
pub mod arms;
pub mod blends;
pub mod buttons;
pub mod chance;
pub mod check;
pub mod code;
pub mod color;
pub mod days;
pub mod drawn;
pub mod effects;
pub mod eyes;
pub mod famous;
pub mod fits;
pub mod frames;
#[cfg(test)]
mod full;
pub mod garden;
pub mod harmony;
pub mod history;
pub mod hour;
pub mod inks;
pub mod js;
pub mod kept;
pub mod letters;
pub mod math;
pub mod mix;
pub mod modes;
pub mod moments;
pub mod options;
pub mod palette;
pub mod pasted;
pub mod photo;
pub mod pixels;
pub mod poster;
pub mod record;
pub mod ribbon;
pub mod samples;
pub mod schemes;
pub mod screens;
#[cfg(test)]
pub(crate) mod seen;
pub mod shown;
pub mod signs;
pub mod take;
pub mod taste;
pub mod theme;
pub mod times;
pub mod wheel;
pub mod wholes;

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// The functions of the platform that reckon with another last digit than those of [`super::math`].
    const INEXACT: [&str; 22] = [
        "sin()",
        "cos()",
        "tan()",
        "asin()",
        "acos()",
        "atan()",
        "sinh()",
        "cosh()",
        "tanh()",
        "exp()",
        "exp2()",
        "ln()",
        "log2()",
        "log10()",
        "cbrt()",
        "sin_cos()",
        "to_radians()",
        "to_degrees()",
        "atan2(",
        "hypot(",
        "powf(",
        "powi(",
    ];

    /// Those that take other signs for blank or for letters than [`super::letters`] does.
    const OTHER_SETS: [&str; 7] = [
        ".trim()",
        ".trim_start()",
        ".trim_end()",
        ".split_whitespace()",
        "is_whitespace",
        "is_alphabetic",
        "is_alphanumeric",
    ];

    fn sources(folder: &Path, all: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, all);
            } else if path.extension().is_some_and(|ending| ending == "rs") {
                all.push(path);
            }
        }
    }

    #[test]
    fn nothing_is_reckoned_or_read_with_functions_that_are_not_those_of_the_script() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all = Vec::new();
        for part in ["making", "pages"] {
            sources(&source.join(part), &mut all);
        }
        assert!(all.len() > 100, "only {} files were found", all.len());
        let mut wrong = Vec::new();
        for path in all.iter().filter(|path| !path.ends_with("math.rs")) {
            let text = fs::read_to_string(path).unwrap();
            let mut is_tested = path
                .file_stem()
                .and_then(OsStr::to_str)
                .is_some_and(|name| name.starts_with("tests"));
            for (nth, line) in text.lines().enumerate() {
                is_tested |= line == "mod tests {";
                if line.trim_start().starts_with("//") {
                    continue;
                }
                let reckons = INEXACT.iter().any(|call| line.contains(&format!(".{call}")));
                let reads = !is_tested && OTHER_SETS.iter().any(|call| line.contains(call));
                if reckons || reads || line.contains("f64::sin") || line.contains("f64::cos") {
                    wrong.push(format!("{}:{}: {}", path.display(), nth + 1, line.trim()));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
