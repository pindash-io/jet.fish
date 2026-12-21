// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Log format.
//!
//! A 64-byte header, then `[seq][len][content]` records, with an offset index
//! that makes a fetch a binary search.

use std::path::Path;

use jetfish_protocol::{Error, Result};
use memmap2::MmapMut;
use snafu::ResultExt;

const MAGIC: &[u8; 8] = b"JET00001";
const HDR: usize = 64;
/// The per-record fixed prefix, seq, 8 + len, 4.
const PREFIX: usize = 12;
/// The header byte offset of the record `count`, u64;
/// `[8..16]` is reserved.
const COUNT_OFFSET: usize = 16;

/// An append-only, mmap-backed scrollback log.
#[expect(
    missing_debug_implementations,
    reason = "holds the open mapping; a summary would not help a caller"
)]
pub struct ScrollbackLog {
    file: std::fs::File,
    map: MmapMut,
    count: u64,
    /// The byte offset of the start of each record, in seq
    /// order, rebuilt on open.
    index: Vec<u64>,
    /// The bytes written, logical length. The map may be
    /// larger after pre-growing.
    used: u64,
    /// The byte offset below which records are cold,
    /// pages advisory-freed.
    cold: u64,
}

impl ScrollbackLog {
    /// Creates a fresh archive at `path`, truncating any existing file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be created,
    /// resized, or memory-mapped.
    pub fn create(path: &Path) -> Result<Self> {
        // `read(true)` matters: `File::create` opens write-only, which mmap
        // rejects with EACCES.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .whatever_context::<_, Error>("create scrollback log")?;
        file.set_len(HDR as u64).whatever_context::<_, Error>("size scrollback log")?;
        // SAFETY: the file is open read-write and stays alive for the map's
        // lifetime; the mapping covers the current file length.
        let mut map = unsafe { MmapMut::map_mut(&file) }
            .whatever_context::<_, Error>("map scrollback log")?;
        *map.first_chunk_mut::<8>().expect("64-byte header") = *MAGIC;
        *map.get_mut(COUNT_OFFSET..)
            .and_then(|s| s.first_chunk_mut::<8>())
            .expect("8-byte count field") = 0_u64.to_le_bytes(); // count
        Ok(Self { file, map, count: 0, index: Vec::new(), used: HDR as u64, cold: 0 })
    }

    /// Opens an existing archive, or creates a fresh one if `path` is missing.
    ///
    /// # Errors
    ///
    /// Returns an error if the archive cannot be opened or created.
    pub fn open_or_create(path: &Path) -> Result<Self> {
        if path.exists() { Self::open(path) } else { Self::create(path) }
    }

    /// Opens a fresh archive under `/tmp/jetfish-{uid}`, named by pid and
    /// a process-local counter so windows and tests never share a file.
    ///
    /// # Errors
    ///
    /// Returns an error if the temp directory cannot be created or
    /// the archive opened.
    pub fn open_unique() -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static DB_SEQ: AtomicU64 = AtomicU64::new(0);
        let uid = rustix::process::getuid();
        let dir = std::env::temp_dir().join(format!("jetfish-{uid}"));
        std::fs::create_dir_all(&dir).whatever_context::<_, Error>("create scrollback dir")?;
        let path = dir.join(format!(
            "scrollback-{}-{}.db",
            std::process::id(),
            DB_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        log::debug!("Scrollback db: {}", path.display());
        Self::open_or_create(&path)
    }

    /// Opens an existing archive, created by [`Self::create`].
    ///
    /// # Panics
    ///
    /// Panics if a record's length runs past the map, which the offset checks
    /// above rule out.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be opened or memory-mapped, or if
    /// it is not a scrollback log.
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .whatever_context::<_, Error>("open scrollback log")?;
        // SAFETY: the file is open read-write and stays alive for the map's
        // lifetime; the mapping covers the current file length.
        let map = unsafe { MmapMut::map_mut(&file) }
            .whatever_context::<_, Error>("map scrollback log")?;
        if map.len() < HDR || map.first_chunk::<8>() != Some(MAGIC) {
            snafu::whatever!("not a scrollback log (bad magic)");
        }
        let (count_bytes, _) = map
            .get(COUNT_OFFSET..)
            .and_then(|s| s.split_first_chunk::<8>())
            .expect("8-byte count field");
        let count = u64::from_le_bytes(*count_bytes);
        // Rebuild the offset index: one scan over the records.
        let mut index = Vec::with_capacity(at(count));
        let mut off = HDR as u64;
        for _ in 0..count {
            if off + PREFIX as u64 > map.len() as u64 {
                snafu::whatever!("truncated scrollback record");
            }
            index.push(off);
            let len = Self::len_at(&map, off) as u64;
            off += PREFIX as u64 + len;
            if off > map.len() as u64 {
                snafu::whatever!("truncated scrollback record");
            }
        }
        Ok(Self { file, map, count, index, used: off, cold: 0 })
    }

