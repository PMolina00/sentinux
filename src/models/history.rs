use std::collections::VecDeque;

/// Short in-memory history (ring buffer) for drawing sparklines.
/// At one sample per second, 900 samples cover 15 minutes and take ~3.6 KB.
#[derive(Debug, Clone)]
pub struct History {
    samples: VecDeque<f32>,
    capacity: usize,
}

/// 15 minutes at 1 sample per second.
pub const LOCAL_HISTORY_LEN: usize = 900;
/// 15 minutes at 1 sample every 5 seconds (default node interval).
pub const REMOTE_HISTORY_LEN: usize = 180;

impl History {
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity.min(1024)),
            capacity: capacity.max(1),
        }
    }

    pub fn push(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn last(&self) -> Option<f32> {
        self.samples.back().copied()
    }

    /// Samples from oldest to newest.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.samples.iter().copied()
    }

    pub fn max(&self) -> f32 {
        self.samples.iter().copied().fold(0.0, f32::max)
    }

    /// Last `width` samples scaled to u64 (the format `Sparkline` expects).
    /// `scale` multiplies the value to keep decimals (e.g. 10.0 for %).
    pub fn tail_u64(&self, width: usize, scale: f32) -> Vec<u64> {
        let skip = self.samples.len().saturating_sub(width);
        self.samples
            .iter()
            .skip(skip)
            .map(|v| (v.max(0.0) * scale) as u64)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_drops_oldest_and_ignores_nan() {
        let mut h = History::new(3);
        for v in [1.0, 2.0, f32::NAN, 3.0, 4.0] {
            h.push(v);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.tail_u64(10, 1.0), vec![2, 3, 4]);
        assert_eq!(h.tail_u64(2, 1.0), vec![3, 4]);
        assert_eq!(h.last(), Some(4.0));
        assert_eq!(h.max(), 4.0);
    }
}
