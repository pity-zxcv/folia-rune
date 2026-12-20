//! Scratchpad queue-order pure logic — verbatim port of
//! `components/app/scratchpad/queueOrder.ts`.

/// `moveBlockToIndex`: move the items at `indices` (keeping their relative
/// order) as one block to the `target_index`-th gap among the remaining items
/// (0 = front, len of the rest = back — the canvas drop counts gaps this way).
/// Order unchanged: returns the input clone (upstream returns the same array;
/// identity is meaningless across the FFI).
pub fn move_block_to_index<T: Clone + PartialEq>(items: &[T], indices: &[usize], target_index: i64) -> Vec<T> {
    let mut picked: Vec<usize> = indices.iter().copied().filter(|index| *index < items.len()).collect();
    picked.sort_unstable();
    picked.dedup();
    if picked.is_empty() {
        return items.to_vec();
    }
    let remaining: Vec<T> =
        items.iter().enumerate().filter(|(index, _)| !picked.contains(index)).map(|(_, item)| item.clone()).collect();
    let insert_at = (target_index.max(0) as usize).min(remaining.len());
    let mut next = remaining[..insert_at].to_vec();
    next.extend(picked.iter().map(|index| items[*index].clone()));
    next.extend_from_slice(&remaining[insert_at..]);
    next
}

/// `rebaseOrder`: re-attach a draft order onto a refreshed queue. `next` must
/// be the same key sequence as `base` (restarts swap the playing entry for a
/// new object at the same position); a genuine reorder/enqueue/remove returns
/// None.
pub fn rebase_order<T: Clone + PartialEq>(
    base: &[T],
    order: &[T],
    next: &[T],
    key_of: impl Fn(&T) -> String,
) -> Option<Vec<T>> {
    if base.len() != next.len() || order.len() != base.len() {
        return None;
    }
    if !base.iter().zip(next.iter()).all(|(item, other)| key_of(item) == key_of(other)) {
        return None;
    }
    let mut rebased = Vec::with_capacity(order.len());
    for item in order {
        let position = base.iter().position(|base_item| base_item == item)?;
        rebased.push(next[position].clone());
    }
    Some(rebased)
}

pub const QUEUE_SETTLE_MS: i64 = 700;

/// `createQueueOrderDraft` — the reorder-draft state machine, timer-free:
/// the caller's frame loop supplies `now_ms` and fires `tick` to commit a
/// settled draft. Keys identify songs across object replacement (a new
/// playback object for the same song keeps the draft alive).
#[derive(Debug, Clone, PartialEq)]
pub struct QueueOrderDraft {
    /// The draft: (base keys, draft order keys) — playback keys upstream.
    pub draft: Option<(Vec<String>, Vec<String>)>,
    /// Wall-ms the draft last settled; None while a drag holds the timer.
    pub settle_deadline: Option<i64>,
    /// Whether the timer is stopped by an active hold.
    pub held: bool,
}

impl Default for QueueOrderDraft {
    fn default() -> Self {
        Self { draft: None, settle_deadline: None, held: false }
    }
}

impl QueueOrderDraft {
    /// `place`: a drop landed — the order becomes the draft and the settle
    /// timer restarts. A drop that can't rebase onto the live queue is
    /// dropped itself (returns false).
    pub fn place(&mut self, order_keys: Vec<String>, queue_keys: &[String], now_ms: i64) -> bool {
        let from = self.draft.as_ref().map(|(base, _)| base.clone()).unwrap_or_else(|| queue_keys.to_vec());
        let Some(rebased) = rebase_order(&from, &order_keys, queue_keys, |k| k.clone()) else {
            self.discard();
            return false;
        };
        self.draft = Some((queue_keys.to_vec(), rebased));
        self.settle_deadline = Some(now_ms + QUEUE_SETTLE_MS);
        self.held = false;
        true
    }

    /// `hold`: a drag pressed down — the timer stops.
    pub fn hold(&mut self) {
        self.held = true;
    }

    /// `resume`: the drag ended without a drop — the timer picks back up.
    pub fn resume(&mut self, now_ms: i64) {
        self.held = false;
        if self.draft.is_some() && self.settle_deadline.is_none() {
            self.settle_deadline = Some(now_ms + QUEUE_SETTLE_MS);
        }
    }

    /// `discard`: drop the draft without committing.
    pub fn discard(&mut self) {
        self.draft = None;
        self.settle_deadline = None;
        self.held = false;
    }

