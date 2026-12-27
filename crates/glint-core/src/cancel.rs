//! Which errors mean that work was stopped, and not that it failed.

use crate::{
    SearchError, access, actions, archive, cleanup, compare, data_folder, fsx, index, jq, media_tools, plugins, sizes,
    thumbs, tools,
};
pub use glint_index::CANCELLED;
use glint_index::client::ElevatedError;

/// An error that can mean the work was stopped, newer work replaced it, or Windows' prompt was declined. The window
/// shows nothing then.
pub trait Cancellable: std::error::Error {
    /// Whether the work was stopped, replaced or declined rather than failed.
    fn is_cancelled(&self) -> bool;
}

impl Cancellable for access::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Fsx(error) => error.is_cancelled(),
            Self::Failed(failure) => matches!(failure, glint_index::access::Failure::Cancelled),
            Self::Task(_) => false,
        }
    }
}

impl Cancellable for actions::ToolError {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for archive::CompressError {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for archive::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Failure(failure) => failure.is_cancelled(),
            Self::Fsx(error) => error.is_cancelled(),
            Self::Compress(error) => error.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for archive::Failure {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for cleanup::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::Sizes(error) => error.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for compare::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for data_folder::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for fsx::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::InArchive(failure) => failure.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for index::DisableError {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Elevated(ElevatedError::Cancelled))
    }
}

/// The data preview says "Stopped." for this one.
impl Cancellable for jq::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Stopped)
    }
}

impl Cancellable for media_tools::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Tool(error) => error.is_cancelled(),
            Self::Run(error) => error.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for SearchError {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::Fsx(error) => error.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for sizes::Error {
    fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::Archive(failure) => failure.is_cancelled(),
            _ => false,
        }
    }
}

impl Cancellable for thumbs::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for plugins::market::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Cancellable for tools::Error {
    fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archive::{CompressError, Failure};

    fn check(error: &impl Cancellable, cancelled: bool) {
        assert_eq!(error.is_cancelled(), cancelled, "{error:?}");
        // Until the window had types for this, it looked for this text.
        assert_eq!(error.to_string() == "cancelled", cancelled, "{error:?}");
    }

    #[test]
    fn a_cancel_inside_another_error_counts() {
        check(&Failure::Cancelled, true);
        check(&CompressError::Cancelled, true);
        check(&archive::Error::Failure(Failure::Cancelled), true);
        check(&archive::Error::Compress(CompressError::Cancelled), true);
        check(&archive::Error::Fsx(fsx::Error::Cancelled), true);
        check(&archive::Error::Fsx(fsx::Error::InArchive(Failure::Cancelled)), true);
        check(&fsx::Error::Cancelled, true);
        check(&fsx::Error::InArchive(Failure::Cancelled), true);
        check(&SearchError::Cancelled, true);
        check(&SearchError::Fsx(fsx::Error::Cancelled), true);
        check(&sizes::Error::Cancelled, true);
        check(&sizes::Error::Archive(Failure::Cancelled), true);
        check(&cleanup::Error::Cancelled, true);
        check(&cleanup::Error::Sizes(sizes::Error::Cancelled), true);
        check(&cleanup::Error::Sizes(sizes::Error::Archive(Failure::Cancelled)), true);
        check(&compare::Error::Cancelled, true);
        check(&thumbs::Error::Cancelled, true);
        check(&tools::Error::Cancelled, true);
        check(&actions::ToolError::Cancelled, true);
        check(&media_tools::Error::Run(actions::ToolError::Cancelled), true);
        check(&media_tools::Error::Tool(tools::Error::Cancelled), true);
        check(&access::Error::Fsx(fsx::Error::Cancelled), true);
        // Windows' prompt was declined.
        check(&access::Error::Failed(glint_index::access::Failure::Cancelled), true);
        check(&index::DisableError::Elevated(ElevatedError::Cancelled), true);
        check(&jq::Error::Stopped, true);
    }

    #[test]
    fn a_failure_is_not_a_cancel() {
        check(&Failure::NotFound, false);
        check(&CompressError::NothingRead, false);
        check(&archive::Error::Empty, false);
        check(&archive::Error::Failure(Failure::NotAFolder), false);
        check(&archive::Error::Compress(CompressError::CompressorPanicked), false);
        check(&fsx::Error::NoFolder, false);
        check(&fsx::Error::InArchive(Failure::NotFound), false);
        check(&SearchError::NoStdout, false);
        check(&SearchError::Fsx(fsx::Error::BadName), false);
        check(&sizes::Error::NotIndexed, false);
        check(&sizes::Error::Archive(Failure::NotFound), false);
        check(&cleanup::Error::FdOutput, false);
        check(&cleanup::Error::Sizes(sizes::Error::NoOutput), false);
        check(&compare::Error::TooManyFiles, false);
        check(&tools::Error::NoArchive, false);
        check(&actions::ToolError::NoOutput("ffmpeg".into()), false);
        check(&media_tools::Error::NothingToPlay, false);
        check(&media_tools::Error::Tool(tools::Error::NoDataFolder), false);
        check(&access::Error::Fsx(fsx::Error::NoFolder), false);
        check(&access::Error::Failed(glint_index::access::Failure::Refused), false);
        check(&index::DisableError::NoProgram(index::BundledError::Missing), false);
        check(
            &index::DisableError::Elevated(std::io::Error::other("it failed").into()),
            false,
        );
        check(&jq::Error::TooSlow, false);
    }
}