    /// Returns the number of archived lines.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> u64 {
        self.count
    }

    /// Returns `true` if the archive is empty.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Returns the sequence number of the first archived line.
    #[must_use]
    #[inline]
    pub fn first_seq(&self) -> Option<i64> {
        self.index.first().map(|&off| Self::seq_at(&self.map, off))
    }

    /// Returns the sequence number of the last archived line.
    #[must_use]
    #[inline]
    pub fn last_seq(&self) -> Option<i64> {
        self.index.last().map(|&off| Self::seq_at(&self.map, off))
    }

    #[inline]
    fn seq_at(map: &[u8], off: u64) -> i64 {
        let (bytes, _) =
            map.get(at(off)..).and_then(|s| s.split_first_chunk::<8>()).expect("8-byte seq field");
        i64::from_le_bytes(*bytes)
    }

    #[inline]
    fn len_at(map: &[u8], off: u64) -> u32 {
        let (bytes, _) = map
            .get(at(off) + 8..)
            .and_then(|s| s.split_first_chunk::<4>())
            .expect("4-byte len field");
        u32::from_le_bytes(*bytes)
    }

    #[inline]
    fn record_at(map: &[u8], off: u64) -> &[u8] {
        let start = at(off) + PREFIX;
        let len = Self::len_at(map, off) as usize;
        map.get(start..start + len).expect("record in bounds")
    }

    /// Binary-searches for the first record whose `seq >=
    /// target`, or `count`.
    #[inline]
    fn lower_bound(&self, target: i64) -> usize {
        self.index.partition_point(|&off| Self::seq_at(&self.map, off) < target)
    }

    /// Fetches one line by sequence number.
    #[must_use]
    pub fn fetch_line(&self, seq: i64) -> Option<String> {
        let off = *self.index.get(self.lower_bound(seq))?;
        if Self::seq_at(&self.map, off) != seq {
            return None;
        }
        let text = std::str::from_utf8(Self::record_at(&self.map, off)).ok()?;
        Some(text.to_string())
    }

    /// Fetches lines with `seq` in `[start, end)`, in order.
    #[must_use]
    pub fn fetch_range(&self, start: i64, end: i64) -> Vec<String> {
        let mut out = Vec::new();
        for &off in &self.index[self.lower_bound(start)..] {
            let seq = Self::seq_at(&self.map, off);
            if seq >= end {
                break;
            }
            if let Ok(text) = std::str::from_utf8(Self::record_at(&self.map, off)) {
                out.push(text.to_string());
            }
        }
        out
    }

    /// Marks records below `seq` cold. The watermark only advances.
    pub fn mark_cold_before(&mut self, seq: i64) {
        let i = self.lower_bound(seq);
        let off = if i < self.index.len() { self.index[i] } else { self.used };
        if off <= self.cold {
            return;
        }
        self.cold = off;
        crate::free_pages::free_pages(&self.map, at(off));
    }

    /// Returns the byte offset below which records are marked cold. `0` is none.
    #[must_use]
    #[inline]
    pub const fn cold_offset(&self) -> u64 {
        self.cold
    }

    /// Appends one line.
    ///
    /// # Errors
    ///
    /// Returns an error if the mapping cannot grow to fit the record.
    pub fn insert(&mut self, seq: i64, content: &str) -> Result<()> {
        self.insert_batch(&[(seq, content)])
    }

    /// Appends many lines in one remap.
    ///
    /// # Errors
    ///
    /// Returns an error if the mapping cannot grow to fit the records.
    pub fn insert_batch(&mut self, lines: &[(i64, &str)]) -> Result<()> {
        if lines.is_empty() {
            return Ok(());
        }

        let add: usize = lines.iter().map(|(_, c)| PREFIX + c.len()).sum();
        self.grow_by(add)?;
        let mut off = self.used;
        for &(seq, content) in lines {
            self.write_record(&mut off, seq, content);
        }
        self.used += add as u64;
        self.count += lines.len() as u64;

        self.sync_count();
        Ok(())
    }

    /// Appends the `seq < limit` head of `trimmed`, advancing `db_line_count`
    /// by the total. Sizes first, then writes, so a short write cannot leave the
    /// count ahead of the records.
    pub fn append_head_retained(
        &mut self,
        trimmed: &str,
        db_line_count: &mut i64,
        limit: i64,
    ) -> Result<()> {
        let start_seq = *db_line_count;
        let mut add = 0_usize;
        let mut head_count = 0_u64;
        for line in trimmed.lines() {
            let seq = *db_line_count;
            *db_line_count += 1;
            if seq < limit {
                add += PREFIX + line.len();
                head_count += 1;
            }
        }
        if head_count == 0 {
            return Ok(());
        }
        self.grow_by(add)?;
        let mut off = self.used;
        for (seq, line) in (start_seq..).zip(trimmed.lines()) {
            if seq < limit {
                self.write_record(&mut off, seq, line);
            }
        }
        self.used += add as u64;
        self.count += head_count;
        self.sync_count();
        // The archive is cold overflow; mark the just-written pages free-able.
        self.mark_cold_before(*db_line_count);
        Ok(())
    }

    /// Appends the `seq < limit` head of `for_each_line`'s records, returning
    /// how many were written.
    pub fn append_lines_stream(
        &mut self,
        db_line_count: &mut i64,
        limit: i64,
        mut for_each_line: impl FnMut(&mut dyn FnMut(&str)),
    ) -> Result<u64> {
        let mut head_count = 0_u64;
        let mut off = self.used;
        let mut err: Option<Error> = None;
        {
            let mut emit = |line: &str| {
                if err.is_some() {
                    return;
                }
                let seq = *db_line_count;
                *db_line_count += 1;
                if seq < limit {
                    let needed = off + (PREFIX + line.len()) as u64;
                    if let Err(e) = self.grow_to(needed) {
                        err = Some(e);
                        return;
                    }
                    self.write_record(&mut off, seq, line);
                    head_count += 1;
                }
            };
            for_each_line(&mut emit);
        }
        if let Some(e) = err {
            return Err(e);
        }
        if head_count == 0 {
            return Ok(0);
        }
        self.used = off;
        self.count += head_count;
        self.sync_count();
        // The archive is cold overflow; mark the just-written pages free-able.
        self.mark_cold_before(*db_line_count);
        Ok(head_count)
    }

    /// Grows the mapping so `add` more bytes fit, remapping once.
    fn grow_by(&mut self, add: usize) -> Result<()> {
        self.grow_to(self.used + add as u64)
    }

    /// Grows the mapping so byte offset `needed` fits.
    ///
    /// Double, or the minimum 64 KiB past the header.
    fn grow_to(&mut self, needed: u64) -> Result<()> {
        if needed <= self.map.len() as u64 {
            return Ok(());
        }
        let cap = (self.map.len() as u64 * 2).max(needed).max(HDR as u64 + 64 * 1024);
        self.file.set_len(cap).whatever_context::<_, Error>("grow scrollback log")?;
        // SAFETY: the file is open read-write and stays alive for the map's
        // lifetime; the new mapping covers the resized file length.
        self.map = unsafe { MmapMut::map_mut(&self.file) }
            .whatever_context::<_, Error>("remap scrollback log")?;
        Ok(())
    }

    /// Persists the in-memory `count` to the header.
    fn sync_count(&mut self) {
        *self
            .map
            .get_mut(COUNT_OFFSET..)
            .and_then(|s| s.first_chunk_mut::<8>())
            .expect("8-byte count field") = self.count.to_le_bytes();
    }

    /// Writes one `(seq, content)` record at `off`, advancing `off` past it.
    fn write_record(&mut self, off: &mut u64, seq: i64, content: &str) {
        let start = at(*off);
        let len = u32::try_from(content.len()).expect("line fits u32");
        let record =
            self.map.get_mut(start..start + PREFIX + content.len()).expect("record in bounds");
        let (seq_bytes, rest) = record.split_first_chunk_mut::<8>().expect("8-byte seq field");
        let (len_bytes, content_bytes) =
            rest.split_first_chunk_mut::<4>().expect("4-byte len field");
        *seq_bytes = seq.to_le_bytes();
        *len_bytes = len.to_le_bytes();
        content_bytes.copy_from_slice(content.as_bytes());
        self.index.push(*off);
        *off += (PREFIX + content.len()) as u64;
    }

    /// Drops every line, truncating back to the header.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be truncated or remapped.
    pub fn clear(&mut self) -> Result<()> {
        self.file.set_len(HDR as u64).whatever_context::<_, Error>("truncate scrollback log")?;
        // SAFETY: the file is open read-write and stays alive for the map's
        // lifetime; the new mapping covers the truncated file length.
        self.map = unsafe { MmapMut::map_mut(&self.file) }
            .whatever_context::<_, Error>("remap scrollback log")?;
        self.count = 0;
        self.sync_count();
        // Drop the index too: a cleared log must not keep stale offsets.
        self.index = Vec::new();
        self.used = HDR as u64;
        self.cold = 0;
        Ok(())
    }
}