    /// `sync`: the live queue changed — rebase the draft onto it or drop it.
    pub fn sync(&mut self, queue_keys: &[String]) {
        let Some((base, order)) = self.draft.clone() else { return };
        if base == queue_keys {
            return;
        }
        match rebase_order(&base, &order, queue_keys, |k| k.clone()) {
            Some(rebased) => {
                self.draft = Some((queue_keys.to_vec(), rebased));
            }
            None => {
                self.discard();
            }
        }
    }

    /// `tick`: the frame pump — past the deadline (and not held) the draft
    /// commits. Returns the order to write into the queue, if any.
    pub fn tick(&mut self, now_ms: i64) -> Option<Vec<String>> {
        if self.held {
            return None;
        }
        let deadline = self.settle_deadline?;
        if now_ms < deadline {
            return None;
        }
        self.flush()
    }

    /// `flush`: commit immediately (before play clicks / page leave).
    pub fn flush(&mut self) -> Option<Vec<String>> {
        let (_, order) = self.draft.take()?;
        self.settle_deadline = None;
        self.held = false;
        Some(order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_block_verbatim() {
        let items = vec!["a", "b", "c", "d", "e"];
        // Move b,c to the back gap.
        assert_eq!(move_block_to_index(&items, &[1, 2], 3), vec!["a", "d", "e", "b", "c"]);
        // Move to front.
        assert_eq!(move_block_to_index(&items, &[3], 0), vec!["d", "a", "b", "c", "e"]);
        // Out-of-range and duplicate indices are filtered/deduped.
        assert_eq!(
            move_block_to_index(&items, &[1, 1, 9], 1),
            vec!["a", "b", "c", "d", "e"].iter().map(|x| *x).collect::<Vec<_>>()[..1]
                .to_vec()
                .into_iter()
                .chain(["b"])
                .chain(["c", "d", "e"])
                .collect::<Vec<_>>()
        );
        // Empty picked returns input.
        assert_eq!(move_block_to_index(&items, &[], 2), items);
        // Negative target clamps to 0.
        assert_eq!(move_block_to_index(&items, &[4], -5), vec!["e", "a", "b", "c", "d"]);
    }

    #[test]
    fn rebase_verbatim() {
        let base = vec!["a".to_string(), "b".to_string()];
        let order = base.clone();
        // Same keys, new objects — rebased onto next.
        let next = vec!["a".to_string(), "b".to_string()];
        let key = |s: &String| s.clone();
        assert_eq!(rebase_order(&base, &order, &next, key), Some(next.clone()));
        // Length mismatch — None.
        assert_eq!(rebase_order(&base, &order, &base[..1], key), None);
        // Key mismatch — None.
        let other = vec!["x".to_string(), "b".to_string()];
        assert_eq!(rebase_order(&base, &order, &other, key), None);
    }

    #[test]
    fn draft_machine_verbatim() {
        // place starts the settle timer; tick before the deadline commits nothing.
        let mut machine = QueueOrderDraft::default();
        let queue = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let order = vec!["b".to_string(), "a".to_string(), "c".to_string()];
        assert!(machine.place(order.clone(), &queue, 1000));
        assert!(machine.tick(1000 + QUEUE_SETTLE_MS - 1).is_none());
        assert_eq!(machine.tick(1000 + QUEUE_SETTLE_MS), Some(order.clone()));
        assert!(machine.draft.is_none());

        // hold stops the timer; a held draft never commits.
        let mut machine = QueueOrderDraft::default();
        assert!(machine.place(order.clone(), &queue, 1000));
        machine.hold();
        assert!(machine.tick(1000 + QUEUE_SETTLE_MS + 100).is_none());
        machine.resume(2000);
        assert_eq!(machine.tick(2000 + QUEUE_SETTLE_MS), Some(order.clone()));

        // sync rebases across object replacement (same keys) but drops on a
        // genuine order change.
        let mut machine = QueueOrderDraft::default();
        assert!(machine.place(order.clone(), &queue, 1000));
        machine.sync(&queue.clone());
        assert!(machine.draft.is_some());
        machine.sync(&queue[..2]);
        assert!(machine.draft.is_none());

        // flush commits immediately, discard drops silently.
        let mut machine = QueueOrderDraft::default();
        assert!(machine.place(order.clone(), &queue, 1000));
        assert_eq!(machine.flush(), Some(order));
        let mut machine = QueueOrderDraft::default();
        machine.discard();
        assert_eq!(machine.flush(), None);
    }
}
