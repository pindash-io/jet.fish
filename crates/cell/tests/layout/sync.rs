// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport sync across a TUI exit.
//!
//! Raw line counts, blank rows, resize.

use jetfish_protocol::HashMap;

use super::*;

/// zi's makeSpace scrolls the prompt up by pushing trailing blank rows; the
/// exit must not trim them (that re-anchors the shell prompt back to the
/// bottom). The render range keeps the raw count while `post_tui` is set.
#[test]
fn view_range_keeps_makespace_blanks_across_tui_exit() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 24));
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..110 {
        parser.advance(&mut state, format!("l{i:03}\r\n").as_bytes());
    }
    parser.advance(&mut state, b"~\r\n\xce\xbb");
    for _ in 0..13 {
        parser.advance(&mut state, b"\n");
    }
    parser.advance(&mut state, b"\x1b[12A");
    state.flush();
    assert_eq!(state.line_count(), 125);
    assert_eq!(state.content_line_count(), 112);

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let width = cw * 12.0;
    let view_h = cell_h * 24.0;

    ct.0.extend.post_tui = true;
    let _ = ct.layout(width, 0.0, view_h);
    let held_start = ct.0.extend.view_start;

    ct.0.extend.post_tui = false;
    let _ = ct.layout(width, 0.0, view_h);
    let trimmed_start = ct.0.extend.view_start;

    assert_eq!(
        held_start,
        125 - 24,
        "post_tui must keep the makeSpace blanks"
    );
    assert_eq!(
        trimmed_start,
        113 - 24,
        "shell resume trims to the prompt but keeps the cursor's blank line"
    );
}

/// A height resize during the post-TUI hold must not rotate the makeSpace
/// blank rows above the cursor. `post_tui` keeps `set_rows_clip`.
#[test]
fn resize_keeps_cursor_anchored_across_tui_exit() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 24));
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..110 {
        parser.advance(&mut state, format!("l{i:03}\r\n").as_bytes());
    }
    parser.advance(&mut state, b"~\r\n\xce\xbb");
    for _ in 0..13 {
        parser.advance(&mut state, b"\n");
    }
    parser.advance(&mut state, b"\x1b[12A");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    ct.0.extend.post_tui = true;
    let cursor_before = ct.0.state.cursor_row();
    let lines_before = ct.0.state.line_count();

    ct.resize(glam::Vec2::new(cw * 12.0, cell_h * 34.0));

    assert_eq!(
        ct.0.state.cursor_row(),
        cursor_before,
        "post_tui resize must not rotate the cursor to the bottom"
    );
    assert_eq!(ct.0.state.line_count(), lines_before);
}

/// `raw_full_height` (the bottom-anchor `content_overflows` source) must use
/// the raw line count, so a TUI's `CSI J`-blanked list still overflows the
/// viewport and the box stays bottom-anchored. `full_height` (the scrollbar)
/// uses the trailing-blank-trimmed count.
#[test]
fn raw_full_height_counts_csi_j_blanked_rows() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"line1\r\nline2\r\n");
    // `CSI J` blanks the rows below the cursor with the pen attrs (width > 0).
    parser.advance(&mut state, b"\x1b[J");
    state.flush();

    let ct = test_term(
        state,
        U16Vec2::new(12, 5),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    assert!(
        ct.raw_full_height() > ct.full_height(),
        "raw_full_height must count the CSI-J-blanked rows"
    );
}

/// The full poll path (PTY bytes → `poll` debounce → layout) must re-shape a
/// partially SGR-7-inverted `...` into three periods: the user-facing path
/// pi exercises when its in-app selection redraws the screen.
#[test]
fn poll_path_breaks_the_inverse_dots_ligature() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });
    let width = 12.0 * cw;

    // Enter the alt screen and write `...`, then drive it through `poll`.
    tx.send(b"\x1b[?1049h...".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap(); // debounce elapsed → bumps layout_gen
    let before = layout_glyphs(&mut ct, width);
    let masks_before: Vec<_> = before
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(masks_before.len(), 1, "un-inverted `...` is one ligature");

    // pi redraws the line with its in-app selection: two inverted dots,
    // wrapped in DEC 2026 synchronized output + cursor move + erase line.
    tx.send(b"\x1b[?2026h\x1b[1;1H\x1b[2K\x1b[7m..\x1b[27m.\x1b[?2026l".to_vec())
        .unwrap();
    let _ = ct.poll().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap(); // debounce elapsed → bumps layout_gen
    let after = layout_glyphs(&mut ct, width);
    let masks_after: Vec<_> = after
        .iter()
        .filter(|g| is_outline(g) && g.size().y > 0.0)
        .collect();
    assert_eq!(
        masks_after.len(),
        2,
        "the poll path must re-shape the inverted `...` into `..` + `.`"
    );
}