/// Converts a file offset to `usize`. Values are bounded by `map.len()`.
#[must_use]
#[inline]
fn at(v: u64) -> usize {
    usize::try_from(v).expect("value fits usize")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// The archive filename inside each test's temp dir.
    const FILE: &str = "log.bin";

    /// Fresh archive in a unique temp dir, plus the dir for cleanup.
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
        log.insert_batch(&[(10, "line ten"), (11, "line eleven"), (12, "l")]).unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log.first_seq(), Some(10));
        assert_eq!(log.last_seq(), Some(12));
        assert_eq!(log.fetch_line(11), Some("line eleven".to_string()));
        assert_eq!(log.fetch_line(9), None);
        assert_eq!(log.fetch_range(10, 12), ["line ten", "line eleven"]);

        // Append more, grow + remap; existing records never shift.
        log.insert(13, "line thirteen").unwrap();
        assert_eq!(log.fetch_line(13), Some("line thirteen".to_string()));

        drop(log);

        // Reopen: everything persisted, index rebuilt by scan.
        let log = ScrollbackLog::open(&dir.join(FILE)).unwrap();
        assert_eq!(log.len(), 4);
        assert_eq!(log.fetch_line(10), Some("line ten".to_string()));
        assert_eq!(log.fetch_range(10, 14), ["line ten", "line eleven", "l", "line thirteen"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_head_retained_caps_the_archive_but_advances_the_offset() {
        let (mut log, dir) = temp_log("head");

        // limit 2: the first two lines are stored, the third is dropped, and
        // db_line_count still advances by 3, the in-memory ring's offset.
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
        log.append_head_retained("x\ny\nz", &mut seq, i64::MAX).unwrap();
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
        // db_line_count still advances by 3, the in-memory ring's offset.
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
        a.append_head_retained("alpha\nbeta\n\ndelta", &mut seq_a, i64::MAX).unwrap();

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
        log.insert_batch(&[(10, "a"), (11, "bb"), (12, "ccc")]).unwrap();
        assert_eq!(log.cold_offset(), 0);

        // Mark everything before seq 12 cold: the watermark lands on the
        // byte offset of the seq-12 record, the records are variable-length.
        log.mark_cold_before(12);
        assert_eq!(log.cold_offset(), log.index[2]);

        // An earlier seq is a no-op, the watermark only advances.
        log.mark_cold_before(10);
        assert_eq!(log.cold_offset(), log.index[2]);

        // A seq past the end marks the whole log cold.
        log.mark_cold_before(99);
        assert_eq!(log.cold_offset(), log.used);

        // Fetching cold records still works: the file is the backing store,
        // madvise is advisory, and a no-op on non-FreeBSD/Linux targets.
        assert_eq!(log.fetch_line(10), Some("a".to_string()));
        assert_eq!(log.fetch_range(10, 13), ["a", "bb", "ccc"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
