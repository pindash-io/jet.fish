// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Append-only mmap'd scrollback archive: a 64-byte header, then
//! `[seq][len][content]` records. A small offset index, rebuilt by one scan,
//! makes a fetch a binary search.

use std::path::Path;

use jetfish_protocol::{Error, Result};
use memmap2::MmapMut;
use snafu::ResultExt;

const MAGIC: &[u8; 8] = b"JET00001";
const HDR: usize = 64;
/// Per-record fixed prefix: seq (8) + len (4).
const PREFIX: usize = 12;
/// Header byte offset of the record `count` (u64); `[8..16]` is reserved.
const COUNT_OFFSET: usize = 16;

/// An append-only, mmap-backed scrollback log.
pub struct ScrollbackLog {
    file: std::fs::File,
    map: MmapMut,
    count: u64,
    /// Byte offset of the start of each record, in seq order (rebuilt on open).
    index: Vec<u64>,
    /// Bytes written (logical length); the map may be larger after pre-growing.
    used: u64,
    /// Byte offset below which records are cold (pages advisory-freed).
    cold: u64,
}

impl ScrollbackLog {
    /// Create a fresh archive at `path`, truncating any existing file.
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
        file.set_len(HDR as u64)
            .whatever_context::<_, Error>("size scrollback log")?;
        let mut map = unsafe { MmapMut::map_mut(&file) }
            .whatever_context::<_, Error>("map scrollback log")?;
        map[..8].copy_from_slice(MAGIC);
        map[COUNT_OFFSET..COUNT_OFFSET + 8]
            .copy_from_slice(&0_u64.to_le_bytes()); // count
        Ok(Self {
            file,
            map,
            count: 0,
            index: Vec::new(),
            used: HDR as u64,
            cold: 0,
        })
    }

    /// Open an existing archive, or create a fresh one if `path` is missing.
    pub fn open_or_create(path: &Path) -> Result<Self> {
        if path.exists() { Self::open(path) } else { Self::create(path) }
    }

    /// Open a fresh archive under `/tmp/jetfish-{uid}`, named by pid and a
    /// process-local counter so windows and tests never share a file.
    pub fn open_unique() -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static DB_SEQ: AtomicU64 = AtomicU64::new(0);
        // SAFETY: `getuid` just reads the process's real uid.
        let uid = unsafe { libc::getuid() };
        let dir = std::env::temp_dir().join(format!("jetfish-{uid}"));
        std::fs::create_dir_all(&dir)
            .whatever_context::<_, Error>("create scrollback dir")?;
        let path = dir.join(format!(
            "scrollback-{}-{}.db",
            std::process::id(),
            DB_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        if std::env::var("JETFISH_DEBUG").is_ok() {
            eprintln!("Scrollback db: {}", path.display());
        }
        Self::open_or_create(&path)
    }

    /// Open an existing archive (created by [`Self::create`]).
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .whatever_context::<_, Error>("open scrollback log")?;
        let map = unsafe { MmapMut::map_mut(&file) }
            .whatever_context::<_, Error>("map scrollback log")?;
        if map.len() < HDR || &map[..8] != MAGIC {
            snafu::whatever!("not a scrollback log (bad magic)");
        }
        let count = u64::from_le_bytes(
            map[COUNT_OFFSET..COUNT_OFFSET + 8].try_into().unwrap(),
        );
        // Rebuild the offset index: one scan over the records.
        let mut index = Vec::with_capacity(at(count));
        let mut off = HDR as u64;
        for _ in 0..count {
            index.push(off);
            let len = Self::len_at(&map, off) as u64;
            off += PREFIX as u64 + len;
        }
        Ok(Self { file, map, count, index, used: off, cold: 0 })
    }

    /// The number of archived lines.
    pub const fn len(&self) -> u64 {
        self.count
    }

    /// Whether the archive is empty.
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The sequence number of the first archived line.
    #[must_use]
    pub fn first_seq(&self) -> Option<i64> {
        self.index.first().map(|&off| Self::seq_at(&self.map, off))
    }

    /// The sequence number of the last archived line.
    #[must_use]
    pub fn last_seq(&self) -> Option<i64> {
        self.index.last().map(|&off| Self::seq_at(&self.map, off))
    }

    fn seq_at(map: &[u8], off: u64) -> i64 {
        let at_off = at(off);
        i64::from_le_bytes(map[at_off..at_off + 8].try_into().unwrap())
    }

    fn len_at(map: &[u8], off: u64) -> u32 {
        let at_len = at(off) + 8;
        u32::from_le_bytes(map[at_len..at_len + 4].try_into().unwrap())
    }

    fn record_at(map: &[u8], off: u64) -> &[u8] {
        let start = at(off) + PREFIX;
        &map[start..start + Self::len_at(map, off) as usize]
    }

    /// Binary search: the first record whose `seq >= target` (or `count`).
    fn lower_bound(&self, target: i64) -> usize {
        self.index
            .partition_point(|&off| Self::seq_at(&self.map, off) < target)
    }

    /// Fetch one line by sequence number.
    #[must_use]
    pub fn fetch_line(&self, seq: i64) -> Option<String> {
        let off = *self.index.get(self.lower_bound(seq))?;
        if Self::seq_at(&self.map, off) != seq {
            return None;
        }
        let text =
            std::str::from_utf8(Self::record_at(&self.map, off)).ok()?;
        Some(text.to_string())
    }

    /// Fetch lines with `seq` in `[start, end)`, in order.
    #[must_use]
    pub fn fetch_range(&self, start: i64, end: i64) -> Vec<String> {
        let mut out = Vec::new();
        for &off in &self.index[self.lower_bound(start)..] {
            let seq = Self::seq_at(&self.map, off);
            if seq >= end {
                break;
            }
            if let Ok(text) =
                std::str::from_utf8(Self::record_at(&self.map, off))
            {
                out.push(text.to_string());
            }
        }
        out
    }

    /// Mark records below `seq` cold. The watermark only advances.
    pub fn mark_cold_before(&mut self, seq: i64) {
        let i = self.lower_bound(seq);
        let off = if i < self.index.len() { self.index[i] } else { self.used };
        if off <= self.cold {
            return;
        }
        self.cold = off;
        crate::free_pages::free_pages(&self.map, at(off));
    }

    /// The byte offset below which records are marked cold (0 = none).
    pub const fn cold_offset(&self) -> u64 {
        self.cold
    }

    /// Append one line.
    pub fn insert(&mut self, seq: i64, content: &str) -> Result<()> {
        self.insert_batch(&[(seq, content)])
    }

    /// Append many lines in one remap.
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

    /// Append the `seq < limit` head of `trimmed`, advancing `db_line_count` by
    /// the total. Two passes: size, then write.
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

    /// Stream-append lines: `for_each_line` calls `emit` once per line (no
    /// embedded newline) and the `seq < limit` head is written. Returns the
    /// records appended.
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

    /// Grow the mapping so `add` more bytes fit, remapping once.
    fn grow_by(&mut self, add: usize) -> Result<()> {
        self.grow_to(self.used + add as u64)
    }

    /// Grow the mapping so byte offset `needed` fits: double, or the minimum
    /// 64 KiB past the header.
    fn grow_to(&mut self, needed: u64) -> Result<()> {
        if needed <= self.map.len() as u64 {
            return Ok(());
        }
        let cap = (self.map.len() as u64 * 2)
            .max(needed)
            .max(HDR as u64 + 64 * 1024);
        self.file
            .set_len(cap)
            .whatever_context::<_, Error>("grow scrollback log")?;
        self.map = unsafe { MmapMut::map_mut(&self.file) }
            .whatever_context::<_, Error>("remap scrollback log")?;
        Ok(())
    }

    /// Persist the in-memory `count` to the header.
    fn sync_count(&mut self) {
        self.map[COUNT_OFFSET..COUNT_OFFSET + 8]
            .copy_from_slice(&self.count.to_le_bytes());
    }

    /// Write one `(seq, content)` record at `off`, advancing `off` past it.
    fn write_record(&mut self, off: &mut u64, seq: i64, content: &str) {
        let start = at(*off);
        let len = u32::try_from(content.len()).expect("line fits u32");
        self.map[start..start + 8].copy_from_slice(&seq.to_le_bytes());
        self.map[start + 8..start + PREFIX]
            .copy_from_slice(&len.to_le_bytes());
        self.map[start + PREFIX..start + PREFIX + content.len()]
            .copy_from_slice(content.as_bytes());
        self.index.push(*off);
        *off += (PREFIX + content.len()) as u64;
    }

    /// Drop every line (truncate back to the header).
    pub fn clear(&mut self) -> Result<()> {
        self.file
            .set_len(HDR as u64)
            .whatever_context::<_, Error>("truncate scrollback log")?;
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

/// Convert a file offset to `usize`; values are bounded by `map.len()`.
#[must_use]
fn at(v: u64) -> usize {
    usize::try_from(v).expect("value fits usize")
}

#[cfg(test)]
#[path = "../tests/mmap/mod.rs"]
mod tests;