/// The synchronized-output end (`CSI ?2026 l`) is the frame-complete
/// marker for the ALT screen: it must bump the layout immediately, not wait
/// out the debounce settle (the perceived lag when herdr syncs a scroll
/// redraw).
#[test]
fn sync_end_bumps_layout_immediately() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    state.flush();
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Open the sync frame + write one cell: the layout is pending but must
    // not bump yet (the sync is still open and the debounce hasn't elapsed).
    tx.send(b"\x1b[?2026hX".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "open sync must not bump");

    // Close the sync in the next chunk: this is the frame-complete edge and
    // must bump the layout immediately (no settle sleep).
    tx.send(b"\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "sync end must bump immediately");
}

/// A sync-less alt TUI (htop/btm) answers SIGWINCH with a clear+redraw
/// burst. The resize arms an implicit frame that brackets the burst like
/// `?2026h/l`: the burst must not bump until the quiet-gap settle closes the
/// frame (the blank clear is never rendered).
#[test]
fn alt_resize_burst_frames_like_sync() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    state.flush();
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // SIGWINCH to the alt screen arms the implicit frame.
    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(ct.framed_output_active(), "resize arms the implicit frame");

    // The clear + redraw burst: framed, so no layout bump yet.
    tx.send(b"\x1b[2J\x1b[2J".to_vec()).unwrap();
    tx.send(vec![b'X'; 128]).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        0,
        "the burst must not bump mid-frame"
    );

    // The quiet gap settles the frame and bumps once.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        1,
        "the settle closes the implicit frame"
    );
    assert!(
        !ct.framed_output_active(),
        "the frame ends after the settle"
    );
}

/// A `?2026` alt TUI (nvim) redraws on SIGWINCH, but the gap between the
/// resize and that redraw must still hold the frame: otherwise the
/// reflowed-but-stale grid is presented and nvim flashes between SIGWINCH
/// and its `?2026l`.
#[test]
fn sync_alt_resize_arms_the_implicit_frame() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    ct.0.extend.saw_sync = true;

    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(
        ct.framed_output_active(),
        "a sync TUI must arm the implicit frame during the resize gap"
    );
}

/// An ALT-screen TUI that used `?2026` must keep its sync status across a
/// non-sync banner (btop's "too small"), so later sync frames and the
/// resize frame-hold still detect it as sync.
#[test]
fn alt_sync_status_survives_a_non_sync_banner() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    state.flush();

    let (tx, rx) = mpsc::channel();
    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    ct.0.pty_rx = rx;

    // btop's normal redraw: a self-contained sync frame.
    tx.send(b"\x1b[?2026hX\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.extend.saw_sync, "the sync frame sets saw_sync");

    // btop's "too small" banner: no `?2026`.
    tx.send(b"\x1b[2Jtoo small".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(
        ct.0.extend.saw_sync,
        "a non-sync banner must not clear saw_sync"
    );

    // The resize arms the implicit frame, held until the next redraw lands.
    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(ct.framed_output_active(), "a sync TUI arms the frame");
}

/// A MAIN-screen TUI (fzf/zi) emits its erase and draw as two syncs.
///
/// The draw's `?2026 l` lands in its own chunk, and that split frame end must
/// bump immediately (the draw is the complete frame).
#[test]
fn main_screen_sync_end_bumps_immediately() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Open the sync frame + write one cell, then close it: the split sync
    // end (the `?2026 l` in its own chunk) is the fzf/zi draw's frame end
    // and must bump immediately.
    tx.send(b"\x1b[?2026hX".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "open sync must not bump");
    tx.send(b"\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        1,
        "main-screen split sync end must bump immediately"
    );
}

/// A self-contained sync (`?2026 h ... ?2026 l` in one chunk) is the fzf/zi
/// erase: it must not bump on the throttle, even once the throttle has
/// elapsed, otherwise the erase half-frame flickers before the draw.
#[test]
fn main_screen_self_contained_sync_waits_for_settle() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            // Point the throttle into the past so it would fire if the sync
            // gate did not suppress it.
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // The erase sync arrives as a single self-contained chunk.
    tx.send(b"\x1b[?2026h\x1b[2J\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        0,
        "self-contained sync must wait for the settle, not the throttle"
    );
}

/// The MAIN-screen fzf/zi draw (a large sync-framed chunk) is the complete
/// frame, so it bumps immediately even with the throttle suppressed: the
/// small erase sync waits, the large draw renders at once.
#[test]
fn main_screen_sync_draw_bumps_immediately() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // A large self-contained sync (the draw half) exceeds ECHO_BYTES, so it
    // classifies Streaming and must bump as a complete frame.
    let mut draw = b"\x1b[?2026h".to_vec();
    draw.extend(std::iter::repeat_n(b'X', 100));
    draw.extend(b"\x1b[?2026l");
    tx.send(draw).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        1,
        "the large sync draw must bump immediately"
    );
}

