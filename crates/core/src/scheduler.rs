use crate::model::SegmentProgress;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const PAGE_ALIGN: u64 = 4096;

#[derive(Debug)]
struct Bounds {
    /// Next byte offset to be claimed by this worker.
    cursor: u64,
    /// Exclusive upper bound `[start, end)`. May shrink dynamically when stolen.
    end: u64,
    /// Whether this segment currently has an active worker attached.
    active: bool,
}

#[derive(Debug)]
pub struct SegmentHandle {
    pub id: usize,
    pub start: u64,
    bounds: Mutex<Bounds>,
}

impl SegmentHandle {
    fn new(id: usize, start: u64, cursor: u64, end: u64, active: bool) -> Self {
        Self {
            id,
            start,
            bounds: Mutex::new(Bounds {
                cursor,
                end,
                active,
            }),
        }
    }

    pub fn current_range(&self) -> (u64, u64) {
        let g = self.bounds.lock().unwrap();
        (g.cursor, g.end)
    }

    /// Atomically reserves up to `want` bytes from `[cursor, end)`.
    /// Returns `Some((write_offset, len))` or `None` if this segment has reached its `end`.
    pub fn claim(&self, want: usize) -> Option<(u64, usize)> {
        let mut g = self.bounds.lock().unwrap();
        if g.cursor >= g.end {
            return None;
        }
        let avail = (g.end - g.cursor) as usize;
        let take = want.min(avail);
        let offset = g.cursor;
        g.cursor += take as u64;
        Some((offset, take))
    }

    /// Rolls back `len` bytes if a buffered write failed before reaching disk.
    pub fn rollback(&self, len: u64) {
        let mut g = self.bounds.lock().unwrap();
        g.cursor = g.cursor.saturating_sub(len).max(self.start);
    }

    /// Tries to steal the upper half of remaining bytes from this active segment.
    /// Returns `Some((mid, old_end))` if `remaining >= min_split`.
    fn try_split(&self, min_split: u64) -> Option<(u64, u64)> {
        let mut g = self.bounds.lock().unwrap();
        let remaining = g.end.saturating_sub(g.cursor);
        if remaining < min_split {
            return None;
        }
        let raw_mid = g.cursor + remaining / 2;
        let aligned_mid = (raw_mid / PAGE_ALIGN) * PAGE_ALIGN;
        let mid = if aligned_mid > g.cursor && aligned_mid < g.end {
            aligned_mid
        } else {
            raw_mid
        };
        if mid <= g.cursor || mid >= g.end {
            return None;
        }
        let old_end = g.end;
        g.end = mid;
        Some((mid, old_end))
    }

    fn mark_inactive(&self) {
        let mut g = self.bounds.lock().unwrap();
        g.active = false;
    }

    fn snapshot(&self) -> SegmentProgress {
        let g = self.bounds.lock().unwrap();
        SegmentProgress {
            id: self.id,
            start: self.start,
            end: g.end,
            downloaded: g.cursor.saturating_sub(self.start),
            active: g.active,
        }
    }
}

struct SchedulerState {
    segments: Vec<Arc<SegmentHandle>>,
    pending: VecDeque<Arc<SegmentHandle>>,
    next_id: usize,
}

/// IDM-style dynamic midpoint work-stealing segment scheduler.
pub struct DynamicScheduler {
    min_split_bytes: u64,
    state: Mutex<SchedulerState>,
}

impl DynamicScheduler {
    pub fn new(total_size: u64, initial_workers: usize, min_split_bytes: u64) -> Self {
        let min_split = min_split_bytes.max(64 * 1024);
        let mut segments = Vec::new();
        let mut pending = VecDeque::new();

        if total_size == 0 {
            return Self {
                min_split_bytes: min_split,
                state: Mutex::new(SchedulerState {
                    segments,
                    pending,
                    next_id: 0,
                }),
            };
        }

        let max_chunks_by_size = (total_size / (min_split / 2).max(1)).max(1) as usize;
        let count = initial_workers.clamp(1, 32).min(max_chunks_by_size);
        let chunk_size = total_size / count as u64;

        let mut offset = 0u64;
        for id in 0..count {
            let end = if id + 1 == count {
                total_size
            } else {
                let raw = offset + chunk_size;
                let aligned = (raw / PAGE_ALIGN) * PAGE_ALIGN;
                if aligned > offset && aligned < total_size {
                    aligned
                } else {
                    raw
                }
            };
            let handle = Arc::new(SegmentHandle::new(id, offset, offset, end, false));
            segments.push(handle.clone());
            pending.push_back(handle);
            offset = end;
        }

        Self {
            min_split_bytes: min_split,
            state: Mutex::new(SchedulerState {
                segments,
                pending,
                next_id: count,
            }),
        }
    }

