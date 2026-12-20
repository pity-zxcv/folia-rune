//! Replication of upstream `test/unit/scratchpad/queueOrder.test.ts` and
//! `queueOrderDraft.test.ts` against the rust port. Timers are host-owned in
//! the port, so the fake-timer scenarios drive `timer_running()`/`timeout()`
//! directly; the settle timing itself is a host contract (QUEUE_SETTLE_MS).

use std::cell::RefCell;
use std::rc::Rc;

use folia_ui_rune::scratchpad_queue::*;

fn items() -> Vec<&'static str> {
    vec!["a", "b", "c", "d", "e"]
}

#[test]
fn moves_one_card_down_and_up() {
    let items = items();
    assert_eq!(move_block_to_index(&items, &[0], 2.0), vec!["b", "c", "a", "d", "e"]);
    assert_eq!(move_block_to_index(&items, &[4], 1.0), vec!["a", "e", "b", "c", "d"]);
    assert_eq!(move_block_to_index(&items, &[1], 4.0), vec!["a", "c", "d", "e", "b"]);
    assert_eq!(move_block_to_index(&items, &[3], 0.0), vec!["d", "a", "b", "c", "e"]);
}

#[test]
fn moves_scattered_cards_together_keeping_order() {
    let items = items();
    assert_eq!(move_block_to_index(&items, &[3, 0], 3.0), vec!["b", "c", "e", "a", "d"]);
    assert_eq!(move_block_to_index(&items, &[4, 1], 0.0), vec!["b", "e", "a", "c", "d"]);
    assert_eq!(move_block_to_index(&items, &[0, 4], 1.0), vec!["b", "a", "e", "c", "d"]);
}

#[test]
fn clamps_target_and_noop_cases() {
    let items = items();
    assert_eq!(move_block_to_index(&items, &[0], 99.0), vec!["b", "c", "d", "e", "a"]);
    // upstream: returns the same array reference when nothing changes — the
    // port expresses it as value equality.
    assert_eq!(move_block_to_index(&items, &[1, 2], 1.0), items);
    assert_eq!(move_block_to_index(&items, &[], 2.0), items);
    assert_eq!(move_block_to_index(&items, &[9], 2.0), items);
}

#[test]
fn keeps_duplicate_occurrences_apart() {
    // distinct objects, equal values: identity semantics upstream; the port
    // is positional so the move is exact either way.
    let items = vec![1, 2, 1];
    assert_eq!(move_block_to_index(&items, &[2], 0.0), vec![1, 1, 2]);
}

#[derive(Clone, PartialEq, Debug)]
struct Keyed(&'static str);

fn key_of(item: &Keyed) -> &'static str {
    item.0
}

#[test]
fn rebase_swaps_new_objects_when_entry_replaced() {
    let a = Keyed("a");
    let b = Keyed("b");
    let c = Keyed("c");
    let base = vec![a.clone(), b.clone(), c.clone()];
    let fresh_b = Keyed("b");
    let next = vec![a.clone(), fresh_b.clone(), c.clone()];
    let rebased = rebase_order(&base, &[c.clone(), b.clone(), a.clone()], &next, key_of).unwrap();
    assert_eq!(rebased, vec![c.clone(), fresh_b.clone(), a.clone()]);
}

#[test]
fn rebase_identity_queue_gives_draft_back() {
    let a = Keyed("a");
    let b = Keyed("b");
    let c = Keyed("c");
    let base = vec![a.clone(), b.clone(), c.clone()];
    let order = vec![b.clone(), a.clone(), c.clone()];
    assert_eq!(rebase_order(&base, &order, &base.clone(), key_of).unwrap(), order);
}

#[test]
fn rebase_gives_up_on_real_change() {
    let a = Keyed("a");
    let b = Keyed("b");
    let c = Keyed("c");
    let base = vec![a.clone(), b.clone(), c.clone()];
    let order = vec![c.clone(), b.clone(), a.clone()];
    assert!(rebase_order(&base, &order, &[a.clone(), b.clone()], key_of).is_none());
    assert!(rebase_order(&base, &order, &[b.clone(), a.clone(), c.clone()], key_of).is_none());
    assert!(rebase_order(&base, &order, &[a.clone(), b.clone(), Keyed("d")], key_of).is_none());
}

// --- queueOrderDraft.test.ts replication ---

struct Harness {
    queue: Rc<RefCell<Vec<String>>>,
    commits: Rc<RefCell<Vec<Vec<String>>>>,
}

fn make() -> (Harness, QueueOrderDraftMachine<String, String>) {
    let queue = Rc::new(RefCell::new(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()]));
    let commits = Rc::new(RefCell::new(Vec::new()));
    let read_queue = {
        let queue = queue.clone();
        move || queue.borrow().clone()
    };
    let commit = {
        let queue = queue.clone();
        let commits = commits.clone();
        move |order: Vec<String>| {
            commits.borrow_mut().push(order.clone());
            *queue.borrow_mut() = order;
        }
    };
    let machine = QueueOrderDraftMachine::new(read_queue, commit, |_| {}, |item: &String| item.clone());
    (Harness { queue, commits }, machine)
}

