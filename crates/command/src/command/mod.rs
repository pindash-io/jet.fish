// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Semantic command layer between the byte parser and the grid.
//!
//! The `Perform` impl decodes dispatches into a [`Command`] and hands it to
//! [`crate::Apply::apply`]; related commands group into sub-enums ([`Move`],
//! [`Query`], [`ColorCommand`]).

use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_geometry::CursorPos;
use jetfish_protocol::{Hyperlink, Progress};
use smallvec::SmallVec;
pub use vtty::Sgr;
use vtty::{Charset, SgrFlags, TermFlags};

mod charset_marker;
mod codec;
mod csi;
mod dcs;
mod dispatch;
mod esc;
mod kitty_color;
mod osc;
mod sgr;
mod shell_prompt;

pub use charset_marker::CharsetMarker;
pub use codec::{DecodeSeq, EncodeSeq, Encoded};
pub use csi::{Csi, CsiCtx};
pub use dcs::Dcs;
pub use dispatch::{
    CsiHandler, EscHandler, Handler, OscHandler, apply_dcs_query, csi_param_0, csi_param_1,
    dcs_query_kind, dispatch_csi, dispatch_esc, dispatch_osc,
};
pub use esc::Esc;
pub use kitty_color::{KittyColorKey, KittyColorOp, apply as kitty_color_apply};
#[cfg(feature = "std")]
pub use osc::cwd_path;
pub use osc::{Osc, Osc52};
pub use sgr::{for_each_effect, resolve_color, resolve_spec};
pub use shell_prompt::ShellPrompt;

