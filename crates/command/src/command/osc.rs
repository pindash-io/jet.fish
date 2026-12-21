// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC`, `ESC ]` decoder.

use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_protocol::{Progress, percent_decode};
use smallvec::SmallVec;
use vtty::Event;

use super::codec::{DecodeSeq, EncodeSeq, Encoded};
use super::{ColorCommand, Command, DefaultColor, Hyperlink, OscCommand, Query, ShellPrompt};
use crate::Notification;

/// The cap on the `OSC 7` working-directory payload.
const MAX_CWD_LEN: usize = 1024;

/// `OSC 52` clipboard access policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Osc52 {
    /// Ignore `OSC 52` entirely.
    Disabled,
    /// Accept the copy sequence, reject the read query, the secure default.
    #[default]
    OnlyCopy,
    /// Accept the read query, reject the copy sequence.
    OnlyPaste,
    /// Accept both copy and query.
    CopyPaste,
}

impl Osc52 {
    /// Returns `true` if the policy permits the `OSC 52` copy form.
    ///
    /// Clipboard write.
    #[must_use]
    pub const fn allows_copy(self) -> bool {
        matches!(self, Self::OnlyCopy | Self::CopyPaste)
    }

    /// Returns `true` if the policy permits the `OSC 52` query form.
    ///
    /// Clipboard read.
    #[must_use]
    pub const fn allows_paste(self) -> bool {
        matches!(self, Self::OnlyPaste | Self::CopyPaste)
    }
}

/// A raw `OSC` dispatch, `ESC ] ...`.
#[derive(Debug)]
pub struct Osc<'a> {
    /// `;`-split `OSC` parameters.
    pub params: &'a [&'a [u8]],
    /// The clipboard access policy gating `OSC 52`.
    pub osc52: Osc52,
}

impl<'a> Osc<'a> {
    /// Dispatches raw `OSC` with the default clipboard policy.
    ///
    /// For re-encoding and other call sites where the policy is not part of
    /// the wire sequence.
    #[must_use]
    pub fn new(params: &'a [&'a [u8]]) -> Self {
        Self { params, osc52: Osc52::default() }
    }
}

impl EncodeSeq for Osc<'_> {
    fn encode(self) -> Encoded {
        // The `osc52` policy is screen config, not part of the wire sequence.
        let mut out = Encoded::new();
        Event::OscDispatch {
            params: SmallVec::from_iter(self.params.iter().map(|p| p.to_vec())),
            bell_terminated: false,
        }
        .write_bytes(&mut out);
        out
    }
}

impl DecodeSeq for Osc<'_> {
    fn decode(self) -> Option<Command> {
        Self::parse(self.params, self.osc52)
    }
}

