// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn cell_is_8_bytes() {
    assert_eq!(size_of::<Cell>(), 8, "the packed cell must be 8 bytes");
}