/// A semantic command decoded from an escape sequence.
///
/// Applied by [`Apply::apply`](crate::Apply::apply).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Cursor / line movement (cell coordinates already normalized).
    Move(Move),

    /// `ED` (`CSI Ps J`).
    ///
    /// 0 below, 1 above, 2 all, 3 scrollback (Erase mode).
    #[doc(alias = "ED")]
    EraseDisplay(u8),
    /// `EL` (`CSI Ps K`).
    ///
    /// 0 right, 1 left, 2 all (Erase mode).
    #[doc(alias = "EL")]
    EraseLine(u8),
    /// `DECSED` (`CSI ? Ps J`).
    ///
    /// Selective erase display (skips protected cells).
    #[doc(alias = "DECSED")]
    SelectiveEraseDisplay(u8),
    /// `DECSEL` (`CSI ? Ps K`).
    ///
    /// Selective erase line (skips protected cells).
    #[doc(alias = "DECSEL")]
    SelectiveEraseLine(u8),
    /// `DECSCA` (`CSI Ps " q`).
    ///
    /// 0 off, 1/2 protect subsequently printed chars.
    #[doc(alias = "DECSCA")]
    Decsca(u8),
    /// `DECSECH` (`CSI ? Ps X`).
    ///
    /// Selective erase chars (skips protected cells).
    #[doc(alias = "DECSECH")]
    SelectiveEraseChars(usize),

    /// `SGR` (`CSI ... m`).
    ///
    /// A raw attribute sequence (params + colon bitfield).
    #[doc(alias = "SGR")]
    Sgr(Sgr),
    /// Set/reset a mode (`CSI Ps h/l`).
    SetMode {
        /// The mode flags to set/reset.
        mode: TermFlags,
        /// `true` = set (sm), `false` = reset (rm).
        on: bool,
    },
    /// Sets or resets multiple modes.
    ///
    /// `CSI Ps;Ps h/l`, e.g. htop's `?1006;1000h` `SGR` + button tracking.
    /// Each mode applies independently.
    SetModes {
        /// The modes to set/reset, one per `CSI` parameter.
        modes: SmallVec<TermFlags, 4>,
        /// `true` = set (sm), `false` = reset (rm).
        on: bool,
    },
    /// Save the listed DEC private modes' states (`CSI ? Pm s`).
    SaveModes(Vec<i32>),
    /// Restore the saved mode states (`CSI ? Pm u`).
    RestoreModes(Vec<i32>),

    /// Scroll the region up `n` lines (`CSI Ps S`).
    #[doc(alias = "SU")]
    ScrollUp(usize),
    /// Scroll the region down `n` lines (`CSI Ps T`).
    #[doc(alias = "SD")]
    ScrollDown(usize),
    /// Set the scroll region (`CSI Ps;Ps r`).
    #[doc(alias = "DECSTBM")]
    SetScrollRegion {
        /// The top row (0-based, inclusive).
        top: usize,
        /// The bottom row (0-based, inclusive).
        bottom: usize,
    },
    /// Left/right margins (0-based, inclusive).
    ///
    /// `None` keeps the current margin (`DECSLRM`, `CSI Pl s` / `CSI ; Pr s`
    /// set only one side).
    #[doc(alias = "DECSLRM")]
    SetLeftRightMargins {
        /// The left margin column (0-based, inclusive), or keep.
        left: Option<usize>,
        /// The right margin column (0-based, inclusive), or keep.
        right: Option<usize>,
    },

    /// Set a tab stop at the cursor (`HTS`).
    #[doc(alias = "HTS")]
    TabSet,
    /// Clears a tab stop (`TBC`), `0` at the cursor and `3` all.
    #[doc(alias = "TBC")]
    TabClear(u8),
    /// `CTC` (`CSI Ps W`).
    ///
    /// 0/1 set, 2/3 clear current, 4 clear right, 5 clear all.
    #[doc(alias = "CTC")]
    TabControl(u8),
    /// `DECST8C` (`CSI ? 5 W`).
    ///
    /// Sets a tab stop every 8 columns.
    #[doc(alias = "DECST8C")]
    TabEvery8,
    /// Moves the cursor forward to the next tab stop (`CHT`).
    #[doc(alias = "CHT")]
    ForwardTab(usize),
    /// Moves the cursor backward to the previous tab stop (`CBT`).
    #[doc(alias = "CBT")]
    BackwardTab(usize),

    /// `DECALN` (`ESC # 8`).
    ///
    /// Screen alignment test (fill with 'E').
    #[doc(alias = "DECALN")]
    AlignmentTest,

    /// `ECH` (`CSI Ps X`).
    ///
    /// Erases `n` chars at the cursor.
    #[doc(alias = "ECH")]
    EraseChars(usize),
    /// Insert `n` blank chars (`CSI Ps @`).
    #[doc(alias = "ICH")]
    InsertChars(usize),
    /// Delete `n` chars (`CSI Ps P`).
    #[doc(alias = "DCH")]
    DeleteChars(usize),
    /// Insert `n` blank lines (`CSI Ps L`).
    #[doc(alias = "IL")]
    InsertLines(usize),
    /// Delete `n` lines (`CSI Ps M`).
    #[doc(alias = "DL")]
    DeleteLines(usize),
    /// Repeat the last graphic character (`REP`).
    #[doc(alias = "REP")]
    Repeat(usize),
    /// `SR` (`CSI Ps sp A`).
    ///
    /// Scrolls the region right, blanking the left.
    #[doc(alias = "SR")]
    ScrollRight(usize),
    /// `SL` (`CSI Ps sp @`).
    ///
    /// Scrolls the region left, blanking the right.
    #[doc(alias = "SL")]
    ScrollLeft(usize),
    /// DECIC (`CSI Ps ' }`).
    ///
    /// Inserts columns at the cursor in the region.
    #[doc(alias = "DECIC")]
    InsertColumns(usize),
    /// DECDC (`CSI Ps ' ~`).
    ///
    /// Deletes columns at the cursor in the region.
    #[doc(alias = "DECDC")]
    DeleteColumns(usize),

    /// Erase a rectangular area (spaces) (`CSI Pt;Pl;Pb;Pr $ z`).
    EraseRect {
        /// The top row (1-based, inclusive).
        top: usize,
        /// The left column (1-based, inclusive).
        left: usize,
        /// The bottom row (1-based, inclusive).
        bottom: usize,
        /// The right column (1-based, inclusive).
        right: usize,
    },
    /// `DECFRA` (`CSI Pch;Pt;Pl;Pb;Pr $ x`).
    ///
    /// Fills a rectangular area with `ch`.
    #[doc(alias = "DECFRA")]
    FillRect {
        /// The fill character.
        ch: char,
        /// The top row (1-based, inclusive).
        top: usize,
        /// The left column (1-based, inclusive).
        left: usize,
        /// The bottom row (1-based, inclusive).
        bottom: usize,
        /// The right column (1-based, inclusive).
        right: usize,
    },
    /// DECCRA (`CSI Pt;Pl;Pb;Pr;Pp $ v`).
    ///
    /// Copies a rectangular area. Parsed, but a same-page copy is a no-op.
    #[doc(alias = "DECCRA")]
    CopyRect {
        /// The top row (1-based, inclusive).
        top: usize,
        /// The left column (1-based, inclusive).
        left: usize,
        /// The bottom row (1-based, inclusive).
        bottom: usize,
        /// The right column (1-based, inclusive).
        right: usize,
        /// The source page (0 = current, 1/2 = alternate pages).
        page: i32,
    },
    /// Changes or reverses attributes in a rectangle.
    ///
    /// `DECCARA` / `DECRARA` (`CSI Pt;Pl;Pb;Pr;Ps... $ r` / `$ t`), 1-based
    /// and inclusive. Touches bold/underline/blink/reverse.
    #[doc(alias = "DECCARA")]
    #[doc(alias = "DECRARA")]
    ChangeRectAttrs {
        /// The top row (1-based, inclusive).
        top: usize,
        /// The left column (1-based, inclusive).
        left: usize,
        /// The bottom row (1-based, inclusive).
        bottom: usize,
        /// The right column (1-based, inclusive).
        right: usize,
        /// `true` = `DECCARA` (set to `value`), `false` = `DECRARA` (toggle).
        set: bool,
        /// The mask of the four `DECCARA`/`DECRARA` attributes to touch.
        ///
        /// Bold/underline/blink/reverse as [`SgrFlags`] bits.
        mask: SgrFlags,
        /// The values to set (only `mask` bits matter; ignored when toggling).
        value: SgrFlags,
    },

    /// Save the cursor (`ESC 7`).
    #[doc(alias = "DECSC")]
    SaveCursor,
    /// Saves the cursor (`CSI s` with no parameters).
    ///
    /// Ambiguous with `DECSLRM`: when `DECLRMM` (`?69`) is on, `CSI s` sets
    /// the full-width margins instead.
    AnsiSaveCursor,
    /// Restore the cursor (`ESC 8`).
    #[doc(alias = "DECRC")]
    RestoreCursor,
    /// XTPUSHCOLORS (`CSI #P`).
    ///
    /// Pushes the current `SGR` colors on a stack.
    #[doc(alias = "XTPUSHCOLORS")]
    PushColors,
    /// XTPOPCOLORS (`CSI #Q`).
    ///
    /// Pops the `SGR` colors from the stack.
    #[doc(alias = "XTPOPCOLORS")]
    PopColors,
    /// Report the color-stack depth (`CSI #R`).
    #[doc(alias = "XTPREPORTCOLORS")]
    ReportColors,
    /// Application keypad mode (DECKPAM / DECPNM (`ESC =` / `ESC >`)).
    SetKeypad(bool),
    /// Sets the character path (`CSI Ps sp k`).
    ///
    /// 0 default, 1 LTR, 2 RTL. The update-mode parameter is accepted and
    /// discarded, since rendering is LTR-only.
    Scp(u8),

    /// Charset designation (`ESC ( 0`). `g` is the g-set index (0..=3).
    CharsetDesignate {
        /// The G-set to designate (0..=3).
        g: usize,
        /// The charset to assign.
        charset: Charset,
    },
    /// The GL locking shift (ECMA-35 LS0/LS1/LS2/LS3).
    ///
    /// `Si` (0), `so` (1), `ESC n` (2), `ESC o` (3): which g-set the GL
    /// (0x21..=0x7e) bytes invoke.
    LockingShift(u8),

    /// Full reset, content cleared (`RIS`).
    #[doc(alias = "RIS")]
    Reset,
    /// Soft reset, content kept (`DECSTR`).
    #[doc(alias = "DECSTR")]
    SoftReset,

    /// A query that produces a `pending_reply`.
    Query(Query),

    /// Set the cursor shape (`CSI Ps sp q`).
    CursorShape(i32),
    /// `XTerm` modifyOtherKeys mode (`CSI >4;1m` / `CSI >4;0m`).
    #[doc(alias = "modifyOtherKeys")]
    ModifyOtherKeys(u8),
    /// XTITLEMODES (`CSI > Ps t`).
    ///
    /// 0 = hex, 1 = UTF-8, 2 = unconditional UTF-8.
    #[doc(alias = "XTITLEMODES")]
    SetTitleMode(u8),
    /// An `OSC` sequence, as catalogued by [vtdn.dev].
    ///
    /// [vtdn.dev]: https://vtdn.dev/
    Osc(OscCommand),

    // Keyboard & input.
    /// Kitty keyboard push flags (`CSI > flags u`).
    KittyKeyboardPush(u8),
    /// Kitty progressive enhancement (set flags).
    ///
    /// `CSI = flags ; mode u`: `mode` 1 = assign all, 2 = set specified (OR),
    /// 3 = clear specified (and-not), per the kitty keyboard protocol.
    KittyKeyboardSet {
        /// The kitty keyboard flag bitmask to apply.
        flags: u8,
        /// The mode that applies `flags`.
        ///
        /// 1 assign, 2 OR, 3 and-not.
        mode: u8,
    },
    /// Kitty keyboard pop n levels (`CSI < n u`).
    KittyKeyboardPop(usize),

    // Graphics protocols.
    /// A kitty graphics image (header + decoded payload) (DCS q / APC _G).
    #[cfg(feature = "kitty")]
    KittyImage(jetfish_image::KittyImage),
    /// An iTerm2 inline image (decoded base64 bytes) (`OSC` 1337;File=...).
    #[cfg(feature = "iterm2")]
    Iterm2Image(jetfish_image::Iterm2Image),

    /// The window manipulation commands, as catalogued by [vtdn.dev].
    ///
    /// [vtdn.dev]: https://vtdn.dev/
    Window(WindowCommand),
}