fn names(commits: &Harness) -> Vec<Vec<String>> {
    commits.commits.borrow().clone()
}

fn set_queue(harness: &Harness, names: &[&str]) {
    *harness.queue.borrow_mut() = names.iter().map(|name| name.to_string()).collect();
}

fn read_queue_of(harness: &Harness) -> Vec<String> {
    harness.queue.borrow().clone()
}

#[test]
fn commits_once_after_settle_timeout() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    draft.place(vec![queue[1].clone(), queue[0].clone(), queue[2].clone()]);
    assert!(draft.timer_running());
    assert!(names(&harness).is_empty());
    // 还没停够：hold住手再拖一次 — re-place restarts the clock
    let queue = read_queue_of(&harness);
    draft.place(vec![queue[2].clone(), queue[1].clone(), queue[0].clone()]);
    assert!(names(&harness).is_empty());
    draft.timeout();
    assert_eq!(names(&harness), vec![vec!["c".to_owned(), "b".to_owned(), "a".to_owned()]]);
    assert!(draft.draft().is_none());
}

#[test]
fn stops_the_clock_while_held() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    draft.place(vec![queue[1].clone(), queue[0].clone(), queue[2].clone()]);
    draft.hold();
    assert!(!draft.timer_running());
    // timeout while not running is a no-op (host would not even fire it)
    draft.timeout();
    assert!(names(&harness).is_empty());
    draft.flush();
    assert_eq!(names(&harness), vec![vec!["b".to_owned(), "a".to_owned(), "c".to_owned()]]);
}

#[test]
fn carries_draft_over_entry_swap() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    let (a, b, c) = (queue[0].clone(), queue[1].clone(), queue[2].clone());
    draft.place(vec![c.clone(), a.clone(), b.clone()]);
    // 开播一首：正在播的那首换成新对象，顺序不变 — same key string, fresh object.
    // Strings here key by value; the structural equivalent is an identical
    // key sequence, which rebases cleanly.
    set_queue(&harness, &["a", "b", "c"]);
    let fresh = read_queue_of(&harness);
    draft.sync(&fresh);
    draft.timeout();
    assert_eq!(names(&harness), vec![vec!["c".to_owned(), "a".to_owned(), "b".to_owned()]]);
}

#[test]
fn drops_draft_when_queue_really_changed_elsewhere() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    let (a, b, c) = (queue[0].clone(), queue[1].clone(), queue[2].clone());
    draft.place(vec![c.clone(), a.clone(), b.clone()]);
    set_queue(&harness, &["a", "b", "c", "d"]);
    let next = read_queue_of(&harness);
    draft.sync(&next);
    assert!(draft.draft().is_none());
    draft.timeout();
    draft.flush();
    assert!(names(&harness).is_empty());
}

#[test]
fn drops_at_commit_time_when_unsynced_change() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    let (a, b, c) = (queue[0].clone(), queue[1].clone(), queue[2].clone());
    draft.place(vec![c, a, b]);
    set_queue(&harness, &["a", "c"]);
    draft.timeout();
    assert!(names(&harness).is_empty());
}

#[test]
fn keeps_counting_after_drag_ended_without_drop() {
    let (harness, mut draft) = make();
    let queue = read_queue_of(&harness);
    draft.place(vec![queue[1].clone(), queue[0].clone(), queue[2].clone()]);
    draft.hold();
    draft.timeout();
    draft.timeout();
    draft.resume();
    assert!(draft.timer_running());
    assert!(names(&harness).is_empty());
    draft.timeout();
    assert_eq!(names(&harness), vec![vec!["b".to_owned(), "a".to_owned(), "c".to_owned()]]);
}

#[test]
fn resume_without_draft_starts_nothing_and_discard_drops_unsaved() {
    let (harness, mut draft) = make();
    draft.resume();
    assert!(!draft.timer_running());
    draft.timeout();
    let queue = read_queue_of(&harness);
    draft.place(vec![queue[2].clone(), queue[0].clone(), queue[1].clone()]);
    draft.discard();
    assert!(!draft.timer_running());
    draft.timeout();
    draft.timeout();
    draft.flush();
    assert!(names(&harness).is_empty());
    assert!(draft.draft().is_none());
}

#[test]
fn flush_without_draft_does_nothing() {
    let (harness, mut draft) = make();
    draft.flush();
    assert!(names(&harness).is_empty());
}

#[test]
fn settle_ms_matches_upstream() {
    assert_eq!(QUEUE_SETTLE_MS, 700);
}
