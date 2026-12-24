use std::sync::Mutex;

struct QueueState {
    data: Vec<f32>,
    head: usize,
    count: usize,
    dropped: u64,
    underruns: u64,
    primed: bool,
}

/// Bounded FIFO sample queue with zero-fill underruns and oldest-sample drop on overflow.
pub struct AudioQueue {
    inner: Mutex<QueueState>,
}

impl AudioQueue {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "AudioQueue capacity must be > 0");
        Self {
            inner: Mutex::new(QueueState {
                data: vec![0.0; capacity],
                head: 0,
                count: 0,
                dropped: 0,
                underruns: 0,
                primed: false,
            }),
        }
    }

    pub fn count(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).count
    }

    pub fn dropped_samples(&self) -> u64 {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).dropped
    }

    pub fn underruns(&self) -> u64 {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).underruns
    }

    pub fn write(&self, mut samples: &[f32]) {
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let cap = s.data.len();
        if samples.len() > cap {
            let skip = samples.len() - cap;
            s.dropped += skip as u64;
            samples = &samples[skip..];
        }
        let overflow = (s.count + samples.len()).saturating_sub(cap);
        if overflow > 0 {
            s.head = (s.head + overflow) % cap;
            s.count -= overflow;
            s.dropped += overflow as u64;
        }
        let tail = (s.head + s.count) % cap;
        let first = samples.len().min(cap - tail);
        s.data[tail..tail + first].copy_from_slice(&samples[..first]);
        let rest = samples.len() - first;
        if rest > 0 {
            s.data[..rest].copy_from_slice(&samples[first..]);
        }
        s.count += samples.len();
        s.primed = true;
    }

    pub fn read(&self, target: &mut [f32]) -> usize {
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let cap = s.data.len();
        let take = target.len().min(s.count);
        let first = take.min(cap - s.head);
        target[..first].copy_from_slice(&s.data[s.head..s.head + first]);
        let rest = take - first;
        if rest > 0 {
            target[first..take].copy_from_slice(&s.data[..rest]);
        }
        target[take..].fill(0.0);
        s.head = (s.head + take) % cap;
        s.count -= take;
        if s.primed && take < target.len() {
            s.underruns += 1;
        }
        target.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