    /// Reconstructs a scheduler from previously persisted segments for seamless resume.
    pub fn from_saved(saved: &[SegmentProgress], min_split_bytes: u64) -> Self {
        let min_split = min_split_bytes.max(64 * 1024);
        let mut segments = Vec::with_capacity(saved.len());
        let mut pending = VecDeque::new();
        let mut next_id = 0usize;

        for seg in saved {
            let cursor = seg.start.saturating_add(seg.downloaded).min(seg.end);
            let handle = Arc::new(SegmentHandle::new(seg.id, seg.start, cursor, seg.end, false));
            if cursor < seg.end {
                pending.push_back(handle.clone());
            }
            next_id = next_id.max(seg.id + 1);
            segments.push(handle);
        }

        Self {
            min_split_bytes: min_split,
            state: Mutex::new(SchedulerState {
                segments,
                pending,
                next_id,
            }),
        }
    }

    /// Assigns the next segment to a worker:
    /// 1. Pull from pending queue (initial chunks or retried fragments).
    /// 2. Otherwise dynamically split the active segment with the largest remaining bytes in half!
    pub fn acquire_work(&self) -> Option<Arc<SegmentHandle>> {
        let mut st = self.state.lock().unwrap();

        while let Some(seg) = st.pending.pop_front() {
            let mut g = seg.bounds.lock().unwrap();
            if g.cursor < g.end {
                g.active = true;
                drop(g);
                return Some(seg);
            }
        }

        // Work stealing: locate active segment with maximum remaining bytes.
        let mut best_idx: Option<usize> = None;
        let mut best_remaining: u64 = 0;

        for (idx, seg) in st.segments.iter().enumerate() {
            let g = seg.bounds.lock().unwrap();
            if g.active {
                let rem = g.end.saturating_sub(g.cursor);
                if rem > best_remaining {
                    best_remaining = rem;
                    best_idx = Some(idx);
                }
            }
        }

        if let Some(idx) = best_idx {
            if best_remaining >= self.min_split_bytes {
                if let Some((mid, old_end)) = st.segments[idx].try_split(self.min_split_bytes) {
                    let id = st.next_id;
                    st.next_id += 1;
                    let stolen = Arc::new(SegmentHandle::new(id, mid, mid, old_end, true));
                    st.segments.push(stolen.clone());
                    return Some(stolen);
                }
            }
        }

        None
    }

    /// Releases a segment when a worker finishes or hits a recoverable error.
    /// If bytes remain, the segment is re-queued for retry.
    pub fn release_work(&self, seg: &Arc<SegmentHandle>, requeue_if_incomplete: bool) {
        seg.mark_inactive();
        if requeue_if_incomplete {
            let (cur, end) = seg.current_range();
            if cur < end {
                let mut st = self.state.lock().unwrap();
                st.pending.push_back(seg.clone());
            }
        }
    }

    pub fn is_all_done(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.segments.iter().all(|s| {
            let (cur, end) = s.current_range();
            cur >= end
        })
    }

    pub fn downloaded_bytes(&self) -> u64 {
        let st = self.state.lock().unwrap();
        st.segments
            .iter()
            .map(|s| {
                let (cur, _) = s.current_range();
                cur.saturating_sub(s.start)
            })
            .sum()
    }

    pub fn active_worker_count(&self) -> usize {
        let st = self.state.lock().unwrap();
        st.segments
            .iter()
            .filter(|s| s.bounds.lock().unwrap().active)
            .count()
    }

    pub fn snapshot(&self) -> Vec<SegmentProgress> {
        let st = self.state.lock().unwrap();
        let mut out: Vec<SegmentProgress> = st.segments.iter().map(|s| s.snapshot()).collect();
        out.sort_by_key(|s| s.start);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dynamic_midpoint_stealing_covers_exact_file() {
        let total = 10 * 1024 * 1024; // 10 MiB
        let sched = DynamicScheduler::new(total, 2, 256 * 1024);

        let w1 = sched.acquire_work().unwrap();
        let w2 = sched.acquire_work().unwrap();

        // Worker 2 finishes fast!
        while w2.claim(64 * 1024).is_some() {}
        sched.release_work(&w2, false);

        // Worker 2 steals half of Worker 1's remaining work!
        let w3 = sched.acquire_work().expect("should steal from w1");
        assert!(w3.start > w1.start);
        assert_eq!(w1.current_range().1, w3.start);

        // Drain w1 and w3 completely
        while w1.claim(64 * 1024).is_some() {}
        sched.release_work(&w1, false);
        while w3.claim(64 * 1024).is_some() {}
        sched.release_work(&w3, false);

        assert!(sched.is_all_done());
        assert_eq!(sched.downloaded_bytes(), total);

        // Verify contiguous non-overlapping coverage
        let snap = sched.snapshot();
        let mut cursor = 0u64;
        for seg in snap {
            assert_eq!(seg.start, cursor);
            assert_eq!(seg.downloaded, seg.len());
            cursor = seg.end;
        }
        assert_eq!(cursor, total);
    }
}
