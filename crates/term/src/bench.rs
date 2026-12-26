// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Headless term for tests and benches.

use super::*;

/// Constructs a headless `80x24` term with an mpsc feed, for tests and
/// benches that drive `poll` directly.
#[doc(hidden)]
#[must_use]
pub fn bench_term() -> (CellTerm, std::sync::mpsc::Sender<Vec<u8>>) {
    let state = CellScreen::new(Grid::new(80, 24));
    let (tx, rx) = std::sync::mpsc::channel();
    let term = jetfish_runtime::Term::<_, CellTermExt> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").expect("open /dev/null").into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        pty_resume: jetfish_runtime::PtyResume::default(),
        ext: CellTermExt::new(Font { size: 14.0, scale_factor: 2.0, ..Default::default() }),
    };
    (CellTerm(term), tx)
}