/// The ALT screen's whole redraw (`?2026h` + content + `?2026l` in one write)
/// lands in a single poll (`was_sync` is false). After recent data it bumps
/// immediately: a wheel-scroll burst must not wait out a settle that the
/// next redraw keeps resetting.
#[test]
fn alt_screen_self_contained_sync_bumps_immediately() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Enter the alt screen, then a self-contained sync (nvim's one write).
    tx.send(b"\x1b[?1049h".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    let mut frame = b"\x1b[?2026h".to_vec();
    frame.extend(std::iter::repeat_n(b'X', 100));
    frame.extend(b"\x1b[?2026l");
    tx.send(frame).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        1,
        "the alt-enter waits for the settle; the sync bumps immediately"
    );
}

/// yazi's navigation is a split pair: `?2026h`+list+clear+`?2026l`, then
/// `?2026h`+preview+`?2026l` ~14ms later. The pair must coalesce into one
/// bump after the settle: a per-frame bump flashes the clear half-frame.
#[test]
fn alt_screen_split_sync_pair_coalesces_into_one_bump() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Enter the alt screen (bumps once via the throttle on entry).
    tx.send(b"\x1b[?1049h".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    let base_gen = ct.layout_generation();

    // The list half arrives after a quiet gap (yazi navigation): the leading
    // clear is `QUIET_BEFORE`, so it settles instead of bumping.
    ct.0.last_data = std::time::Instant::now() - std::time::Duration::from_millis(100);
    let mut clear = b"\x1b[?2026h".to_vec();
    clear.extend(std::iter::repeat_n(b' ', 200));
    clear.extend(b"\x1b[?2026l");
    tx.send(clear).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        base_gen,
        "the clear half must not bump"
    );

    // The preview half, ~14ms later, not quiet-before, so it closes the pair
    // and bumps once (the clear + draw render together).
    let mut draw = b"\x1b[?2026h".to_vec();
    draw.extend(std::iter::repeat_n(b'X', 200));
    draw.extend(b"\x1b[?2026l");
    tx.send(draw).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        base_gen + 1,
        "the draw half closes the pair in one bump"
    );
}

/// An OSC 0/2 title chunk changes no cell, no cursor, and no buffer switch.
///
/// It must not arm the debounce and re-present the stale frame (the yazi
/// title flicker). The following content chunk still bumps.
#[test]
fn osc_title_does_not_bump_layout() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    tx.send(b"\x1b]2;Yazi: parley\x1b\\".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        0,
        "the title-only chunk must not bump"
    );

    tx.send(b"hello".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    // Interactive input coalesces on the settle: sleep it out, then poll.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "content still bumps");
}

/// The sync-framed gate must persist across the idle poll that follows a
/// self-contained sync. The per-poll `saw_sync` alone would clear the gate on
/// that no-data poll, letting the throttle render the clear half-frame (the
/// yazi frame-1 flicker). `extend.saw_sync` keeps the gate closed.
#[test]
fn alt_screen_sync_gate_persists_across_idle_polls() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(100),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Enter the alt screen (bumps once via the throttle on entry).
    tx.send(b"\x1b[?1049h".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    let base_gen = ct.layout_generation();

    // A self-contained sync after a quiet gap is `QUIET_BEFORE`: it settles
    // instead of bumping, so the sync gate stays armed.
    ct.0.last_data = std::time::Instant::now() - std::time::Duration::from_millis(100);
    let mut frame = b"\x1b[?2026h".to_vec();
    frame.extend(std::iter::repeat_n(b'X', 100));
    frame.extend(b"\x1b[?2026l");
    tx.send(frame).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        base_gen,
        "the sync frame must not bump"
    );

    // The throttle is armed (the last render is stale), but the following
    // no-data poll must not fire it: the sync gate persists via
    // `extend.saw_sync`.
    ct.0.extend.last_relayout = std::time::Instant::now() - std::time::Duration::from_millis(100);
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        base_gen,
        "the idle poll must not throttle-bump through the sync gate"
    );
}

/// A MAIN-screen TUI exit (`?2026h` + `?1000l` + `?2026l`) holds the anchor;
/// the shell's non-sync output (the prompt/spinner re-rendering in place, no
/// scroll) must release the hold so a later resize does not keep the bottom
/// glue (the gap).
#[test]
fn post_tui_holds_until_line_growth() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // The TUI exit: a self-contained sync restoring the mouse mode.
    tx.send(b"\x1b[?2026h\x1b[1A\r\x1b[J\x1b[?1000l\x1b[?2026l".to_vec())
        .unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.extend.post_tui, "the TUI exit holds the anchor");

    // A prompt/spinner re-render in place keeps the hold: the makeSpace
    // blanks stay so the view doesn't scroll back down.
    tx.send(b"hello".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.extend.post_tui, "in-place output keeps the hold");

    // A new line scrolls: the hold releases.
    tx.send(b"\r\n".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(!ct.0.extend.post_tui, "line growth releases the hold");
}

