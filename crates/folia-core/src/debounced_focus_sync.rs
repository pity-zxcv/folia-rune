//! State machine of `useDebouncedFocusSync` with timeout execution injected.

/// Locally immediate focus value with upstream's debounced parent synchronization.
#[derive(Clone, Debug)]
pub struct DebouncedFocusSync {
    prop_value: f64,
    local_value: f64,
    now_ms: f64,
    pending: Option<(f64, f64)>,
}

impl DebouncedFocusSync {
    pub fn new(prop_value: f64) -> Self {
        Self { prop_value, local_value: prop_value, now_ms: 0.0, pending: None }
    }

    pub fn local_value(&self) -> f64 {
        self.local_value
    }

    /// The prop-sync effect: external parent writes replace the local value and cancel pending writes.
    pub fn sync_prop(&mut self, prop_value: f64) {
        self.prop_value = prop_value;
        self.local_value = prop_value;
        self.pending = None;
    }

    /// The returned local setter. A value equal to the current prop schedules no parent write.
    pub fn set_local(&mut self, value: f64, delay_ms: f64) {
        self.local_value = value;
        self.pending = (value != self.prop_value).then_some((value, self.now_ms + delay_ms));
    }

    /// Advances the injected clock and returns each parent value whose timeout fired, in order.
    pub fn advance(&mut self, elapsed_ms: f64) -> Vec<f64> {
        self.now_ms += elapsed_ms;
        if let Some((value, deadline)) = self.pending {
            if self.now_ms >= deadline {
                self.pending = None;
                return vec![value];
            }
        }
        Vec::new()
    }
}
