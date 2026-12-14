use crate::error::{EngineError, Result};
use crate::types::{OnlineTrack, QueueItem, QueueSnapshot, RepeatMode, Track};
use rand::seq::SliceRandom;
use rand::Rng;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrevAction {
    RestartCurrent,
    Play(QueueItem),
}

/// Manages playback queue items, canonical vs. shuffled play order, cursor, and repeat modes.
#[derive(Debug)]
pub struct PlaybackQueue {
    items: Vec<QueueItem>,
    order: Vec<usize>,
    cursor: Option<usize>,
    repeat: RepeatMode,
    shuffle: bool,
    next_uid: u64,
}

impl Default for PlaybackQueue {
    fn default() -> Self {
        Self::new(RepeatMode::Off, false)
    }
}

impl PlaybackQueue {
    pub fn new(repeat: RepeatMode, shuffle: bool) -> Self {
        Self {
            items: Vec::new(),
            order: Vec::new(),
            cursor: None,
            repeat,
            shuffle,
            next_uid: 1,
        }
    }

    pub fn alloc_uid(&mut self) -> u64 {
        let uid = self.next_uid;
        self.next_uid += 1;
        uid
    }

    pub fn item_from_track(&mut self, track: &Track) -> QueueItem {
        let uid = self.alloc_uid();
        QueueItem::from_track(uid, track)
    }

    pub fn item_from_path(&mut self, path: PathBuf) -> QueueItem {
        let uid = self.alloc_uid();
        QueueItem::from_path(uid, path)
    }

    pub fn item_from_online_track(&mut self, track: &OnlineTrack) -> QueueItem {
        let uid = self.alloc_uid();
        QueueItem::from_online_track(uid, track)
    }

    pub fn item_from_stream_url(
        &mut self,
        url: String,
        title: Option<String>,
        direct: bool,
    ) -> QueueItem {
        let uid = self.alloc_uid();
        QueueItem::from_stream_url(uid, url, title, direct)
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    pub fn current(&self) -> Option<&QueueItem> {
        let c = self.cursor?;
        let item_idx = *self.order.get(c)?;
        self.items.get(item_idx)
    }

    pub fn ordered_items(&self) -> Vec<QueueItem> {
        self.order
            .iter()
            .filter_map(|&idx| self.items.get(idx).cloned())
            .collect()
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            items: self.ordered_items(),
            current_index: self.cursor,
            repeat: self.repeat,
            shuffle: self.shuffle,
        }
    }

    pub fn replace_and_play(&mut self, items: Vec<QueueItem>, start_index: usize) -> Option<QueueItem> {
        self.items = items;
        if self.items.is_empty() {
            self.order.clear();
            self.cursor = None;
            return None;
        }

        let start = start_index.min(self.items.len() - 1);
        if self.shuffle {
            let mut rest: Vec<usize> = (0..self.items.len()).filter(|&i| i != start).collect();
            rest.shuffle(&mut rand::thread_rng());
            self.order = Vec::with_capacity(self.items.len());
            self.order.push(start);
            self.order.extend(rest);
            self.cursor = Some(0);
        } else {
            self.order = (0..self.items.len()).collect();
            self.cursor = Some(start);
        }

        self.current().cloned()
    }

    pub fn enqueue(&mut self, new_items: Vec<QueueItem>) {
        if new_items.is_empty() {
            return;
        }
        let start_idx = self.items.len();
        self.items.extend(new_items);
        let new_indices = start_idx..self.items.len();

        if self.shuffle {
            let mut rng = rand::thread_rng();
            let min_pos = self.cursor.map(|c| c + 1).unwrap_or(0);
            for idx in new_indices {
                let pos = if min_pos >= self.order.len() {
                    self.order.len()
                } else {
                    rng.gen_range(min_pos..=self.order.len())
                };
                self.order.insert(pos, idx);
            }
        } else {
            self.order.extend(new_indices);
        }
    }

    pub fn enqueue_next(&mut self, new_items: Vec<QueueItem>) {
        if new_items.is_empty() {
            return;
        }
        let start_idx = self.items.len();
        self.items.extend(new_items);
        let insert_pos = self
            .cursor
            .map(|c| (c + 1).min(self.order.len()))
            .unwrap_or(0);

        for (offset, item_idx) in (start_idx..self.items.len()).enumerate() {
            self.order.insert(insert_pos + offset, item_idx);
        }
    }

