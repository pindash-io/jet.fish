// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Render-path tests for the cell terminal, layout, cursor, glyph rasterization.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use glam::U16Vec2;
use jetfish_cell::CellScreen;
use jetfish_color::Palette;
use jetfish_engine::{
    CellPoint, Display, Geometry, GlyphBatch, Host, Input, Lifecycle, Rendering, Selection,
    SelectionState, Theme,
};
use jetfish_geometry::Grid;
use jetfish_primitive::{GlyphPrimitive, PathPrimitive, PathShape, Primitive};
use jetfish_protocol::{HashMap, HashSet, Spans};
use jetfish_runtime::Term;
use jetfish_term::{
    CellTerm, CellTermExt, PointerState, PollSignals, ResizeState, ScrollbackState, ShapingState,
    ViewState, block_cursor_outline, cell_bg_rect, cell_decoration_quads, cell_spans, shape_hash,
};
use jetfish_text::{FontManager, Raster};
use rayon::iter::ParallelIterator;
use vtty::{ColorId, CursorStyle, SgrFlags, UnderlineStyle};

/// Serializes tests that touch the shared glyph atlas / raster queue.
pub(super) static ATLAS_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Acquires [`ATLAS_TEST_LOCK`] and drains the raster queue on drop.
#[must_use]
pub(super) fn atlas_guard()
-> std::mem::DropGuard<std::sync::MutexGuard<'static, ()>, fn(std::sync::MutexGuard<'static, ()>)> {
    let guard = ATLAS_TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::DropGuard::new(guard, |_guard| {
        let _ = Raster::shared().drain(1);
    })
}

/// Registry of families already registered into the shared collection.
fn registered_fonts() -> &'static Mutex<HashSet<String>> {
    static REGISTERED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    REGISTERED.get_or_init(|| Mutex::new(HashSet::default()))
}

/// Registers `family` once, `false` when not installed.
pub(super) fn register_font(family: &str) -> bool {
    let mut registered = registered_fonts().lock().unwrap();
    if registered.contains(family) {
        return true;
    }
    let Some(blob) = FontManager::font_data(family) else {
        return false;
    };
    FontManager::shared().context().collection.register_fonts(blob, None);
    registered.insert(family.to_string());
    true
}

/// Loads the test font and returns its cell metrics, `None` if absent.
pub(super) const TEST_FONT: &[u8] =
    include_bytes!("../../../../assets/fonts/lilex/LilexNerdFontMono-Regular-subset.ttf");

pub(super) const TEST_FAMILY: &str = "Lilex Nerd Font Mono";

/// The vendored CJK subset (Noto Sans CJK SC).
pub(super) const CJK_FONT: &[u8] =
    include_bytes!("../../../../assets/fonts/noto_cjk/NotoSansCJKsc-Regular-subset.otf");
/// The vendored color-emoji subset (Noto Color Emoji).
pub(super) const EMOJI_FONT: &[u8] =
    include_bytes!("../../../../assets/fonts/noto_emoji/NotoColorEmoji-subset.ttf");
/// The vendored Noto Sans subset (combining marks + superscripts).
pub(super) const SANS_FONT: &[u8] =
    include_bytes!("../../../../assets/fonts/noto_sans/NotoSans-Regular-subset.ttf");

/// Registers the vendored blobs once and appends them to monospace fallback.
pub(super) fn register_test_font() {
    let mut registered = registered_fonts().lock().unwrap();
    if registered.contains(TEST_FAMILY) {
        return;
    }
    let mut context = FontManager::shared().context();
    let mut families = Vec::new();
    for blob in [TEST_FONT, CJK_FONT, EMOJI_FONT, SANS_FONT] {
        for (id, _) in context.collection.register_fonts(blob.to_vec().into(), None) {
            families.push(id);
        }
    }
    context
        .collection
        .append_generic_families(parley::fontique::GenericFamily::Monospace, families.into_iter());
    registered.insert(TEST_FAMILY.to_string());
}

/// Returns `true` if `p` is an outline, alpha-mask glyph.
pub(super) fn is_outline(p: &Primitive) -> bool {
    p.glyph().is_some_and(GlyphPrimitive::is_outline)
}

/// Collects outline glyphs `(cell_col, pos.x, size.x)` in cell order.
pub(super) fn outline_shapes(glyphs: &[Primitive]) -> Vec<(u32, f32, f32)> {
    let mut shapes: Vec<(u32, f32, f32)> = glyphs
        .iter()
        .filter_map(|p| p.glyph())
        .filter(|g| g.is_outline())
        .map(|g| (g.cell_col, g.pos.x, g.size.x))
        .collect();
    shapes.sort_by_key(|(col, x, w)| (*col, x.to_bits(), w.to_bits()));
    shapes
}

/// Returns `true` if `p` is a color or bitmap glyph.
pub(super) fn is_color_glyph(p: &Primitive) -> bool {
    p.glyph().is_some_and(|g| !g.is_outline())
}

/// True if `p` is a solid rect (bg, underline, cursor), not curly.
pub(super) fn is_solid(p: &Primitive) -> bool {
    p.path().is_some_and(|p| p.shape.kind() == 0)
}

/// Returns the glyph payload, for the assertions that read glyph fields.
#[track_caller]
pub(super) const fn glyph(p: &Primitive) -> &GlyphPrimitive {
    p.glyph().expect("primitive is a glyph")
}

