use std::collections::HashMap;
use std::time::Instant;

use crate::client::JournalEntry;

const SUPPRESSION_UNIT: &str = "csfx-agent";

struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_second: f64,
    refreshed: Instant,
}

impl TokenBucket {
    fn new(lines_per_minute: u32, now: Instant) -> Self {
        let capacity = f64::from(lines_per_minute);
        Self {
            capacity,
            tokens: capacity,
            refill_per_second: capacity / 60.0,
            refreshed: now,
        }
    }

    fn try_take(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.refreshed).as_secs_f64();
        self.refreshed = now;
        self.tokens = (self.tokens + elapsed * self.refill_per_second).min(self.capacity);
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

pub struct Batch {
    entries: Vec<JournalEntry>,
    positions: HashMap<(String, String), usize>,
    bucket: TokenBucket,
    suppressed: u64,
}

impl Batch {
    pub fn new(lines_per_minute: u32, now: Instant) -> Self {
        Self {
            entries: Vec::new(),
            positions: HashMap::new(),
            bucket: TokenBucket::new(lines_per_minute, now),
            suppressed: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn push(&mut self, entry: JournalEntry, now: Instant) {
        let key = (entry.unit.clone(), entry.message.clone());
        if self.merge(&key, &entry) {
            return;
        }
        if !self.bucket.try_take(now) {
            self.suppressed += 1;
            return;
        }
        self.insert(key, entry);
    }

    pub fn restore(&mut self, entries: Vec<JournalEntry>) {
        for entry in entries {
            let key = (entry.unit.clone(), entry.message.clone());
            if !self.merge(&key, &entry) {
                self.insert(key, entry);
            }
        }
    }

    fn merge(&mut self, key: &(String, String), entry: &JournalEntry) -> bool {
        let Some(&position) = self.positions.get(key) else {
            return false;
        };
        self.entries[position].occurrences += entry.occurrences;
        true
    }

    fn insert(&mut self, key: (String, String), entry: JournalEntry) {
        self.positions.insert(key, self.entries.len());
        self.entries.push(entry);
    }

    pub fn count_lost(&mut self, lost: &[JournalEntry]) {
        self.suppressed += lost.iter().map(|entry| entry.occurrences).sum::<u64>();
    }

    pub fn take(&mut self) -> Vec<JournalEntry> {
        self.positions.clear();
        let mut entries = std::mem::take(&mut self.entries);
        if self.suppressed > 0 {
            entries.push(suppression_entry(std::mem::take(&mut self.suppressed)));
        }
        entries
    }
}

fn suppression_entry(suppressed: u64) -> JournalEntry {
    JournalEntry {
        level: "WARN".to_string(),
        unit: SUPPRESSION_UNIT.to_string(),
        message: format!("suppressed={suppressed}"),
        timestamp_micros: None,
        occurrences: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn entry(unit: &str, message: &str) -> JournalEntry {
        JournalEntry {
            level: "WARN".to_string(),
            unit: unit.to_string(),
            message: message.to_string(),
            timestamp_micros: None,
            occurrences: 1,
        }
    }

    #[test]
    fn repeated_lines_collapse_into_one_entry_with_occurrences() {
        let now = Instant::now();
        let mut batch = Batch::new(60, now);
        for _ in 0..5 {
            batch.push(entry("app.service", "boom"), now);
        }
        batch.push(entry("other.service", "boom"), now);
        let entries = batch.take();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].occurrences, 5);
        assert_eq!(entries[1].occurrences, 1);
    }

    #[test]
    fn excess_distinct_lines_are_counted_and_reported_once() {
        let now = Instant::now();
        let mut batch = Batch::new(3, now);
        for index in 0..10 {
            batch.push(entry("app.service", &format!("line {index}")), now);
        }
        let entries = batch.take();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[3].message, "suppressed=7");
        assert!(batch.take().is_empty());
    }

    #[test]
    fn duplicates_do_not_consume_the_budget() {
        let now = Instant::now();
        let mut batch = Batch::new(1, now);
        for _ in 0..50 {
            batch.push(entry("app.service", "boom"), now);
        }
        let entries = batch.take();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].occurrences, 50);
    }

    #[test]
    fn restored_entries_merge_without_spending_budget() {
        let now = Instant::now();
        let mut batch = Batch::new(2, now);
        batch.push(entry("app.service", "boom"), now);
        let sent = batch.take();
        batch.push(entry("app.service", "boom"), now);
        batch.restore(sent);
        let entries = batch.take();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].occurrences, 2);
    }

    #[test]
    fn lost_entries_are_reported_as_suppressed() {
        let now = Instant::now();
        let mut batch = Batch::new(60, now);
        batch.push(entry("app.service", "boom"), now);
        batch.push(entry("app.service", "boom"), now);
        let lost = batch.take();
        batch.count_lost(&lost);
        assert_eq!(batch.take()[0].message, "suppressed=2");
    }

    #[test]
    fn the_budget_refills_over_time() {
        let now = Instant::now();
        let mut batch = Batch::new(60, now);
        for index in 0..60 {
            batch.push(entry("app.service", &format!("line {index}")), now);
        }
        batch.take();
        batch.push(entry("app.service", "late"), now);
        assert_eq!(batch.take().last().unwrap().message, "suppressed=1");
        batch.push(entry("app.service", "later"), now + Duration::from_secs(2));
        assert_eq!(batch.take()[0].message, "later");
    }
}
