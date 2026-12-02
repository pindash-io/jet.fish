// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::path::PathBuf;

use super::*;

/// The archive filename inside each test's temp dir.
const FILE: &str = "log.bin";

/// A fresh archive in a unique temp dir, plus the dir for cleanup.
/// Reopen the archive at `dir.join(file)`.
fn temp_log(name: &str) -> (ScrollbackLog, PathBuf) {
    let dir = std::env::temp_dir().join(format!("jetfish-mmap-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(FILE);
    let _ = std::fs::remove_file(&path);
    (ScrollbackLog::create(&path).unwrap(), dir)
}

#[test]
fn round_trip_and_persistence() {
    let (mut log, dir) = temp_log("roundtrip");
    log.insert_batch(&[(10, "line ten"), (11, "line eleven"), (12, "l")])
        .unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log.first_seq(), Some(10));
    assert_eq!(log.last_seq(), Some(12));
    assert_eq!(log.fetch_line(11), Some("line eleven".to_string()));
    assert_eq!(log.fetch_line(9), None);
    assert_eq!(log.fetch_range(10, 12), ["line ten", "line eleven"]);

    // Append more (grow + remap; existing records never shift).
    log.insert(13, "line thirteen").unwrap();
    assert_eq!(log.fetch_line(13), Some("line thirteen".to_string()));

    drop(log);

    // Reopen: everything persisted, index rebuilt by scan.
    let log = ScrollbackLog::open(&dir.join(FILE)).unwrap();
    assert_eq!(log.len(), 4);
    assert_eq!(log.fetch_line(10), Some("line ten".to_string()));
    assert_eq!(
        log.fetch_range(10, 14),
        ["line ten", "line eleven", "l", "line thirteen"]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn append_head_retained_caps_the_archive_but_advances_the_offset() {
    let (mut log, dir) = temp_log("head");

    // limit 2: the first two lines are stored, the third is dropped, and
    // db_line_count still advances by 3 (the in-memory ring's offset).
    let mut seq = 0_i64;
    log.append_head_retained("a\nb\nc", &mut seq, 2).unwrap();
    assert_eq!(log.fetch_range(0, 2), ["a", "b"]);
    assert_eq!(seq, 3);

    // limit 0: nothing stored, the offset still advances.
    let mut seq = 0_i64;
    log.append_head_retained("a\nb", &mut seq, 0).unwrap();
    assert_eq!(log.len(), 2); // unchanged from the first append
    assert_eq!(seq, 2);

    // Unlimited: everything is kept, continuing the global sequence.
    let mut seq = 5_i64;
    log.append_head_retained("x\ny\nz", &mut seq, i64::MAX)
        .unwrap();
    assert_eq!(log.fetch_range(5, 8), ["x", "y", "z"]);
    assert_eq!(seq, 8);

    // A trailing newline produces no empty line.
    let mut seq = 0_i64;
    let (mut log, dir2) = temp_log("head2");
    log.append_head_retained("a\n", &mut seq, i64::MAX).unwrap();
    assert_eq!(log.fetch_range(0, 1), ["a"]);
    assert_eq!(seq, 1);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn append_lines_stream_caps_and_advances_offset() {
    let (mut log, dir) = temp_log("stream");

    // limit 2: the first two lines are stored, the third is dropped, and
    // db_line_count still advances by 3 (the in-memory ring's offset).
    let mut seq = 0_i64;
    let appended = log
        .append_lines_stream(&mut seq, 2, |emit| {
            emit("a");
            emit("b");
            emit("c");
        })
        .unwrap();
    assert_eq!(appended, 2);
    assert_eq!(log.fetch_range(0, 2), ["a", "b"]);
    assert_eq!(seq, 3);

    // limit 0: nothing stored, the offset still advances.
    let mut seq = 0_i64;
    let appended = log
        .append_lines_stream(&mut seq, 0, |emit| {
            emit("a");
            emit("b");
        })
        .unwrap();
    assert_eq!(appended, 0);
    assert_eq!(log.len(), 2); // unchanged from the first append
    assert_eq!(seq, 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn append_lines_stream_matches_head_retained() {
    // Streaming and the joined-`&str` path must write identical records,
    // including the empty-line record.
    let (mut a, dira) = temp_log("stream-eq-a");
    let (mut b, dirb) = temp_log("stream-eq-b");

    let mut seq_a = 0_i64;
    a.append_head_retained("alpha\nbeta\n\ndelta", &mut seq_a, i64::MAX)
        .unwrap();

    let mut seq_b = 0_i64;
    b.append_lines_stream(&mut seq_b, i64::MAX, |emit| {
        for line in ["alpha", "beta", "", "delta"] {
            emit(line);
        }
    })
    .unwrap();

    assert_eq!(seq_a, seq_b);
    assert_eq!(a.fetch_range(0, 4), b.fetch_range(0, 4));
    assert_eq!(a.fetch_line(2), Some("".to_string()));

    let _ = std::fs::remove_dir_all(&dira);
    let _ = std::fs::remove_dir_all(&dirb);
}

#[test]
fn binary_search_over_monotonic_seq() {
    let (mut log, dir) = temp_log("bs");
    for seq in (0..1000).step_by(2) {
        log.insert(seq, "x").unwrap();
    }
    assert_eq!(log.fetch_line(998), Some("x".to_string()));
    assert_eq!(log.fetch_line(999), None);
    assert_eq!(log.fetch_range(990, 1000).len(), 5); // 990, 992, 994, 996, 998
    assert_eq!(log.fetch_range(991, 1000).len(), 4); // 992, 994, 996, 998

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clear_then_append_reopens_consistently() {
    let (mut log, dir) = temp_log("clear");
    for seq in 0..10_000 {
        log.insert(seq, "line").unwrap();
    }
    assert_eq!(log.len(), 10_000);
    // The file pre-grows geometrically, so `used` is below the file size.
    assert!(log.used < log.map.len() as u64 || log.is_empty());

    log.clear().unwrap();
    assert_eq!(log.len(), 0);
    assert!(log.is_empty());
    assert_eq!(log.fetch_line(0), None);

    // Re-append after clear: the offset index restarts at the header.
    log.insert_batch(&[(0, "a"), (1, "b"), (2, "c")]).unwrap();
    assert_eq!(log.fetch_line(1), Some("b".to_string()));
    drop(log);

    let log = ScrollbackLog::open(&dir.join(FILE)).unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log.fetch_range(0, 3), ["a", "b", "c"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mark_cold_before_advances_watermark() {
    let (mut log, dir) = temp_log("cold");
    log.insert_batch(&[(10, "a"), (11, "bb"), (12, "ccc")])
        .unwrap();
    assert_eq!(log.cold_offset(), 0);

    // Mark everything before seq 12 cold: the watermark lands on the
    // byte offset of the seq-12 record (the records are variable-length).
    log.mark_cold_before(12);
    assert_eq!(log.cold_offset(), log.index[2]);

    // An earlier seq is a no-op (the watermark only advances).
    log.mark_cold_before(10);
    assert_eq!(log.cold_offset(), log.index[2]);

    // A seq past the end marks the whole log cold.
    log.mark_cold_before(99);
    assert_eq!(log.cold_offset(), log.used);

    // Fetching cold records still works: the file is the backing store
    // (madvise is advisory, and a no-op on non-FreeBSD/Linux targets).
    assert_eq!(log.fetch_line(10), Some("a".to_string()));
    assert_eq!(log.fetch_range(10, 13), ["a", "bb", "ccc"]);

    let _ = std::fs::remove_dir_all(&dir);
}