    pub fn remove_at(&mut self, order_pos: usize) -> Result<bool> {
        if order_pos >= self.order.len() {
            return Err(EngineError::InvalidQueueIndex {
                index: order_pos,
                len: self.order.len(),
            });
        }

        let removed_item_idx = self.order.remove(order_pos);
        self.items.remove(removed_item_idx);

        for idx in &mut self.order {
            if *idx > removed_item_idx {
                *idx -= 1;
            }
        }

        let mut removed_current = false;
        if let Some(c) = self.cursor {
            if self.order.is_empty() {
                self.cursor = None;
                removed_current = true;
            } else if order_pos < c {
                self.cursor = Some(c - 1);
            } else if order_pos == c {
                removed_current = true;
                if c >= self.order.len() {
                    self.cursor = Some(self.order.len() - 1);
                }
            }
        }

        Ok(removed_current)
    }

    pub fn move_item(&mut self, from_pos: usize, to_pos: usize) -> Result<()> {
        let len = self.order.len();
        if from_pos >= len {
            return Err(EngineError::InvalidQueueIndex {
                index: from_pos,
                len,
            });
        }
        if to_pos >= len {
            return Err(EngineError::InvalidQueueIndex { index: to_pos, len });
        }
        if from_pos == to_pos {
            return Ok(());
        }

        let current_item_idx = self.cursor.and_then(|c| self.order.get(c).copied());
        let moved = self.order.remove(from_pos);
        self.order.insert(to_pos, moved);

        if !self.shuffle {
            let item = self.items.remove(from_pos);
            self.items.insert(to_pos, item);
            self.order = (0..self.items.len()).collect();
            if let Some(c) = self.cursor {
                self.cursor = Some(if c == from_pos {
                    to_pos
                } else if from_pos < c && c <= to_pos {
                    c - 1
                } else if to_pos <= c && c < from_pos {
                    c + 1
                } else {
                    c
                });
            }
        } else if let Some(cur_idx) = current_item_idx {
            self.cursor = self.order.iter().position(|&idx| idx == cur_idx);
        }

        Ok(())
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.cursor = None;
    }

    pub fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled {
            return;
        }
        self.shuffle = enabled;

        let current_item_idx = self.cursor.and_then(|c| self.order.get(c).copied());

        if self.items.is_empty() {
            self.order.clear();
            self.cursor = None;
            return;
        }

