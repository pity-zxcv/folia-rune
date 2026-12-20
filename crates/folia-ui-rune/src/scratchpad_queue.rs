//! Scratchpad queue-order pure logic, ported from Electron
//! `components/app/scratchpad/queueOrder.ts` and the host-independent
//! `createQueueOrderDraft` state machine of `useQueueOrderDraft.ts`. Timers
//! are host-owned: the machine exposes `timer_running()` and the host calls
//! `timeout()` when its settle timer fires.
//!
//! Deviation notes: upstream matches entries by object identity (`Map` keyed
//! on the base object); the port matches by the caller-supplied playback key,
//! positional scan order. For distinct keys — the realistic case, and every
//! upstream test — the behavior is identical. Upstream's `base === next`
//! reference-equality shortcut is subsumed: a structurally identical queue
//! rebases to the identity mapping anyway.

/// 停手多久才提交（ms）。
pub const QUEUE_SETTLE_MS: u64 = 700;

/// `moveBlockToIndex` verbatim: move the picked indices (keeping their
/// relative order) as one block to `target_index` counted within the
/// remaining items (0 is the front, the remaining count the back; fractional
/// targets round the JS way). Returns the reordered vector; callers compare
/// for equality to detect no-ops (upstream returns the same array reference).
pub fn move_block_to_index<T: Clone>(items: &[T], indices: &[usize], target_index: f64) -> Vec<T> {
    let mut picked: Vec<usize> = indices.to_vec();
    picked.sort_unstable();
    picked.dedup();
    picked.retain(|index| *index < items.len());
    if picked.is_empty() {
        return items.to_vec();
    }
    let remaining: Vec<T> = items
        .iter()
        .enumerate()
        .filter(|(index, _)| !picked.contains(index))
        .map(|(_, item)| item.clone())
        .collect();
    let insert_at = (target_index.round().max(0.0) as usize).min(remaining.len());
    let mut next: Vec<T> = remaining[..insert_at].to_vec();
    for index in &picked {
        next.push(items[*index].clone());
    }
    next.extend_from_slice(&remaining[insert_at..]);
    next
}

/// `rebaseOrder` verbatim (keyed variant): when `next` is the same key
/// sequence as `base` — entries swapped for fresh objects in place — swap
/// each entry of `order` for the object at its position in `next`. `None`
/// when the queue really changed.
pub fn rebase_order<T: Clone, K: PartialEq>(
    base: &[T],
    order: &[T],
    next: &[T],
    key_of: impl Fn(&T) -> K,
) -> Option<Vec<T>> {
    if base.len() != next.len() || order.len() != base.len() {
        return None;
    }
    if !base.iter().zip(next.iter()).all(|(item, other)| key_of(item) == key_of(other)) {
        return None;
    }
    let mut rebased = Vec::with_capacity(order.len());
    'outer: for item in order {
        let key = key_of(item);
        for (index, base_item) in base.iter().enumerate() {
            if key_of(base_item) == key {
                rebased.push(next[index].clone());
                continue 'outer;
            }
        }
        return None;
    }
    Some(rebased)
}

/// The queue the draft was derived from plus the uncommitted order.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueDraft<T> {
    pub base: Vec<T>,
    pub order: Vec<T>,
}

/// `createQueueOrderDraft` verbatim, host-independent. The host owns the
/// settle timer: after `place`/`resume` report `timer_running() == true` it
/// starts a `settle_ms` clock and calls `timeout()` when it fires; `hold`,
/// `discard` and `flush` report `false` and the host stops the clock.
pub struct QueueOrderDraftMachine<T: Clone + 'static, K: PartialEq + 'static> {
    read_queue: Box<dyn Fn() -> Vec<T>>,
    commit: Box<dyn Fn(Vec<T>)>,
    on_change: Box<dyn Fn(Option<QueueDraft<T>>)>,
    key_of: Box<dyn Fn(&T) -> K>,
    draft: Option<QueueDraft<T>>,
    timer_running: bool,
}

impl<T: Clone + 'static, K: PartialEq + 'static> QueueOrderDraftMachine<T, K> {
    pub fn new(
        read_queue: impl Fn() -> Vec<T> + 'static,
        commit: impl Fn(Vec<T>) + 'static,
        on_change: impl Fn(Option<QueueDraft<T>>) + 'static,
        key_of: impl Fn(&T) -> K + 'static,
    ) -> Self {
        Self {
            read_queue: Box::new(read_queue),
            commit: Box::new(commit),
            on_change: Box::new(on_change),
            key_of: Box::new(key_of),
            draft: None,
            timer_running: false,
        }
    }

    pub fn draft(&self) -> Option<&QueueDraft<T>> {
        self.draft.as_ref()
    }

    /// 计时该不该走着：true 时宿主开/重开 settle 钟，false 时停掉。
    pub fn timer_running(&self) -> bool {
        self.timer_running
    }

    fn set(&mut self, next: Option<QueueDraft<T>>) {
        self.draft = next;
        (self.on_change)(self.draft.clone());
    }

    /// 草稿跟上这一份队列：接得上就接，接不上就放弃。
    pub fn sync(&mut self, queue: &[T]) {
        let Some(draft) = self.draft.clone() else { return };
        // upstream shortcut `draft.base === queue` is reference identity; a
        // structurally identical queue rebases to the identity mapping, so
        // the behavior is the same without the shortcut.
        match rebase_order(&draft.base, &draft.order, queue, |item| (self.key_of)(item)) {
            Some(order) => self.set(Some(QueueDraft { base: queue.to_vec(), order })),
            None => {
                self.timer_running = false;
                self.set(None);
            }
        }
    }

    /// 立刻提交（没有草稿时什么都不做）。
    pub fn flush(&mut self) {
        self.timer_running = false;
        let queue = (self.read_queue)();
        self.sync(&queue);
        let Some(current) = self.draft.clone() else { return };
        self.set(None);
        (self.commit)(current.order);
    }

    /// 宿主的 settle 钟到点：与 flush 同（upstream 计时器直接触发 flush）。
    pub fn timeout(&mut self) {
        if self.timer_running {
            self.flush();
        }
    }

    /// 松手：换成这个顺序，重新计时。
    pub fn place(&mut self, order: Vec<T>) {
        let queue = (self.read_queue)();
        let from = self.draft.as_ref().map(|draft| draft.base.clone()).unwrap_or_else(|| queue.clone());
        match rebase_order(&from, &order, &queue, |item| (self.key_of)(item)) {
            Some(rebased) => {
                self.set(Some(QueueDraft { base: queue, order: rebased }));
                self.timer_running = true;
            }
            None => {
                self.timer_running = false;
                self.set(None);
            }
        }
    }

    /// 又按下开始拖：计时先停。
    pub fn hold(&mut self) {
        self.timer_running = false;
    }

    /// 拖动结束了却没放下：有草稿又没在计时的话，接着计时。
    pub fn resume(&mut self) {
        if self.draft.is_some() && !self.timer_running {
            self.timer_running = true;
        }
    }

    /// 放弃草稿，不提交。
    pub fn discard(&mut self) {
        self.timer_running = false;
        if self.draft.is_some() {
            self.set(None);
        }
    }
}
