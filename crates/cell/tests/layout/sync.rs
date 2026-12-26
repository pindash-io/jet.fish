// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport sync across a TUI exit.
//!
//! Raw line counts, blank rows, resize.

use jetfish_protocol::HashMap;

use super::*;

/// Exiting zi's makeSpace keeps the trailing blank rows, no re-anchor.
#[test]
fn view_range_keeps_makespace_blanks_across_tui_exit() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), false);
    let width = cw * 12.0;
    let view_h = cell_h * 24.0;

    ct.0.ext.resize.post_tui = true;
    let _ = ct.layout(width, 0.0, view_h);
    let held_start = ct.0.ext.view.start;

    ct.0.ext.resize.post_tui = false;
    let _ = ct.layout(width, 0.0, view_h);
    let trimmed_start = ct.0.ext.view.start;

    assert_eq!(held_start, 125 - 24, "post_tui must keep the makeSpace blanks");
    assert_eq!(
        trimmed_start,
        113 - 24,
        "shell resume trims to the prompt but keeps the cursor's blank line"
    );
}

/// Resize during the post-TUI hold keeps the blank rows in place.
#[test]
fn resize_keeps_cursor_anchored_across_tui_exit() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), false);
    ct.0.ext.resize.post_tui = true;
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

/// Bottom-anchor overflow uses the raw line count, not the trimmed count.
#[test]
fn raw_full_height_counts_csi_j_blanked_rows() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"line1\r\nline2\r\n");
    // `CSI J` blanks the rows below the cursor with the pen attrs, width > 0.
    parser.advance(&mut state, b"\x1b[J");
    state.flush();

    let ct = test_term(state, U16Vec2::new(12, 5), glam::Vec2::new(cw, cell_h), false);
    assert!(
        ct.raw_full_height() > ct.full_height(),
        "raw_full_height must count the CSI-J-blanked rows"
    );
}

/// The poll path re-shapes a partially inverted `...` into three periods.
#[test]
fn poll_path_breaks_the_inverse_dots_ligature() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });
    let width = 12.0 * cw;

    // Enter the alt screen and write `...`, then drive it through `poll`.
    tx.send(b"\x1b[?1049h...".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap(); // debounce elapsed: bumps layout_gen
    let before = layout_glyphs(&mut ct, width);
    let masks_before: Vec<_> =
        before.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(masks_before.len(), 1, "un-inverted `...` is one ligature");

    // pi's in-app selection: two inverted dots in `DEC 2026` sync.
    tx.send(b"\x1b[?2026h\x1b[1;1H\x1b[2K\x1b[7m..\x1b[27m.\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap(); // debounce elapsed: bumps layout_gen
    let after = layout_glyphs(&mut ct, width);
    let masks_after: Vec<_> = after.iter().filter(|g| is_outline(g) && g.size().y > 0.0).collect();
    assert_eq!(
        masks_after.len(),
        2,
        "the poll path must re-shape the inverted `...` into `..` + `.`"
    );
}

/// `?2026 l` bumps the alt-screen layout immediately, no debounce lag.
#[test]
fn sync_end_bumps_layout_immediately() {
    let _g = atlas_guard();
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
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // Open sync + write one cell: pending, not bumping yet.
    tx.send(b"\x1b[?2026hX".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "open sync must not bump");

    // Close sync: the frame-complete edge bumps immediately.
    tx.send(b"\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "sync end must bump immediately");
}

/// A resize brackets a sync-less TUI burst; the blank clear never renders.
#[test]
fn alt_resize_burst_frames_like_sync() {
    let _g = atlas_guard();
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
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // SIGWINCH to the alt screen arms the implicit frame.
    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(ct.framed_output_active(), "resize arms the implicit frame");

    // The clear + redraw burst: framed, so no layout bump yet.
    tx.send(b"\x1b[2J\x1b[2J".to_vec()).unwrap();
    tx.send(vec![b'X'; 128]).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "the burst must not bump mid-frame");

    // The quiet gap settles the frame and bumps once.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "the settle closes the implicit frame");
    assert!(!ct.framed_output_active(), "the frame ends after the settle");
}

/// The frame holds across the SIGWINCH-redraw gap, no nvim flash.
#[test]
fn sync_alt_resize_arms_the_implicit_frame() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    state.flush();

    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), true);
    ct.0.ext.resize.saw_sync = true;

    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(
        ct.framed_output_active(),
        "a sync TUI must arm the implicit frame during the resize gap"
    );
}