/// Returns the shape payload, for the assertions that read rect fields.
#[track_caller]
pub(super) const fn path(p: &Primitive) -> &PathPrimitive {
    p.path().expect("primitive is a path shape")
}

/// Returns the test font's cell metrics, `cw`, `cell_h`.
pub(super) fn test_font() -> Option<(f32, f32)> {
    let bytes = TEST_FONT;
    let fs = 14.0_f32 * 2.0;
    let cw = FontManager::monospace_advance(bytes, fs).max(1.0).ceil();
    let cell_h = FontManager::natural_line_height(bytes, fs).ceil();
    Some((cw, cell_h))
}

/// Creates a fresh font context with the vendored test mono registered.
pub(super) fn test_font_context() -> parley::FontContext {
    register_test_font();
    FontManager::shared().context()
}

/// A fresh `ShapingState` with the vendored test font registered.
pub(super) fn test_shaping() -> ShapingState {
    ShapingState::new(
        Raster::shared().resources(),
        test_font_context(),
        Raster::shared().layout_context(),
        jetfish_geometry::Font {
            size: 14.0,
            scale_factor: 2.0,
            family: Some(TEST_FAMILY.into()),
            ..Default::default()
        },
    )
}

/// Builds a `CellTerm` on fresh state with shared resources.
pub(super) fn test_term(
    mut state: CellScreen,
    grid: U16Vec2,
    cell_size: glam::Vec2,
    focused: bool,
) -> CellTerm {
    state.set_cell_size(cell_size.x as usize, cell_size.y as usize);
    state.set_cols(grid.x as usize);
    // Only resize when the state lacks rows; `set_rows` re-anchors.
    if state.0.shared.grid.y != grid.y as usize {
        state.set_rows(grid.y as usize);
    }
    let (_tx, rx) = mpsc::channel();
    let term = Term::<_, CellTermExt> {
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
            view: ViewState { start: 0, activated: focused },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: jetfish_term::SelectionState::default(),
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
    };
    CellTerm(term)
}

/// Rasterizes a test line, returning the glyphs plus the cell width.
pub(super) fn rasterize_test_line(text: &str, spans: &Spans) -> (Vec<Primitive>, f32) {
    let bytes = TEST_FONT;
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    register_test_font();
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 28.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        text,
        (0, text.len()),
        spans,
        jetfish_geometry::Font {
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
    layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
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
    let _ = Raster::shared().drain(1);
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

/// Warm-up: enqueue, drain, then re-layout and return the glyphs.
pub(super) fn layout_glyphs(ct: &mut CellTerm, width: f32) -> Arc<Vec<Primitive>> {
    let _ = ct.layout(width, 0.0, 1000.0).unwrap();
    let _ = Raster::shared().drain(1);
    ct.layout(width, 0.0, 1000.0).unwrap().glyphs
}

/// Asserts `glyphs` match `baseline` glyph-by-glyph, reporting the cell.
pub(super) fn assert_glyphs_match(
    baseline: &[(u32, f32, f32)],
    glyphs: &[(u32, f32, f32)],
    ctx: &str,
) {
    assert_eq!(glyphs.len(), baseline.len(), "{ctx}: glyph count changed");
    for (i, (a, b)) in baseline.iter().zip(glyphs).enumerate() {
        if a.0 != b.0 || a.1.to_bits() != b.1.to_bits() || a.2.to_bits() != b.2.to_bits() {
            panic!("{ctx}: glyph {i} changed {a:?} -> {b:?}");
        }
    }
}

/// Types `input` into a fresh `20x1` test screen and flushes it.
pub(super) fn type_test_screen(input: &[u8]) -> CellScreen {
    let mut screen = CellScreen::new(Grid::new(20, 0));
    screen.set_rows(1);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut screen, input);
    screen.flush();
    screen
}

/// Types `input` into a 1-row screen, returning its text + spans.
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
    register_test_font();
    let mut layout_cx: parley::LayoutContext<jetfish_text::ColorBrush> =
        parley::LayoutContext::new();
    let mut layout = parley::Layout::default();
    let cell_h = FontManager::measure_natural_line_height(Some(TEST_FAMILY), 14.0 * 2.0);
    jetfish_layout::build_line_layout(
        &mut layout,
        &mut font_context,
        &mut layout_cx,
        &text,
        (0, text.len()),
        &spans,
        jetfish_geometry::Font {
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
    layout.set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
    let cell_w = FontManager::monospace_advance(font_bytes, 14.0 * 2.0).ceil();
    let runs = jetfish_layout::collect_glyph_runs(&layout, f32::MIN, f32::MAX, cell_w, &text)
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    let glyphs = runs.iter().flat_map(|r| r.glyphs()).map(|g| (g.id, g.pos.x, g.cells)).collect();
    (cell_w, glyphs)
}

/// Builds Mask quads via `build_runs_into`.
pub(super) fn build_mark_quads(bytes: &[u8]) -> (f32, Vec<(f32, f32)>) {
    let (text, spans) = type_cell_spans(bytes);
    let (glyphs, cell_w) = rasterize_test_line(&text, &spans);
    (cell_w, glyphs.iter().filter(|g| is_outline(g)).map(|g| (g.pos().x, g.pos().y)).collect())
}