impl Osc<'_> {
    /// Decodes an `OSC`, `ESC ]` sequence into a [`Command`].
    ///
    /// `None` for unhandled sequences. `osc52` gates the clipboard read/write.
    #[must_use]
    pub fn parse(params: &[&[u8]], osc52: Osc52) -> Option<Command> {
        let [code, body @ ..] = params else { return None };
        let cmd = match *code {
            b"0" | b"1" | b"2" => {
                OscCommand::SetTitle(CompactString::from_utf8_lossy(body.first()?)).into()
            }
            // Color coverage, `4/104` palette, `10-12/110-112` defaults,
            // `17/19/117/119` highlight. Ignored, unsupported, `5/105`
            // `DECPCTERM`, `6`, `13-16/113-116` pointer/Tektronix, `18/118`.
            b"4" => match body {
                [_, b"?", ..] => Query::PaletteColor(parse_num(body, 0)?).into(),
                _ => {
                    let (chunks, remainder) = body.as_chunks::<2>();
                    // A dangling index with no color is malformed, not silently
                    // dropped.
                    if !remainder.is_empty() {
                        return None;
                    }
                    let entries = chunks
                        .iter()
                        .map(|pair| Some((parse_num(pair, 0)?, vtty::osc_to_rgba_u32(pair[1])?)))
                        .collect::<Option<Vec<_>>>()?;
                    if entries.is_empty() {
                        return None;
                    }
                    ColorCommand::SetPaletteBatch(entries).into()
                }
            },
            b"7" => {
                let v = body.first()?;
                if v.len() > MAX_CWD_LEN {
                    return None;
                }
                OscCommand::SetCwd(CompactString::from_utf8_lossy(v)).into()
            }
            b"8" => OscCommand::parse_hyperlink(body)?.into(),
            b"9" => OscCommand::parse_osc9(body)?.into(),
            // `OSC 21`, Kitty Color Protocol, `key=value` pairs.
            b"21" => {
                OscCommand::KittyColor(super::kitty_color::KittyColorOp::parse_all(body)?).into()
            }
            b"22" => {
                let name = body.first().map(|v| CompactString::from_utf8_lossy(v))?;
                OscCommand::MouseCursor(name).into()
            }
            b"50" => {
                let digit = body
                    .first()
                    .and_then(|v| v.strip_prefix(b"CursorShape="))
                    .and_then(|v| v.first())
                    .copied()?;
                if !matches!(digit, b'0'..=b'2') {
                    return None;
                }
                OscCommand::CursorShape((digit - b'0') as i32).into()
            }
            b"52" => Command::parse_osc52(body, osc52)?,
            // `OSC 99`, kitty, desktop notifications.
            b"99" => OscCommand::Notification(Notification::parse_osc99(body)?).into(),
            b"104" => ColorCommand::ResetPalette(parse_num(body, 0)).into(),
            // `OSC 113/114`, mouse fg/bg and `115/116`, tektronix fg/bg reset
            // colors jetfish does not track, ignored.
            // `OSC 133`, shell integration marker.
            b"133" => OscCommand::ShellIntegration(ShellPrompt::parse(body)?).into(),
            // `OSC 777`, urxvt `notify`, desktop notifications.
            b"777" => OscCommand::Notification(Notification::parse_osc777(body)?).into(),
            #[cfg(feature = "iterm2")]
            b"1337" => Command::Iterm2Image(jetfish_image::parse_iterm2(body)?),
            code if let Some(color) = OscColor::parse(code) => match color {
                OscColor::SetDefault(target) => match *body.first()? {
                    b"?" => Query::DefaultColor(target).into(),
                    value => {
                        ColorCommand::SetDefault { target, rgb: vtty::osc_to_rgba_u32(value)? }
                            .into()
                    }
                },
                OscColor::ResetDefault(target) => ColorCommand::ResetDefault(target).into(),
                OscColor::SetHighlight(target) => ColorCommand::SetHighlight {
                    target,
                    rgb: vtty::osc_to_rgba_u32(body.first()?)?,
                }
                .into(),
                OscColor::ResetHighlight(target) => ColorCommand::ResetHighlight(target).into(),
            },
            _ => return None,
        };
        Some(cmd)
    }
}

/// Parses the byte slice at `index` as a `usize`, lossy UTF-8.
fn parse_num(params: &[&[u8]], index: usize) -> Option<usize> {
    params
        .get(index)
        .and_then(|v| CompactString::from_utf8(v).ok())
        .and_then(|s| s.parse::<usize>().ok())
}

/// The Xterm `OSC` color codes.
enum OscColor {
    /// `10`/`11`/`12`, set the default fg/bg/cursor.
    SetDefault(DefaultColor),
    /// `110`/`111`/`112`, reset the default fg/bg/cursor.
    ResetDefault(DefaultColor),
    /// `17`/`19`, set the selection highlight bg/fg.
    SetHighlight(DefaultColor),
    /// `117`/`119`, reset the selection highlight.
    ResetHighlight(DefaultColor),
}

impl OscColor {
    /// Maps an `OSC` color code to its command.
    #[must_use]
    const fn parse(code: &[u8]) -> Option<Self> {
        let color = match code {
            b"10" => Self::SetDefault(DefaultColor::Foreground),
            b"11" => Self::SetDefault(DefaultColor::Background),
            b"12" => Self::SetDefault(DefaultColor::Cursor),
            b"110" => Self::ResetDefault(DefaultColor::Foreground),
            b"111" => Self::ResetDefault(DefaultColor::Background),
            b"112" => Self::ResetDefault(DefaultColor::Cursor),
            b"17" => Self::SetHighlight(DefaultColor::Background),
            b"19" => Self::SetHighlight(DefaultColor::Foreground),
            b"117" => Self::ResetHighlight(DefaultColor::Background),
            b"119" => Self::ResetHighlight(DefaultColor::Foreground),
            _ => return None,
        };
        Some(color)
    }
}

