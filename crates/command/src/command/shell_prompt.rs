// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC 133` shell-integration marker, `A`/`B`/`C`/`D`.

use alloc::string::String;
use alloc::vec;

use compact_str::{CompactString, ToCompactString, format_compact};
use jetfish_protocol::percent_decode;
use smallvec::SmallVec;
use vtty::Event;

use super::codec::{EncodeSeq, Encoded};

/// A parsed `OSC 133` shell-integration marker.
///
/// Holds the action byte, `A`/`B`/`C`/`D`, the optional `aid=` prompt id, and
/// the positional exit code, iTerm2's `OSC 133;D;<code>` shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellPrompt {
    /// The action byte, `A`, `B`, `C`, `D`, ....
    pub action: u8,
    /// The prompt/command id, `aid=`, if any.
    pub aid: Option<CompactString>,
    /// The exit code, `D;<code>` positional, if any.
    pub exit_code: Option<i32>,
    /// The URL-decoded command line, `C;cmdline_url=<url>`, if any.
    pub cmdline: Option<String>,
}

impl EncodeSeq for ShellPrompt {
    fn encode(self) -> Encoded {
        let mut params = SmallVec::new();
        params.push(b"133".to_vec());
        params.push(vec![self.action]);
        if let Some(aid) = &self.aid {
            params.push(format_compact!("aid={aid}").into());
        }
        if let Some(cmdline) = &self.cmdline {
            params.push(format_compact!("cmdline_url={cmdline}").into());
        }
        if let Some(code) = self.exit_code {
            params.push(code.to_compact_string().into());
        }
        let mut out = Encoded::new();
        Event::OscDispatch { params, bell_terminated: false }.write_bytes(&mut out);
        out
    }
}

impl ShellPrompt {
    /// Decodes the `OSC 133` options.
    ///
    /// `aid=`, `cmdline_url=`, and a bare exit-code number.
    pub(crate) fn parse(body: &[&[u8]]) -> Option<Self> {
        let [first, rest @ ..] = body else { return None };
        let action = first.first().copied()?;
        let mut aid = None;
        let mut exit_code = None;
        let mut cmdline = None;
        for opt in rest {
            if let Some((name, value)) = opt.split_once(|&b| b == b'=') {
                match name {
                    b"aid" => aid = Some(CompactString::from_utf8_lossy(value)),
                    b"cmdline_url" => cmdline = Some(percent_decode(value)),
                    _ => {}
                }
            } else if exit_code.is_none()
                && let Ok(str) = CompactString::from_utf8(opt)
                && let Ok(code) = str.parse::<i32>()
            {
                exit_code = Some(code);
            }
        }
        Some(Self { action, aid, exit_code, cmdline })
    }
}
