use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Wait-free single-producer, single-consumer (SPSC) bounded ring buffer for real-time audio.
/// Producer (`write`) owns `tail`; consumer (`read`) owns `head`.
/// Never blocks WASAPI callbacks with OS locks: overflow drops excess samples to bound latency,
/// and underruns zero-fill the output buffer.
pub struct AudioQueue {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    capacity: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicU64,
    underruns: AtomicU64,
    primed: AtomicBool,
}

// SAFETY: Single producer writes only slots in `[tail, head + capacity)` and publishes `tail`
// with Release ordering; single consumer reads only slots in `[head, tail)` after Acquire load
// of `tail`, and publishes `head` with Release ordering. Disjoint slot ownership prevents races.
unsafe impl Sync for AudioQueue {}
unsafe impl Send for AudioQueue {}

impl AudioQueue {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "AudioQueue capacity must be > 0");
        // Power-of-two backing buffer (>= capacity + 1) for fast bitmask wrap.
        let backing = (capacity + 1).next_power_of_two();
        let mut vec = Vec::with_capacity(backing);
        for _ in 0..backing {
            vec.push(UnsafeCell::new(0.0));
        }
        Self {
            buf: vec.into_boxed_slice(),
            mask: backing - 1,
            capacity,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            primed: AtomicBool::new(false),
        }
    }

    pub fn count(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    pub fn dropped_samples(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    /// Producer-only write. If the queue is full, drops excess samples without blocking.
    pub fn write(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Relaxed);
        let used = tail.wrapping_sub(head);
        let free = self.capacity.saturating_sub(used);

        let to_write = samples.len().min(free);
        let dropped_now = samples.len() - to_write;
        if dropped_now > 0 {
            self.dropped
                .fetch_add(dropped_now as u64, Ordering::Relaxed);
        }

        // Write the newest `to_write` samples when overflowing so audio stays as fresh as possible.
        let src = &samples[dropped_now..];
        for (i, &sample) in src.iter().enumerate() {
            let idx = tail.wrapping_add(i) & self.mask;
            // SAFETY: Slot `idx` is outside `[head, tail)`, owned exclusively by producer.
            unsafe {
                *self.buf[idx].get() = sample;
            }
        }

        self.tail
            .store(tail.wrapping_add(to_write), Ordering::Release);
        self.primed.store(true, Ordering::Release);
    }

    /// Consumer-only read. Zero-fills any missing samples on underrun.
    pub fn read(&self, target: &mut [f32]) -> usize {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.head.load(Ordering::Relaxed);
        let avail = tail.wrapping_sub(head);
        let take = target.len().min(avail);

        for (i, slot) in target.iter_mut().take(take).enumerate() {
            let idx = head.wrapping_add(i) & self.mask;
            // SAFETY: Slot `idx` is in `[head, tail)`, published by producer with Release.
            *slot = unsafe { *self.buf[idx].get() };
        }
        target[take..].fill(0.0);

        self.head.store(head.wrapping_add(take), Ordering::Release);
        if self.primed.load(Ordering::Acquire) && take < target.len() {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }
        target.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn fifo_overflow_and_underrun() {
        let q = AudioQueue::new(4);
        q.write(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(q.dropped_samples(), 2);
        assert_eq!(q.count(), 4);

        let mut out = [0.0f32; 6];
        q.read(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0, 0.0, 0.0]);
        assert_eq!(q.underruns(), 1);
        assert_eq!(q.count(), 0);
    }

    #[test]
    fn spsc_concurrent_stress_stays_bounded() {
        let q = Arc::new(AudioQueue::new(1440));
        let q_prod = Arc::clone(&q);
        let prod = thread::spawn(move || {
            let frame = [0.25f32; 480];
            for _ in 0..5000 {
                q_prod.write(&frame);
            }
        });
        let mut out = [0.0f32; 480];
        for _ in 0..5000 {
            q.read(&mut out);
            assert!(out.iter().all(|s| s.is_finite()));
            assert!(q.count() <= 1440);
        }
        prod.join().unwrap();
    }
}
