use crate::model::SegmentProgress;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

const PAGE_ALIGN: u64 = 4096;
const TAIL_MIN_SPLIT_BYTES: u64 = 128 * 1024; // 128 KiB adaptive tail threshold

#[derive(Debug)]
struct Bounds {
    /// Confirmed disk-persisted offset `[start, flushed)`.
    flushed: u64,
    /// In-flight network claimed offset `[start, claimed)`, always `flushed <= claimed <= end`.
    claimed: u64,
    /// Exclusive upper bound `[start, end)`. May shrink dynamically down to `claimed` when stolen.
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
                flushed: cursor,
                claimed: cursor,
                end,
                active,
            }),
        }
    }

    pub fn current_range(&self) -> (u64, u64) {
        let g = self.bounds.lock().unwrap();
        (g.claimed, g.end)
    }

    pub fn flushed_range(&self) -> (u64, u64) {
        let g = self.bounds.lock().unwrap();
        (g.flushed, g.end)
    }

    /// Atomically reserves up to `want` bytes from `[claimed, end)`.
    /// Returns `Some((write_offset, len))` or `None` if this segment has reached its `end`.
    pub fn claim(&self, want: usize) -> Option<(u64, usize)> {
        let mut g = self.bounds.lock().unwrap();
        if g.claimed >= g.end {
            return None;
        }
        let avail = (g.end - g.claimed).min(usize::MAX as u64) as usize;
        let take = want.min(avail);
        let offset = g.claimed;
        g.claimed += take as u64;
        Some((offset, take))
    }

    /// Marks `len` previously claimed bytes as durably written to `.boltdl.part` on disk.
    pub fn commit_flushed(&self, len: u64) {
        let mut g = self.bounds.lock().unwrap();
        g.flushed = g.flushed.saturating_add(len).min(g.claimed);
    }

    /// Discards any claimed-but-unflushed bytes on worker error/pause/abort.
    /// Returns the number of rolled-back bytes so live byte counters stay exact.
    pub fn discard_unflushed(&self) -> u64 {
        let mut g = self.bounds.lock().unwrap();
        let lost = g.claimed.saturating_sub(g.flushed);
        g.claimed = g.flushed;
        lost
    }

    /// Tries to steal the upper half of remaining bytes from this active segment.
    /// Never crosses `claimed`, preserving `[flushed, claimed)` untouched.
    fn try_split(&self, min_split: u64) -> Option<(u64, u64)> {
        let mut g = self.bounds.lock().unwrap();
        let remaining = g.end.saturating_sub(g.claimed);
        if remaining < min_split {
            return None;
        }
        let raw_mid = g.claimed + remaining / 2;
        let aligned_mid = (raw_mid / PAGE_ALIGN) * PAGE_ALIGN;
        let mid = if aligned_mid > g.claimed && aligned_mid < g.end {
            aligned_mid
        } else {
            raw_mid
        };
        if mid <= g.claimed || mid >= g.end {
            return None;
        }
        let old_end = g.end;
        g.end = mid;
        Some((mid, old_end))
    }

    fn snapshot(&self) -> SegmentProgress {
        let g = self.bounds.lock().unwrap();
        SegmentProgress {
            id: self.id,
            start: self.start,
            end: g.end,
            downloaded: g.flushed.saturating_sub(self.start),
            active: g.active,
        }
    }
}

struct SchedulerState {
    segments: Vec<Arc<SegmentHandle>>,
    pending: VecDeque<Arc<SegmentHandle>>,
    next_id: usize,
}

/// IDM-style dynamic midpoint work-stealing segment scheduler with dual-watermark crash safety.
pub struct DynamicScheduler {
    min_split_bytes: u64,
    tail_min_split_bytes: u64,
    state: Mutex<SchedulerState>,
    pub notify: Notify,
}

impl DynamicScheduler {
    pub fn new(total_size: u64, initial_workers: usize, min_split_bytes: u64) -> Self {
        let min_split = min_split_bytes.max(64 * 1024);
        let tail_split = min_split.min(TAIL_MIN_SPLIT_BYTES).max(64 * 1024);
        let mut segments = Vec::new();
        let mut pending = VecDeque::new();

        if total_size == 0 {
            return Self {
                min_split_bytes: min_split,
                tail_min_split_bytes: tail_split,
                state: Mutex::new(SchedulerState {
                    segments,
                    pending,
                    next_id: 0,
                }),
                notify: Notify::new(),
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
            tail_min_split_bytes: tail_split,
            state: Mutex::new(SchedulerState {
                segments,
                pending,
                next_id: count,
            }),
            notify: Notify::new(),
        }
    }

    /// Reconstructs a scheduler from previously persisted disk-flushed segments for seamless resume.
    pub fn from_saved(saved: &[SegmentProgress], min_split_bytes: u64) -> Self {
        let min_split = min_split_bytes.max(64 * 1024);
        let tail_split = min_split.min(TAIL_MIN_SPLIT_BYTES).max(64 * 1024);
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
            tail_min_split_bytes: tail_split,
            state: Mutex::new(SchedulerState {
                segments,
                pending,
                next_id,
            }),
            notify: Notify::new(),
        }
    }

