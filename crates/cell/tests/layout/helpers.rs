// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Render-path tests for the cell terminal (layout, cursor, glyph rasterization).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};

use glam::U16Vec2;
use rayon::iter::ParallelIterator;

use vtty::{ColorId, CursorStyle, SgrFlags, UnderlineStyle};

use jetfish_cell::{CellScreen, CellTerm, CellTermExtend, PollSignals};
use jetfish_engine::{
    CellPoint, Geometry, GlyphPrimitive, Input, Lifecycle, PathPrimitive,
    PathShape, Primitive, Rendering, Selection,
};
use jetfish_protocol::{Grid, HashMap, Palette, Spans};
use jetfish_runtime::Term;
use jetfish_text::FontManager;
use jetfish_text::Raster;

use jetfish_cell::{
    block_cursor_outline, cell_bg_rect, cell_decoration_quads, cell_spans,
    shape_hash,
};

/// Serializes the tests that touch the process-wide shared glyph atlas
/// (`Raster::shared()` / `rasterize_and_build_gpu_glyphs`): they would
/// otherwise race on the global raster queue / atlas state.
pub(super) static ATLAS_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Load the test font and measure its cell metrics (`None` when the font
/// isn't installed: the test returns early).
/// The vendored Lilex Nerd Font Mono subset.
pub(super) const TEST_FONT: &[u8] = include_bytes!(
    "../../../../assets/fonts/lilex/LilexNerdFontMono-Regular.ttf"
);

pub(super) const TEST_FAMILY: &str = "Lilex Nerd Font Mono";

/// Whether `p` is an outline (alpha-mask) glyph.
pub(super) fn is_outline(p: &Primitive) -> bool {
    p.glyph().is_some_and(GlyphPrimitive::is_outline)
}

/// Whether `p` is a color or bitmap glyph.
pub(super) fn is_color_glyph(p: &Primitive) -> bool {
    p.glyph().is_some_and(|g| !g.is_outline())
}

/// Whether `p` is a solid rect.
pub(super) fn is_solid(p: &Primitive) -> bool {
    p.path().is_some_and(|p| p.shape == PathShape::Solid)
}

/// The glyph payload, for the assertions that read glyph fields.
pub(super) fn glyph(p: &Primitive) -> &GlyphPrimitive {
    p.glyph().expect("primitive is a glyph")
}

/// The shape payload, for the assertions that read rect fields.
pub(super) fn path(p: &Primitive) -> &PathPrimitive {
    p.path().expect("primitive is a path shape")
}

pub(super) fn test_font() -> Option<(f32, f32)> {
    let bytes = TEST_FONT;
    let fs = 14.0_f32 * 2.0;
    let cw = FontManager::monospace_advance(bytes, fs).max(1.0).ceil();
    let cell_h = FontManager::natural_line_height(bytes, fs).ceil();
    Some((cw, cell_h))
}

/// A fresh font context with the vendored test mono registered.
pub(super) fn test_font_context() -> parley::FontContext {
    let font_manager = FontManager::shared();
    let mut fc = font_manager.context();
    fc.collection.register_fonts(TEST_FONT.to_vec().into(), None);
    fc
}

/// Build a `CellTerm` on a fresh test state: the shared terminal font /
/// layout / atlas resources, a null PTY, no scrollback.
pub(super) fn test_term(
    mut state: CellScreen,
    grid: U16Vec2,
    cell_size: glam::Vec2,
    focused: bool,
) -> CellTerm {
    state.set_cell_size(cell_size.x as usize, cell_size.y as usize);
    state.set_cols(grid.x as usize);
    // `set_rows` reflows even when the height is unchanged, which would
    // re-anchor a prepared buffer; only resize when the state lacks rows.
    if state.0.shared.grid.y != grid.y as usize {
        state.set_rows(grid.y as usize);
    }
    let (_tx, rx) = mpsc::channel();
    let term = Term::<_, CellTermExtend> {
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
            layout_cx: Raster::shared().layout_context(),
            resources: Raster::shared().resources(),
            font: jetfish_protocol::Font {
                size: 14.0,
                scale_factor: 2.0,
                family: Some(TEST_FAMILY.into()),
                ..Default::default()
            },
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: [None, None, None, None, None, None, None, None],
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: jetfish_cell::ScrollbackArchive {
                db: Some(
                    jetfish_scrollback::ScrollbackLog::open_unique().unwrap(),
                ),
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: focused,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: jetfish_cell::SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            post_tui: false,
            frame_armed_at: None,
        },
    };
    CellTerm(term)
}

/// Rasterize a test line (`cell_spans` → parley layout → atlas) and
/// return the resolved glyphs + the measured cell width.
pub(super) fn rasterize_test_line(
    text: &str,
    spans: &Spans,
) -> (Vec<Primitive>, f32) {
    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context.collection.register_fonts(TEST_FONT.to_vec().into(), None);
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h =
        FontManager::measure_natural_line_height(Some(TEST_FAMILY), 28.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        text,
        (0, text.len()),
        spans,
        jetfish_protocol::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some(TEST_FAMILY.into()),
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &Palette::default(),
        None,
        &[],
        true,
    );
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(
        parley::Alignment::Start,
        parley::AlignmentOptions::default(),
    );
    let cell_w = FontManager::monospace_advance(bytes, 14.0 * 2.0).ceil();
    let res = Raster::shared().resources();
    let _ = jetfish_layout::rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        true,
        f32::MIN,
        f32::MAX,
        cell_w,
        text,
    );
    let _ = Raster::shared().drain();
    let (glyphs, _) = jetfish_layout::rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        false,
        f32::MIN,
        f32::MAX,
        cell_w,
        text,
    )
    .unwrap();
    (glyphs, cell_w)
}