/// The cursor and line movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// `CUP` / `HVP` (`CSI r ; c H` / `CSI r ; c f`). `0-based (col, row)`.
    #[doc(alias = "CUP")]
    #[doc(alias = "HVP")]
    To(CursorPos),
    /// `CUU` (`CSI Ps A`).
    ///
    /// Up, stops at the scroll-region top.
    #[doc(alias = "CUU")]
    Up(usize),
    /// `CUD` (`CSI Ps B`).
    ///
    /// Down, stops at the scroll-region bottom.
    #[doc(alias = "CUD")]
    Down(usize),
    /// Right (`CUF` / HPR (`CSI Ps C` / `CSI Ps a`)).
    #[doc(alias = "CUF")]
    #[doc(alias = "HPR")]
    Right(usize),
    /// Left (`CSI Ps D`).
    #[doc(alias = "CUB")]
    Left(usize),
    /// Column (`CSI Ps G`).
    #[doc(alias = "CHA")]
    Col(usize),
    /// Row (`CSI Ps d`).
    #[doc(alias = "VPA")]
    Row(usize),
    /// CNL (`CSI Ps E`).
    ///
    /// Next line (column 0, n lines down).
    #[doc(alias = "CNL")]
    NextLine(usize),
    /// CPL (`CSI Ps F`).
    ///
    /// Previous line (column 0, n lines up).
    #[doc(alias = "CPL")]
    PrevLine(usize),
    /// `NEL` (`ESC E`).
    ///
    /// Carriage return + line feed (scrolls at the bottom).
    #[doc(alias = "NEL")]
    NewLine,
    /// Indexes, moving down while keeping the column (`ESC D`).
    #[doc(alias = "IND")]
    Index,
    /// `RI` (`ESC M`).
    ///
    /// Moves up one line, keeping the column.
    #[doc(alias = "RI")]
    ReverseIndex,
}

