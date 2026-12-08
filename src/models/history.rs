use std::collections::VecDeque;

/// Historial corto en memoria (ring buffer) para dibujar sparklines.
/// Con una muestra por segundo, 900 muestras son 15 minutos y ocupan ~3,6 KB.
#[derive(Debug, Clone)]
pub struct History {
    samples: VecDeque<f32>,
    capacity: usize,
}

/// 15 minutos a 1 muestra por segundo
pub const LOCAL_HISTORY_LEN: usize = 900;
/// 15 minutos a 1 muestra cada 5 segundos (intervalo por defecto de los nodos)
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

    /// Muestras de la más vieja a la más nueva.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.samples.iter().copied()
    }

    pub fn max(&self) -> f32 {
        self.samples.iter().copied().fold(0.0, f32::max)
    }

    /// Últimas `width` muestras escaladas a u64 (formato que espera `Sparkline`).
    /// `scale` multiplica el valor para conservar decimales (p. ej. 10.0 para %).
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
