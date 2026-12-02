// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn poll_all_drains_every_surface_and_reports_generation_advance() {
    let polls = Arc::new(Mutex::new(0));
    let generation = Arc::new(Mutex::new(0));
    let mut w = Window::with_tabs(vec![Tab::new(polling_surface(
        polls.clone(),
        generation.clone(),
        1,
    ))]);
    w.tabs[0].split(
        SplitDirection::Horizontal,
        false,
        polling_surface(polls.clone(), generation.clone(), 1),
    );

    let (pending, needs_redraw) = w.poll_all();

    assert_eq!(*polls.lock().unwrap(), 2, "both surfaces polled");
    assert!(pending, "poll reports data arrived");
    assert!(needs_redraw, "generation advanced → redraw needed");
    assert_eq!(*generation.lock().unwrap(), 2, "each poll advanced the gen");
}

#[test]
fn poll_all_without_data_keeps_the_frame_idle() {
    let polls = Arc::new(Mutex::new(0));
    let generation = Arc::new(Mutex::new(0));
    // `advance: 0` = poll finds nothing (returns `Ok(false)`).
    let mut w = Window::with_tabs(vec![Tab::new(polling_surface(
        polls.clone(),
        generation.clone(),
        0,
    ))]);

    let (pending, needs_redraw) = w.poll_all();

    assert_eq!(*polls.lock().unwrap(), 1);
    assert!(!pending, "no data → no keep-alive");
    assert!(!needs_redraw, "generation unchanged → no redraw");
    assert_eq!(*generation.lock().unwrap(), 0);
}
