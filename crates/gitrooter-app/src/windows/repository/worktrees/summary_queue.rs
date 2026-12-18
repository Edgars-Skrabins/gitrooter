use std::collections::{HashSet, VecDeque};
use std::hash::Hash;

pub const SUMMARY_CONCURRENCY: usize = 4;

#[derive(Debug)]
pub struct SummaryQueue<K> {
    limit: usize,
    queued: VecDeque<K>,
    running: HashSet<K>,
    again: HashSet<K>,
}

impl<K: Clone + Eq + Hash> SummaryQueue<K> {
    pub fn new(limit: usize) -> SummaryQueue<K> {
        SummaryQueue {
            limit: limit.max(1),
            queued: VecDeque::new(),
            running: HashSet::new(),
            again: HashSet::new(),
        }
    }

    pub fn request(&mut self, key: K) {
        if self.running.contains(&key) {
            self.again.insert(key);
        } else if !self.queued.contains(&key) {
            self.queued.push_back(key);
        }
    }

    pub fn request_first(&mut self, key: K) {
        if self.running.contains(&key) {
            self.again.insert(key);
            return;
        }
        self.queued.retain(|queued| *queued != key);
        self.queued.push_front(key);
    }

    pub fn next(&mut self) -> Option<K> {
        if self.running.len() >= self.limit {
            return None;
        }
        let key = self.queued.pop_front()?;
        self.running.insert(key.clone());
        Some(key)
    }

    pub fn finish(&mut self, key: &K) {
        self.running.remove(key);
        if self.again.remove(key) {
            self.request(key.clone());
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.queued.retain(|key| keep(key));
        self.again.retain(|key| keep(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(queue: &mut SummaryQueue<u32>) -> Vec<u32> {
        std::iter::from_fn(|| queue.next()).collect()
    }

    #[test]
    fn runs_at_most_the_limit_at_once() {
        let mut queue = SummaryQueue::new(SUMMARY_CONCURRENCY);
        for key in 0..10 {
            queue.request(key);
        }
        assert_eq!(drain(&mut queue), [0, 1, 2, 3]);
        assert!(queue.next().is_none());
        queue.finish(&1);
        assert_eq!(drain(&mut queue), [4]);
        queue.finish(&0);
        queue.finish(&2);
        assert_eq!(drain(&mut queue), [5, 6]);
    }

    #[test]
    fn duplicate_requests_are_queued_once() {
        let mut queue = SummaryQueue::new(2);
        queue.request(7);
        queue.request(7);
        queue.request(8);
        assert_eq!(drain(&mut queue), [7, 8]);
        assert!(queue.next().is_none());
    }

    #[test]
    fn urgent_requests_overtake_waiting_ones_once() {
        let mut queue = SummaryQueue::new(1);
        for key in 0..4 {
            queue.request(key);
        }
        assert_eq!(queue.next(), Some(0));
        queue.request_first(3);
        queue.request_first(9);
        queue.request_first(0);
        queue.finish(&0);
        let mut order = Vec::new();
        while let Some(key) = queue.next() {
            queue.finish(&key);
            order.push(key);
        }
        assert_eq!(order, [9, 3, 1, 2, 0]);
    }

    #[test]
    fn a_request_while_running_runs_again_afterwards() {
        let mut queue = SummaryQueue::new(1);
        queue.request(1);
        assert_eq!(queue.next(), Some(1));
        queue.request(1);
        queue.request(1);
        assert!(queue.next().is_none());
        queue.finish(&1);
        assert_eq!(queue.next(), Some(1));
        queue.finish(&1);
        assert!(queue.next().is_none());
    }

    #[test]
    fn retain_drops_waiting_keys() {
        let mut queue = SummaryQueue::new(1);
        for key in 0..4 {
            queue.request(key);
        }
        assert_eq!(queue.next(), Some(0));
        queue.request(0);
        queue.retain(|key| key % 2 == 1);
        queue.finish(&0);
        assert_eq!(drain(&mut queue), [1]);
        queue.finish(&1);
        assert_eq!(drain(&mut queue), [3]);
    }

    #[test]
    fn a_zero_limit_still_makes_progress() {
        let mut queue = SummaryQueue::new(0);
        queue.request(1);
        assert_eq!(queue.next(), Some(1));
    }
}