    /// Assigns the next segment to a worker:
    /// 1. Pull from pending queue (initial chunks or retried fragments).
    /// 2. Otherwise dynamically split the active segment with the largest remaining bytes in half
    ///    (stepping down to `tail_min_split_bytes` in the final tail phase to prevent stragglers!).
    pub fn acquire_work(&self) -> Option<Arc<SegmentHandle>> {
        let mut st = self.state.lock().unwrap();

        while let Some(seg) = st.pending.pop_front() {
            let mut g = seg.bounds.lock().unwrap();
            g.claimed = g.flushed;
            if g.flushed < g.end {
                g.active = true;
                drop(g);
                return Some(seg);
            }
        }

        let mut best_idx: Option<usize> = None;
        let mut best_remaining: u64 = 0;
        let mut total_remaining: u64 = 0;

        for (idx, seg) in st.segments.iter().enumerate() {
            let g = seg.bounds.lock().unwrap();
            let rem = g.end.saturating_sub(g.claimed);
            total_remaining = total_remaining.saturating_add(rem);
            if g.active && rem > best_remaining {
                best_remaining = rem;
                best_idx = Some(idx);
            }
        }

        if let Some(idx) = best_idx {
            let effective_min = if total_remaining <= self.min_split_bytes.saturating_mul(4) {
                self.tail_min_split_bytes
            } else {
                self.min_split_bytes
            };
            if best_remaining >= effective_min {
                if let Some((mid, old_end)) = st.segments[idx].try_split(effective_min) {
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
    /// Rolls back any unflushed bytes, re-queues if incomplete, and wakes standby workers.
    pub fn release_work(&self, seg: &Arc<SegmentHandle>, requeue_if_incomplete: bool) -> u64 {
        let rolled_back = {
            let mut g = seg.bounds.lock().unwrap();
            let lost = g.claimed.saturating_sub(g.flushed);
            g.claimed = g.flushed;
            g.active = false;
            lost
        };

        let mut wake = false;
        if requeue_if_incomplete {
            let (flushed, end) = seg.flushed_range();
            if flushed < end {
                let mut st = self.state.lock().unwrap();
                st.pending.push_back(seg.clone());
                wake = true;
            }
        }
        if wake || self.is_all_done() {
            self.notify.notify_waiters();
        }
        rolled_back
    }

    pub fn is_all_done(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.pending.is_empty()
            && st.segments.iter().all(|s| {
                let g = s.bounds.lock().unwrap();
                g.flushed >= g.end
            })
    }

    /// Confirmed disk-flushed bytes across all segments.
    pub fn downloaded_bytes(&self) -> u64 {
        let st = self.state.lock().unwrap();
        st.segments
            .iter()
            .map(|s| {
                let g = s.bounds.lock().unwrap();
                g.flushed.saturating_sub(s.start)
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
    fn test_dynamic_midpoint_stealing_and_unflushed_rollback() {
        let total = 10 * 1024 * 1024; // 10 MiB
        let sched = DynamicScheduler::new(total, 2, 256 * 1024);

        let w1 = sched.acquire_work().unwrap();
        let w2 = sched.acquire_work().unwrap();

        // Simulate w1 claiming 256 KiB into RAM without flushing, then crashing/timing out!
        let (_, claimed_len) = w1.claim(256 * 1024).unwrap();
        assert_eq!(claimed_len, 256 * 1024);
        assert_eq!(sched.downloaded_bytes(), 0); // Not flushed yet -> 0 persisted bytes!

        // Worker 2 finishes and flushes fast!
        while let Some((_, take)) = w2.claim(64 * 1024) {
            w2.commit_flushed(take as u64);
        }
        sched.release_work(&w2, false);

        // Worker 2 steals upper half of Worker 1's remaining work (above w1.claimed)!
        let w3 = sched.acquire_work().expect("should steal from w1");
        assert!(w3.start > w1.start + 256 * 1024);
        assert_eq!(w1.current_range().1, w3.start);

        // Now w1 errors out before flushing its 256 KiB RAM buffer!
        let lost = sched.release_work(&w1, true);
        assert_eq!(lost, 256 * 1024);

        // Re-acquiring w1 resumes cleanly from byte 0 (flushed watermark), leaving zero holes!
        let w1_retry = sched.acquire_work().expect("requeued w1");
        assert_eq!(w1_retry.current_range().0, 0);
        while let Some((_, take)) = w1_retry.claim(64 * 1024) {
            w1_retry.commit_flushed(take as u64);
        }
        sched.release_work(&w1_retry, false);

        while let Some((_, take)) = w3.claim(64 * 1024) {
            w3.commit_flushed(take as u64);
        }
        sched.release_work(&w3, false);

        assert!(sched.is_all_done());
        assert_eq!(sched.downloaded_bytes(), total);

        // Verify contiguous non-overlapping coverage across `[0, total)`.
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