        if enabled {
            let mut rng = rand::thread_rng();
            if let Some(cur) = current_item_idx {
                let mut rest: Vec<usize> = (0..self.items.len()).filter(|&i| i != cur).collect();
                rest.shuffle(&mut rng);
                self.order = Vec::with_capacity(self.items.len());
                self.order.push(cur);
                self.order.extend(rest);
                self.cursor = Some(0);
            } else {
                self.order = (0..self.items.len()).collect();
                self.order.shuffle(&mut rng);
            }
        } else {
            self.order = (0..self.items.len()).collect();
            self.cursor = current_item_idx;
        }
    }

    pub fn jump_to(&mut self, order_pos: usize) -> Result<QueueItem> {
        if order_pos >= self.order.len() {
            return Err(EngineError::InvalidQueueIndex {
                index: order_pos,
                len: self.order.len(),
            });
        }
        self.cursor = Some(order_pos);
        Ok(self.current().cloned().expect("valid cursor"))
    }

    pub fn peek_next(&self) -> Option<&QueueItem> {
        if self.order.is_empty() {
            return None;
        }
        let c = self.cursor?;
        match self.repeat {
            RepeatMode::One => self.current(),
            RepeatMode::All => {
                let next_c = (c + 1) % self.order.len();
                self.items.get(self.order[next_c])
            }
            RepeatMode::Off => {
                if c + 1 < self.order.len() {
                    self.items.get(self.order[c + 1])
                } else {
                    None
                }
            }
        }
    }

    pub fn advance_auto(&mut self) -> Option<QueueItem> {
        if self.order.is_empty() {
            self.cursor = None;
            return None;
        }
        let c = self.cursor?;
        match self.repeat {
            RepeatMode::One => self.current().cloned(),
            RepeatMode::All => {
                self.cursor = Some((c + 1) % self.order.len());
                self.current().cloned()
            }
            RepeatMode::Off => {
                if c + 1 < self.order.len() {
                    self.cursor = Some(c + 1);
                    self.current().cloned()
                } else {
                    self.cursor = None;
                    None
                }
            }
        }
    }

    pub fn next_manual(&mut self) -> Option<QueueItem> {
        if self.order.is_empty() {
            self.cursor = None;
            return None;
        }
        let next_c = match self.cursor {
            Some(c) if c + 1 < self.order.len() => Some(c + 1),
            Some(_) if self.repeat == RepeatMode::All => Some(0),
            None => Some(0),
            _ => None,
        };
        self.cursor = next_c;
        self.current().cloned()
    }

    pub fn prev_manual(&mut self, position_secs: f64) -> Option<PrevAction> {
        if self.order.is_empty() {
            return None;
        }
        let Some(c) = self.cursor else {
            self.cursor = Some(0);
            return self.current().cloned().map(PrevAction::Play);
        };

        if position_secs > 3.0 {
            return Some(PrevAction::RestartCurrent);
        }

        if c > 0 {
            self.cursor = Some(c - 1);
            self.current().cloned().map(PrevAction::Play)
        } else if self.repeat == RepeatMode::All {
            self.cursor = Some(self.order.len() - 1);
            self.current().cloned().map(PrevAction::Play)
        } else {
            Some(PrevAction::RestartCurrent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TrackSource;

    fn make_items(n: usize) -> Vec<QueueItem> {
        (0..n)
            .map(|i| QueueItem {
                uid: (i + 1) as u64,
                track_id: Some((i + 1) as i64),
                source: TrackSource::LocalFile(PathBuf::from(format!("track_{i}.flac"))),
                title: format!("Track {i}"),
                artist: "Artist".to_string(),
                album: "Album".to_string(),
                duration_ms: 180_000,
                cover_hash: None,
                thumbnail_url: None,
            })
            .collect()
    }

    #[test]
    fn sequential_advance_and_repeat_modes() {
        let mut q = PlaybackQueue::default();
        let first = q.replace_and_play(make_items(3), 0).unwrap();
        assert_eq!(first.title, "Track 0");
        assert_eq!(q.peek_next().unwrap().title, "Track 1");

        assert_eq!(q.advance_auto().unwrap().title, "Track 1");
        assert_eq!(q.advance_auto().unwrap().title, "Track 2");
        assert!(q.peek_next().is_none());
        assert!(q.advance_auto().is_none());
        assert!(q.current().is_none());

        q.set_repeat(RepeatMode::All);
        q.jump_to(2).unwrap();
        assert_eq!(q.peek_next().unwrap().title, "Track 0");
        assert_eq!(q.advance_auto().unwrap().title, "Track 0");

        q.set_repeat(RepeatMode::One);
        assert_eq!(q.advance_auto().unwrap().title, "Track 0");
        assert_eq!(q.next_manual().unwrap().title, "Track 1");
    }

    #[test]
    fn shuffle_preserves_current_and_restores_order() {
        let mut q = PlaybackQueue::default();
        q.replace_and_play(make_items(10), 4);
        assert_eq!(q.current().unwrap().title, "Track 4");

        q.set_shuffle(true);
        assert_eq!(q.cursor(), Some(0));
        assert_eq!(q.current().unwrap().title, "Track 4");
        assert_eq!(q.len(), 10);

        q.set_shuffle(false);
        assert_eq!(q.cursor(), Some(4));
        assert_eq!(q.current().unwrap().title, "Track 4");
        let titles: Vec<String> = q.ordered_items().into_iter().map(|i| i.title).collect();
        assert_eq!(
            titles,
            (0..10).map(|i| format!("Track {i}")).collect::<Vec<_>>()
        );
    }

    #[test]
    fn remove_and_move_adjust_cursor() {
        let mut q = PlaybackQueue::default();
        q.replace_and_play(make_items(4), 2);
        assert_eq!(q.current().unwrap().title, "Track 2");

        let removed_current = q.remove_at(0).unwrap();
        assert!(!removed_current);
        assert_eq!(q.cursor(), Some(1));
        assert_eq!(q.current().unwrap().title, "Track 2");

        q.move_item(1, 2).unwrap();
        assert_eq!(q.cursor(), Some(2));
        assert_eq!(q.current().unwrap().title, "Track 2");
    }

    #[test]
    fn prev_restarts_after_three_seconds() {
        let mut q = PlaybackQueue::default();
        q.replace_and_play(make_items(3), 1);
        assert_eq!(q.prev_manual(5.2), Some(PrevAction::RestartCurrent));
        match q.prev_manual(1.0) {
            Some(PrevAction::Play(item)) => assert_eq!(item.title, "Track 0"),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
