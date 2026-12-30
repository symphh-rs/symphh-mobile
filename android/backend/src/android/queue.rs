//! The queue the dispatcher's tasks wait in. GPUI has one, which 0.3.0 leaves
//! out on Android, so this one goes by the same names. Written for sympHH, it
//! is no part of the proposed backend.
//!
//! Tasks of one priority leave in the order they came. While all three have
//! some, six of ten that leave are of high priority, three of medium and one
//! of low, as in GPUI, only in a fixed order and not by chance.

use std::{
    collections::VecDeque,
    sync::Arc,
};

use gpui::Priority;
use parking_lot::{Condvar, Mutex};

const HIGH: usize = 0;
const MEDIUM: usize = 1;
const LOW: usize = 2;

/// Whose turn it is. A turn nobody waits for goes to the highest that does.
const TURNS: [usize; 10] = [
    HIGH, MEDIUM, HIGH, HIGH, MEDIUM, HIGH, LOW, HIGH, MEDIUM, HIGH,
];

struct Lines<T> {
    waiting: [VecDeque<T>; 3],
    turn: usize,
    closed: bool,
}

impl<T> Lines<T> {
    fn is_empty(&self) -> bool {
        self.waiting.iter().all(VecDeque::is_empty)
    }

    fn next(&mut self) -> Option<T> {
        let turn = TURNS[self.turn];
        self.turn = (self.turn + 1) % TURNS.len();
        if let Some(item) = self.waiting[turn].pop_front() {
            return Some(item);
        }
        self.waiting.iter_mut().find_map(VecDeque::pop_front)
    }
}

struct Shared<T> {
    lines: Mutex<Lines<T>>,
    arrived: Condvar,
}

/// The end that tasks go in at. The queue closes with it.
pub(super) struct PriorityQueueSender<T>(Arc<Shared<T>>);

/// The end they come out at. Clones share the work.
pub(super) struct PriorityQueueReceiver<T>(Arc<Shared<T>>);

impl<T> PriorityQueueSender<T> {
    pub(super) fn send(&self, priority: Priority, item: T) {
        let line = match priority {
            Priority::RealtimeAudio | Priority::High => HIGH,
            Priority::Medium => MEDIUM,
            Priority::Low => LOW,
        };
        self.0.lines.lock().waiting[line].push_back(item);
        self.0.arrived.notify_one();
    }
}

impl<T> Drop for PriorityQueueSender<T> {
    fn drop(&mut self) {
        self.0.lines.lock().closed = true;
        self.0.arrived.notify_all();
    }
}

impl<T> Clone for PriorityQueueReceiver<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> PriorityQueueReceiver<T> {
    pub(super) fn new() -> (PriorityQueueSender<T>, Self) {
        let shared = Arc::new(Shared {
            lines: Mutex::new(Lines {
                waiting: Default::default(),
                turn: 0,
                closed: false,
            }),
            arrived: Condvar::new(),
        });
        (PriorityQueueSender(shared.clone()), Self(shared))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.lines.lock().is_empty()
    }

    /// The next task, if one waits.
    pub(super) fn try_pop(&self) -> Option<T> {
        self.0.lines.lock().next()
    }

    /// The next task, waited for. `None` once the queue is closed and empty.
    pub(super) fn pop(&self) -> Option<T> {
        let mut lines = self.0.lines.lock();
        loop {
            if let Some(item) = lines.next() {
                return Some(item);
            }
            if lines.closed {
                return None;
            }
            self.0.arrived.wait(&mut lines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_priority_leaves_in_the_order_it_came() {
        let (sender, receiver) = PriorityQueueReceiver::new();
        for n in 0..5 {
            sender.send(Priority::Medium, n);
        }
        assert_eq!(std::iter::from_fn(|| receiver.try_pop()).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert!(receiver.is_empty());
    }

    #[test]
    fn low_priority_is_not_starved() {
        let (sender, receiver) = PriorityQueueReceiver::new();
        for _ in 0..20 {
            sender.send(Priority::High, "high");
            sender.send(Priority::Medium, "medium");
            sender.send(Priority::Low, "low");
        }
        let first: Vec<_> = (0..10).filter_map(|_| receiver.try_pop()).collect();
        let count = |name| first.iter().filter(|&&item| item == name).count();
        assert_eq!((count("high"), count("medium"), count("low")), (6, 3, 1));
    }

    #[test]
    fn a_closed_queue_gives_what_it_has_and_then_ends() {
        let (sender, receiver) = PriorityQueueReceiver::new();
        sender.send(Priority::Low, 1);
        drop(sender);
        assert_eq!((receiver.pop(), receiver.pop()), (Some(1), None));
    }
}