impl OscCommand {
    /// Decodes `OSC 8`, hyperlink open/close.
    fn parse_hyperlink(body: &[&[u8]]) -> Option<Self> {
        // The first body param holds colon-separated `key=value` pairs; only
        // `id=` matters.
        let mut id = None;
        let uri = match body {
            // A single non-empty param is the bare URI, no `id=` section.
            [uri] => (!uri.is_empty()).then(|| CompactString::from_utf8_lossy(uri)),
            [pairs, rest @ ..] => {
                id = pairs
                    .split(|&b| b == b':')
                    .find_map(|pair| pair.strip_prefix(b"id=").filter(|v| !v.is_empty()))
                    .map(CompactString::from_utf8_lossy);
                let uri = rest.join(&b';');
                (!uri.is_empty()).then(|| CompactString::from_utf8_lossy(&uri))
            }
            [] => None,
        };
        // Empty URI with `id=` is invalid; only a bare `OSC 8;;` closes.
        if uri.is_none() && id.is_some() {
            return None;
        }
        Some(Self::SetHyperlink(uri.map(|uri| Hyperlink { uri, id })))
    }

    /// Decodes `OSC 9`, `ConEmu` tab title / progress, iTerm2 notification.
    fn parse_osc9(body: &[&[u8]]) -> Option<Self> {
        match body.first().copied()? {
            b"3" => Some(Self::SetTabTitle(body.get(1).map(|v| CompactString::from_utf8_lossy(v)))),
            b"4" => {
                let state = body.get(1).and_then(|v| v.first()).copied()?;
                let progress = match state {
                    b'0' => Progress::Indeterminate,
                    b'1' => {
                        let percent = body
                            .get(2)
                            .and_then(|v| CompactString::from_utf8(v).ok())
                            .and_then(|s| s.parse::<u8>().ok())
                            .unwrap_or(0)
                            .min(100);
                        Progress::Percent(percent)
                    }
                    b'2' => Progress::Done,
                    b'3' => Progress::Error,
                    _ => return None,
                };
                Some(Self::Progress(progress))
            }
            // ConEmu digit commands, `1/2/5/6/10/11/12` are ignored. A non-digit
            // first param is an iTerm2 notification.
            msg if !msg.is_empty() && !msg.iter().all(u8::is_ascii_digit) => {
                Some(Self::Notify(CompactString::from_utf8_lossy(msg)))
            }
            _ => None,
        }
    }
}

impl Command {
    /// Decodes `OSC 52`, clipboard copy/query, gated by the access policy.
    fn parse_osc52(body: &[&[u8]], osc52: Osc52) -> Option<Self> {
        // tmux, and other TUIs send an empty clipboard selector for the default
        // clipboard, `OSC 52 ;; <base64>`; xterm treats an empty Pc as `c`.
        let selector = match body.first().and_then(|v| v.first()) {
            Some(&sel) => sel,
            None => b'c',
        };
        if !matches!(selector, b'c' | b'p' | b's') {
            return None;
        }
        let payload = body.get(1)?;
        match payload == b"?" {
            true if osc52.allows_paste() => Some(Query::Clipboard(selector).into()),
            false if osc52.allows_copy() => {
                Some(OscCommand::SetClipboard(CompactString::from_utf8_lossy(payload)).into())
            }
            _ => None,
        }
    }
}

/// Returns the filesystem path of an `OSC 7` payload.
///
/// `file://host/path`, dropping the scheme/hostname and percent-decoding;
/// `None` for a non-`file` scheme.
#[cfg(feature = "std")]
#[must_use]
pub fn cwd_path(payload: &str) -> Option<std::path::PathBuf> {
    let rest = payload.strip_prefix("file://")?;
    let path = rest.find('/').map(|i| &rest[i..])?;
    Some(std::path::PathBuf::from(percent_decode(path.as_bytes())))
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::cwd_path;

    #[test]
    fn cwd_path_strips_scheme_and_host() {
        assert_eq!(cwd_path("file://host/path"), Some("/path".into()));
        assert_eq!(cwd_path("file://localhost/home/alice"), Some("/home/alice".into()));
        // Empty host, three slashes.
        assert_eq!(cwd_path("file:///home/user"), Some("/home/user".into()));
    }

    #[test]
    fn cwd_path_percent_decodes() {
        assert_eq!(cwd_path("file:///my%20dir"), Some("/my dir".into()));
    }

    #[test]
    fn cwd_path_rejects_non_file_and_pathless() {
        assert_eq!(cwd_path("http://host/path"), None);
        assert_eq!(cwd_path("file://"), None);
        assert_eq!(cwd_path("file://host"), None);
    }
}