/// A query that produces a `pending_reply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// Device status report (`CSI Ps n`).
    #[doc(alias = "DSR")]
    DeviceStatus(u8),
    /// DECXCPR (`CSI ? 6 n`).
    ///
    /// Extended cursor position report (`CSI ?r;cR`).
    #[doc(alias = "DECXCPR")]
    ExtendedCursorPosition,
    /// Device attributes (`DA` (`CSI c` / `CSI > c`)).
    #[doc(alias = "DA")]
    DeviceAttrs(u8),
    /// Report a mode's state (`DECRQM` (`CSI Ps$p` / `CSI ?Ps$p`)).
    #[doc(alias = "DECRQM")]
    Mode {
        /// The mode number to query.
        param: i32,
        /// `true` for the private (`?`) form.
        private: bool,
    },
    /// Report a setting (`DCS $ q <setting> st`).
    #[doc(alias = "DECRQSS")]
    Setting(Vec<u8>),
    /// Report a terminfo capability (`DCS + q <hex cap> st`).
    #[doc(alias = "XTGETTCAP")]
    Termcap(Vec<u8>),
    /// Report the version (`CSI > q`).
    #[doc(alias = "XTVERSION")]
    Version,
    /// Report the active flags (`CSI ? u`).
    KittyKeyboard,
    /// Report the mode (`CSI ? 4 m`).
    #[doc(alias = "modifyOtherKeys")]
    ModifyOtherKeys,
    /// Report window/text-area size (`CSI 14/16/18 t`).
    WindowSize {
        /// The report code (14 = pixels, 16 = cells, 18 = chars).
        reply_code: u8,
    },
    /// XTWINOPS (`CSI 13 t`).
    ///
    /// Reports the window position in pixels.
    #[doc(alias = "XTWINOPS")]
    WindowPosition,
    /// XTWINOPS (`CSI 11 t`).
    ///
    /// Reports the window state (1 = normal).
    #[doc(alias = "XTWINOPS")]
    WindowState,
    /// Default-color query (`OSC` 10/11/12 `?`).
    DefaultColor(DefaultColor),
    /// Palette-entry color query (`OSC` 4 `?`).
    PaletteColor(usize),
    /// Color-scheme report query (xtcolormod) (`CSI ?996n`).
    #[doc(alias = "xtcolormod")]
    ColorScheme,
    /// Clipboard read query (selector `c`/`p`/`s`) (`OSC` 52 `?`).
    Clipboard(u8),
    /// Checksums a rectangular area, (`CSI Pi;Pg;Pt;Pl;Pb;Pr * y`).
    /// 1-based inclusive, without carrying the page number.
    ///
    /// This is an exfiltration oracle, since one cell at a time reads the screen
    /// back. The real checksum is reported for conformance, unlike a dummy reply.
    #[doc(alias = "DECRQCRA")]
    ChecksumRect {
        /// The request id, echoed verbatim in the reply.
        id: i32,
        /// The top row (1-based, inclusive).
        top: usize,
        /// The left column (1-based, inclusive).
        left: usize,
        /// The bottom row (1-based, inclusive).
        bottom: usize,
        /// The right column (1-based, inclusive).
        right: usize,
    },
}