/// The MAIN-screen fzf/zi erase (a small self-contained sync) must not bump
/// on the settle either: the settle is gated by `!sync_framed`, so a slow
/// erase→draw gap does not render the erase half-frame.
#[test]
fn main_screen_sync_erase_does_not_bump_on_settle() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        // Point `last_data` into the past so the settle would fire if the
        // `!sync_framed` gate did not suppress it.
        last_data: std::time::Instant::now() - std::time::Duration::from_millis(100),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // The small self-contained erase sync (<= ECHO_BYTES) classifies
    // Interactive; with `sync_framed` set, neither the settle nor the
    // throttle may bump it.
    tx.send(b"\x1b[?2026h\x1b[2J\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        0,
        "the sync-framed erase must not bump on the settle"
    );
}

#[test]
fn viewport_start_line_matches_the_layout_viewport() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 24));
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..110 {
        parser.advance(&mut state, format!("l{i:03}\r\n").as_bytes());
    }
    parser.advance(&mut state, b"~\r\n\xce\xbb");
    for _ in 0..13 {
        parser.advance(&mut state, b"\n");
    }
    parser.advance(&mut state, b"\x1b[12A");
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let width = cw * 12.0;
    let view_h = cell_h * 24.0;

    // A sync TUI exit leaves makeSpace's trailing blank rows pinned; the
    // selection viewport must keep them while `post_tui` is set.
    ct.0.extend.post_tui = true;
    let _ = ct.layout(width, 0.0, view_h);
    assert_eq!(ct.viewport_start_line(0.0), ct.0.extend.view_start);

    // Once the shell resumes, the layout trims those blanks; the selection
    // viewport must trim them too, or a selection after scrolling up lands
    // on the wrong (older) line.
    ct.0.extend.post_tui = false;
    let _ = ct.layout(width, 0.0, view_h);
    assert_eq!(ct.viewport_start_line(0.0), ct.0.extend.view_start);

    // The same invariant holds after scrolling up two whole lines.
    let scroll = cell_h * 2.0;
    let _ = ct.layout(width, scroll, scroll + view_h);
    assert_eq!(ct.viewport_start_line(scroll), ct.0.extend.view_start);
}

/// A main-screen burst (shell echo + autosuggestion, a few ms apart) must
/// coalesce into one interactive frame, not render per chunk. The throttle
/// (frame-rate bound) fired before the settle and rendered the echo before
/// the suggestion arrived — the input flash at the bottom.
#[test]
fn main_screen_interactive_burst_coalesces_on_the_settle() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        extend: CellTermExtend {
            font_context: test_font_context(),
            layout_cx: jetfish_text::Raster::shared().layout_context(),
            resources: jetfish_text::Raster::shared().resources(),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: jetfish_text::Raster::shared().generation(),
            // Old enough that the old throttle branch would have fired on the
            // first chunk.
            last_relayout: std::time::Instant::now() - std::time::Duration::from_millis(50),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_term::ScrollbackArchive {
                db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_term::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    });

    // Echo chunk, then the autosuggestion chunk a few ms later.
    tx.send(b"echo".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    tx.send(b"suggestion".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        0,
        "the burst must not bump mid-burst"
    );

    // The interactive settle closes the burst and bumps once.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        1,
        "the two-chunk burst must coalesce into one frame"
    );
}

/// A cleared wrapped row (Ctrl+U) stays in the view, and its background is
/// materialized so the bottom glue stays on the grid: Backspace must not
/// scroll the view back down a row.
#[test]
fn cleared_wrapped_row_materializes_to_the_grid_bottom() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 24));
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..30 {
        parser.advance(&mut state, format!("l{i:03}\r\n").as_bytes());
    }
    // Cursor on the last content row, one blank (the cleared wrap) below it.
    parser.advance(&mut state, b"\x1b[A");
    state.flush();
    assert_eq!(state.cursor_row(), 29);
    assert_eq!(state.content_line_count(), 30);

    let mut ct = test_term(
        state,
        U16Vec2::new(12, 24),
        glam::Vec2::new(cw, cell_h),
        false,
    );
    let width = cw * 12.0;
    let glyphs = layout_glyphs(&mut ct, width);
    let bottom = glyphs
        .iter()
        .map(|g| g.pos().y + g.size().y)
        .fold(0.0_f32, f32::max);
    assert_eq!(
        bottom,
        24.0 * cell_h,
        "the kept blank row must reach the grid bottom"
    );
}
