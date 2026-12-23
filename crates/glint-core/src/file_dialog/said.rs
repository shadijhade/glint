//! What a Glint that stands in for a dialog tells the one that started it: a line of JSON each, on its standard output.

use glint_model::location::Location;
use serde::{Deserialize, Serialize};
use std::io::{self, Write as _};

/// One thing it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "said", rename_all = "camelCase")]
pub enum Said {
    /// Its window is on the screen.
    Shown,
    /// The program got its answer.
    Answered {
        /// The folder of the file or the files, or the folder that was chosen.
        folder: Location,
    },
    /// Its window closes, and how the person leaves it is how the next one opens.
    Closes {
        /// The width in pixels at 100 %.
        width: u32,
        /// The height in pixels at 100 %.
        height: u32,
        /// Whether the preview is shown.
        preview: bool,
    },
    /// The program keeps Windows' own dialogs from now on.
    LeaveProgram,
}

impl Said {
    /// Reads a line. `None` for one that says nothing this Glint knows.
    pub(super) fn read(line: &str) -> Option<Self> {
        serde_json::from_str(line).ok()
    }

    /// The line that says it.
    ///
    /// # Errors
    ///
    /// When it can't be written as JSON.
    fn line(&self) -> serde_json::Result<String> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        Ok(line)
    }

    /// Says it to the Glint that started this one. Nobody hears it once that one has ended.
    pub fn say(&self) {
        if let Ok(line) = self.line() {
            let mut out = io::stdout().lock();
            let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thing_said_is_one_line_that_reads_back() {
        for said in [
            Said::Shown,
            Said::Answered {
                folder: Location::parse("D:\\Work\\two\nlines"),
            },
            Said::Closes {
                width: 980,
                height: 640,
                preview: true,
            },
            Said::LeaveProgram,
        ] {
            let line = said.line().unwrap();
            assert_eq!(line.lines().count(), 1, "{line}");
            assert_eq!(Said::read(line.trim_end()), Some(said));
        }
        for other in ["", "hello", "{}", r#"{"said":"something newer"}"#] {
            assert_eq!(Said::read(other), None);
        }
    }
}