/// The default color target for `OSC` 10/11/12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum DefaultColor {
    /// Default foreground (`OSC 10`).
    Foreground,
    /// Default background (`OSC 11`).
    Background,
    /// Default cursor color (`OSC 12`).
    Cursor,
}

impl DefaultColor {
    /// `OSC` code that sets this default color (10/11/12).
    #[must_use]
    pub const fn as_set(self) -> u16 {
        match self {
            Self::Foreground => 10,
            Self::Background => 11,
            Self::Cursor => 12,
        }
    }

    /// The `OSC` code that resets this default color.
    ///
    /// A byte string the codec passes straight to the `OSC` params
    /// (110/111/112).
    #[must_use]
    pub const fn as_reset(self) -> &'static [u8] {
        match self {
            Self::Foreground => b"110",
            Self::Background => b"111",
            Self::Cursor => b"112",
        }
    }

    /// The `OSC` code that sets this color's highlight.
    ///
    /// 17 = background, 19 = foreground. The cursor has no highlight and
    /// reuses 12.
    #[must_use]
    pub const fn as_highlight_set(self) -> u16 {
        match self {
            Self::Background => 17,
            Self::Foreground => 19,
            // Unreachable from decode (`OSC` 17/19 only); kept total.
            Self::Cursor => 12,
        }
    }

    /// The `OSC` code that resets this color's highlight.
    ///
    /// A byte string (117/119). The cursor has no highlight and reuses 112.
    #[must_use]
    pub const fn as_highlight_reset(self) -> &'static [u8] {
        match self {
            Self::Background => b"117",
            Self::Foreground => b"119",
            Self::Cursor => b"112",
        }
    }
}

