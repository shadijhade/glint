//! The error of a Windows call that failed.

use windows::core::HRESULT;

/// A Windows call that failed, with the call's name and Windows' error as the source.
#[derive(Debug, thiserror::Error)]
#[error("{call} failed")]
pub struct CallError {
    call: &'static str,
    #[source]
    source: windows::core::Error,
}

impl CallError {
    /// The failure of `call`, which has just left its error code as the thread's last error.
    pub(crate) fn last(call: &'static str) -> Self {
        Self {
            call,
            source: windows::core::Error::from_thread(),
        }
    }

    /// The failure of `call` with `source`, for what fails without Windows having been asked.
    pub(crate) fn of(call: &'static str, source: windows::core::Error) -> Self {
        Self { call, source }
    }

    /// The function or method that failed, such as `CreateWindowExW` or `IFileDialog::Show`.
    #[must_use]
    pub fn call(&self) -> &'static str {
        self.call
    }

    /// Windows' error code.
    pub fn code(&self) -> HRESULT {
        self.source.code()
    }

    /// Windows' description of the error, in the language of this PC.
    #[must_use]
    pub fn message(&self) -> String {
        self.source.message()
    }
}

impl From<CallError> for windows::core::Error {
    fn from(error: CallError) -> Self {
        error.source
    }
}

/// Names the call a `windows::core::Result` came from.
pub(crate) trait Named<T> {
    /// The result, with any error naming `call`.
    ///
    /// # Errors
    ///
    /// The error of `self`, as a [`CallError`].
    fn named(self, call: &'static str) -> Result<T, CallError>;
}

impl<T> Named<T> for windows::core::Result<T> {
    fn named(self, call: &'static str) -> Result<T, CallError> {
        self.map_err(|source| CallError { call, source })
    }
}