/// A TUI keeps its sync status across a non-sync banner.
#[test]
fn alt_sync_status_survives_a_non_sync_banner() {
    let _g = atlas_guard();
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
    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), true);
    ct.0.pty_rx = rx;

    // btop's normal redraw: a self-contained sync frame.
    tx.send(b"\x1b[?2026hX\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.ext.resize.saw_sync, "the sync frame sets saw_sync");

    // btop's "too small" banner: no `?2026`.
    tx.send(b"\x1b[2Jtoo small".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.ext.resize.saw_sync, "a non-sync banner must not clear saw_sync");

    // The resize arms the implicit frame, held until the next redraw lands.
    ct.resize(glam::Vec2::new(cw * 11.0, cell_h * 24.0));
    assert!(ct.framed_output_active(), "a sync TUI arms the frame");
}

/// A split frame end (`?2026 l`) bumps immediately.
#[test]
fn main_screen_sync_end_bumps_immediately() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // A split frame end (`?2026 l` in its own chunk) bumps immediately.
    tx.send(b"\x1b[?2026hX".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "open sync must not bump");
    tx.send(b"\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "main-screen split sync end must bump immediately");
}

/// A self-contained sync must not bump on the throttle (erase flicker).
#[test]
fn main_screen_self_contained_sync_waits_for_settle() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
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

/// A large sync-framed chunk bumps immediately; a small erase waits.
#[test]
fn main_screen_sync_draw_bumps_immediately() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // A large sync classifies Streaming and bumps as a complete frame.
    let mut draw = b"\x1b[?2026h".to_vec();
    draw.extend(std::iter::repeat_n(b'X', 100));
    draw.extend(b"\x1b[?2026l");
    tx.send(draw).unwrap();
    // Pin the gap so the burst classifies as streaming, not a quiet-gap echo.
    ct.0.last_data = std::time::Instant::now();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "the large sync draw must bump immediately");
}

/// A wheel-scroll burst bumps immediately, not waiting out the settle.
#[test]
fn alt_screen_self_contained_sync_bumps_immediately() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // Enter the alt screen, then a self-contained sync, nvim's one write.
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

/// yazi's split pair coalesces into one bump; no clear-flash.
#[test]
fn alt_screen_split_sync_pair_coalesces_into_one_bump() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // Enter the alt screen, bumps once via the throttle on entry.
    tx.send(b"\x1b[?1049h".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    let base_gen = ct.layout_generation();

    // The list half is `QUIET_BEFORE`, so it settles instead of bumping.
    ct.0.last_data = std::time::Instant::now() - std::time::Duration::from_millis(100);
    let mut clear = b"\x1b[?2026h".to_vec();
    clear.extend(std::iter::repeat_n(b' ', 200));
    clear.extend(b"\x1b[?2026l");
    tx.send(clear).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), base_gen, "the clear half must not bump");

    // The preview half closes the pair and bumps once, both halves together.
    let mut draw = b"\x1b[?2026h".to_vec();
    draw.extend(std::iter::repeat_n(b'X', 200));
    draw.extend(b"\x1b[?2026l");
    tx.send(draw).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), base_gen + 1, "the draw half closes the pair in one bump");
}

/// An `OSC 0/2` title chunk does not arm the debounce (no flicker).
#[test]
fn osc_title_does_not_bump_layout() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    tx.send(b"\x1b]2;Yazi: parley\x1b\\".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "the title-only chunk must not bump");

    tx.send(b"hello".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    // Interactive input coalesces on the settle: sleep it out, then poll.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "content still bumps");
}

/// The sync-framed gate persists across the following idle poll.
#[test]
fn alt_screen_sync_gate_persists_across_idle_polls() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // Enter the alt screen, bumps once via the throttle on entry.
    tx.send(b"\x1b[?1049h".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    let base_gen = ct.layout_generation();

    // A quiet-before sync settles instead of bumping, keeping the gate armed.
    ct.0.last_data = std::time::Instant::now() - std::time::Duration::from_millis(100);
    let mut frame = b"\x1b[?2026h".to_vec();
    frame.extend(std::iter::repeat_n(b'X', 100));
    frame.extend(b"\x1b[?2026l");
    tx.send(frame).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), base_gen, "the sync frame must not bump");

    // A no-data poll must not fire the armed throttle; the gate persists.
    ct.0.ext.shaping.last_relayout =
        std::time::Instant::now() - std::time::Duration::from_millis(100);
    let _ = ct.poll().unwrap();
    assert_eq!(
        ct.layout_generation(),
        base_gen,
        "the idle poll must not throttle-bump through the sync gate"
    );
}