/// A color mutation.
///
/// Groups the `OSC` commands under [`OscCommand::Color`]
/// (`OSC` 4/10/11/12/17/19/104/110-112/117/119).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorCommand {
    /// Set a default color (`OSC` 10/11/12).
    SetDefault {
        /// The default target (fg/bg/cursor).
        target: DefaultColor,
        /// The `0xRRGGBBAA` color.
        rgb: u32,
    },
    /// Reset a default color (`OSC` 110/111/112).
    ResetDefault(DefaultColor),
    /// `OSC` 17 (highlight background) / `OSC` 19 (highlight foreground).
    SetHighlight {
        /// The highlight color target (bg/fg).
        target: DefaultColor,
        /// The `0xRRGGBBAA` color.
        rgb: u32,
    },
    /// `OSC` 117 (highlight background) / `OSC` 119 (highlight foreground).
    ResetHighlight(DefaultColor),
    /// Set a palette entry (`OSC` 4).
    SetPalette {
        /// The palette index (0..=255).
        index: usize,
        /// The `0xRRGGBBAA` color.
        rgb: u32,
    },
    /// Set several palette entries (Gogh/WezTerm multi-entry form) (`OSC` 4).
    SetPaletteBatch(Vec<(usize, u32)>),
    /// Reset palette entries (`None` = all) (`OSC` 104).
    ResetPalette(Option<usize>),
}

/// `OSC` sequences, as catalogued by [vtdn.dev].
///
/// [vtdn.dev]: https://vtdn.dev/
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OscCommand {
    /// Set the window title (`OSC` 0/1/2).
    SetTitle(CompactString),
    /// Store a base64 payload in the clipboard (`OSC` 52).
    SetClipboard(CompactString),
    /// `ConEmu` / Windows Terminal progress (`OSC 9;4;state[;percent]`).
    Progress(Progress),
    /// `ConEmu` tab title (`OSC 9;3;<title>` set, `OSC 9;3` reset).
    SetTabTitle(Option<CompactString>),
    /// A desktop notification request (`OSC` 9 / `OSC` 777).
    Notify(CompactString),
    /// Open/close a hyperlink (`Some` = open, `None` = close) (`OSC` 8).
    SetHyperlink(Option<Hyperlink>),
    /// Report the current working directory (`OSC` 7).
    SetCwd(CompactString),
    /// Shell-integration marker (action + options) (`OSC` 133).
    ShellIntegration(ShellPrompt),
    /// Color mutation (`OSC` 4/5/6/10/11/12/17/19/104/110-117).
    Color(ColorCommand),
    /// `OSC` 99 / `OSC` 777.
    ///
    /// A desktop notification request (kitty / urxvt).
    Notification(crate::notification::Notification),
    /// Set the mouse cursor icon name (`OSC` 22).
    MouseCursor(CompactString),
    /// Set the text cursor shape (`CursorShape=N`) (`OSC` 50).
    CursorShape(i32),
    /// Queries, sets and resets colors by key (`OSC` 21, the Kitty Color Protocol).
    KittyColor(Vec<KittyColorOp>),
}

/// The window manipulation commands, as catalogued by [vtdn.dev].
///
/// [vtdn.dev]: https://vtdn.dev/
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    /// The app requests a resize to `rows`x`cols` cells (`CSI 8;rows;cols t`).
    ResizeTextArea {
        /// The requested row count.
        rows: usize,
        /// The requested column count.
        cols: usize,
    },
    /// Push the current window title onto the stack (`CSI 22 t`).
    PushTitle,
    /// Pop and restore the window title (`CSI 23 t`).
    PopTitle,
}

impl From<OscCommand> for Command {
    #[inline]
    fn from(value: OscCommand) -> Self {
        Self::Osc(value)
    }
}

impl From<WindowCommand> for Command {
    #[inline]
    fn from(value: WindowCommand) -> Self {
        Self::Window(value)
    }
}

impl From<Move> for Command {
    #[inline]
    fn from(value: Move) -> Self {
        Self::Move(value)
    }
}

impl From<Query> for Command {
    #[inline]
    fn from(value: Query) -> Self {
        Self::Query(value)
    }
}

impl From<ColorCommand> for Command {
    #[inline]
    fn from(value: ColorCommand) -> Self {
        Self::Osc(OscCommand::Color(value))
    }
}