/// Warm the atlas (the first layout enqueues missing glyphs), drain the
/// raster queue, then re-layout and return the resolved glyphs: the
/// two-pass warm-up every render test needs.
pub(super) fn layout_glyphs(
    ct: &mut CellTerm,
    width: f32,
) -> Arc<Vec<Primitive>> {
    let _ = ct.layout(width, 0.0, 1000.0).unwrap();
    let _ = Raster::shared().drain();
    ct.layout(width, 0.0, 1000.0).unwrap().0
}

/// Build the layout for `bytes` and return `(cell_w, glyphs)` where
/// `glyphs` is `(glyph_id, snapped_x, cells)`.
/// Type `input` into a fresh 20×1 test screen and flush it.
pub(super) fn type_test_screen(input: &[u8]) -> CellScreen {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, input);
    screen.flush();
    screen
}

/// Type `input` into a 1-row test screen and return its `cell_spans`
/// text + spans.
pub(super) fn type_cell_spans(input: &[u8]) -> (String, Spans) {
    let screen = type_test_screen(input);
    let cells = screen.visible_cells_at(0);
    let (text, spans, _) = cell_spans(&cells, &screen.styles, None, None);
    (text, spans)
}

pub(super) fn collect_mark_glyphs(bytes: &[u8]) -> (f32, Vec<(u32, f32, u8)>) {
    let (text, spans) = type_cell_spans(bytes);
    let font_bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context.collection.register_fonts(TEST_FONT.to_vec().into(), None);
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(
        Some(TEST_FAMILY),
        14.0 * 2.0,
    );
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_protocol::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some(TEST_FAMILY.into()),
            ..Default::default()
        },
        cell_h,
        [1.0; 4],
        [0.0; 4],
        &Palette::default(),
        None,
        &[],
        true,
    );
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(
        parley::Alignment::Start,
        parley::AlignmentOptions::default(),
    );
    let cell_w = FontManager::monospace_advance(font_bytes, 14.0 * 2.0).ceil();
    let runs = jetfish_layout::collect_glyph_runs(
        &layout,
        f32::MIN,
        f32::MAX,
        cell_w,
        &text,
    )
    .collect::<Vec<_>>()
    .into_iter()
    .filter_map(Result::ok)
    .collect::<Vec<_>>();
    let glyphs = runs
        .iter()
        .flat_map(|r| r.glyphs())
        .map(|g| (g.id, g.pos.x, g.cells))
        .collect();
    (cell_w, glyphs)
}

/// Build the Mask quads for a one-line input, returning
/// `(cell_w, [(pos.x, pos.y), …])` in glyph order (base first, mark
/// after). Goes through `build_runs_into` so the mark's quad y (the lift
/// correction) is what the tests compare.
pub(super) fn build_mark_quads(bytes: &[u8]) -> (f32, Vec<(f32, f32)>) {
    let (text, spans) = type_cell_spans(bytes);
    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    (
        cell_w,
        glyphs
            .iter()
            .filter(|g| is_outline(g))
            .map(|g| (g.pos().x, g.pos().y))
            .collect(),
    )
}