/// Non-sync output after a TUI exit releases the anchor hold.
#[test]
fn post_tui_holds_until_line_growth() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // The TUI exit: a self-contained sync restoring the mouse mode.
    tx.send(b"\x1b[?2026h\x1b[1A\r\x1b[J\x1b[?1000l\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.ext.resize.post_tui, "the TUI exit holds the anchor");

    // An in-place re-render keeps the hold; the blanks stay put.
    tx.send(b"hello".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(ct.0.ext.resize.post_tui, "in-place output keeps the hold");

    // A new line scrolls: the hold releases.
    tx.send(b"\r\n".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert!(!ct.0.ext.resize.post_tui, "line growth releases the hold");
}

/// A small self-contained sync must not bump on the settle either.
#[test]
fn main_screen_sync_erase_does_not_bump_on_settle() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(1);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        // Point `last_data` into the past to expose the `!sync_framed` gate.
        last_data: std::time::Instant::now() - std::time::Duration::from_millis(100),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(AtomicBool::new(false)),
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // The small self-contained sync bumps on neither settle nor throttle.
    tx.send(b"\x1b[?2026h\x1b[2J\x1b[?2026l".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "the sync-framed erase must not bump on the settle");
}

#[test]
fn viewport_start_line_matches_the_layout_viewport() {
    let _g = atlas_guard();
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

    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), false);
    let width = cw * 12.0;
    let view_h = cell_h * 24.0;

    // The selection viewport keeps makeSpace's blanks while `post_tui` is set.
    ct.0.ext.resize.post_tui = true;
    let _ = ct.layout(width, 0.0, view_h);
    assert_eq!(ct.viewport_start_line(0.0), ct.0.ext.view.start);

    // The selection viewport trims trailing blanks like the layout does.
    ct.0.ext.resize.post_tui = false;
    let _ = ct.layout(width, 0.0, view_h);
    assert_eq!(ct.viewport_start_line(0.0), ct.0.ext.view.start);

    // The same invariant holds after scrolling up two whole lines.
    let scroll = cell_h * 2.0;
    let _ = ct.layout(width, scroll, scroll + view_h);
    assert_eq!(ct.viewport_start_line(scroll), ct.0.ext.view.start);
}

/// A shell echo + autosuggestion coalesce into one frame, no flash.
#[test]
fn main_screen_interactive_burst_coalesces_on_the_settle() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 0));
    state.set_rows(24);
    state.set_cell_size(cw as usize, cell_h as usize);
    let (tx, rx) = mpsc::channel();
    let mut ct = CellTerm(Term::<_, CellTermExt> {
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
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt {
            shaping: test_shaping(),
            scrollback: ScrollbackState {
                archive: jetfish_term::ScrollbackArchive {
                    db: Some(jetfish_scrollback::ScrollbackLog::open_unique().unwrap()),
                    line_count: 0,
                    disk_limit: i64::MAX,
                },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                post_tui: false,
                frame_armed_at: None,
            },
        },
    });

    // Echo chunk, then the autosuggestion chunk a few ms later.
    tx.send(b"echo".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    tx.send(b"suggestion".to_vec()).unwrap();
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 0, "the burst must not bump mid-burst");

    // The interactive settle closes the burst and bumps once.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _ = ct.poll().unwrap();
    assert_eq!(ct.layout_generation(), 1, "the two-chunk burst must coalesce into one frame");
}

/// Backspace must not scroll a cleared wrapped row back down.
#[test]
fn cleared_wrapped_row_materializes_to_the_grid_bottom() {
    let _g = atlas_guard();
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(12, 24));
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    for i in 0..30 {
        parser.advance(&mut state, format!("l{i:03}\r\n").as_bytes());
    }
    // Cursor on the last content row, one blank, the cleared wrap below it.
    parser.advance(&mut state, b"\x1b[A");
    state.flush();
    assert_eq!(state.cursor_row(), 29);
    assert_eq!(state.content_line_count(), 30);

    let mut ct = test_term(state, U16Vec2::new(12, 24), glam::Vec2::new(cw, cell_h), false);
    let width = cw * 12.0;
    let glyphs = layout_glyphs(&mut ct, width);
    let bottom = glyphs.iter().map(|g| g.pos().y + g.size().y).fold(0.0_f32, f32::max);
    assert_eq!(bottom, 24.0 * cell_h, "the kept blank row must reach the grid bottom");
}
