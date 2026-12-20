// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Protocol crate's unified error type.

use alloc::boxed::Box;
use alloc::string::String;

use snafu::Snafu;

/// The protocol crate's unified error.
#[derive(Debug, Snafu)]
pub enum Error {
    /// Catch-all error with a message and an optional source.
    #[snafu(whatever, display("{message}"))]
    GenericError {
        /// The error message.
        message: String,
        /// The underlying error, when one was wrapped.
        #[snafu(source(from(Box<dyn core::error::Error + Sync + Send>, Some)))]
        source: Option<Box<dyn core::error::Error + Sync + Send>>,
    },
}

/// The protocol crate's `Result` alias.
pub type Result<T, E = Error> = core::result::Result<T, E>;
