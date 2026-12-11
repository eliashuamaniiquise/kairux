use std::{collections::HashMap, time::Instant};

use crate::{ScrollId, Transition};

const DURATION_MS: u32 = 240;

#[derive(Default)]
pub(super) struct KeyboardScroll {
    original: HashMap<ScrollId, usize>,
    active: HashMap<ScrollId, ScrollMotion>,
    restoring: bool,
}

struct ScrollMotion {
    from: usize,
    to: usize,
    started: Instant,
}

impl KeyboardScroll {
    pub(super) fn begin_reveal(&mut self) {
        if self.restoring {
            self.active.clear();
            self.restoring = false;
        }
    }

    pub(super) fn reveal(&mut self, id: ScrollId, from: usize, to: usize, now: Instant) {
        self.original.entry(id).or_insert(from);
        if self.active.get(&id).is_none_or(|motion| motion.to != to) {
            self.active.insert(id, ScrollMotion { from, to, started: now });
        }
    }

    pub(super) fn restore(&mut self, offset: impl Fn(ScrollId) -> usize, now: Instant) {
        self.restoring = true;
        self.active.clear();
        self.original.retain(|&id, to| {
            let from = offset(id);
            if from == *to {
                return false;
            }
            self.active.insert(id, ScrollMotion { from, to: *to, started: now });
            true
        });
    }

    pub(super) fn cancel_motion(&mut self, id: ScrollId) {
        self.active.remove(&id);
        if self.restoring {
            self.original.remove(&id);
        }
    }

    pub(super) fn is_active(&self) -> bool {
        !self.active.is_empty()
    }

    pub(super) fn advance(&mut self, now: Instant, mut set_offset: impl FnMut(ScrollId, usize)) {
        self.active.retain(|&id, motion| {
            let elapsed = now.saturating_duration_since(motion.started).as_millis();
            if elapsed >= u128::from(DURATION_MS) {
                set_offset(id, motion.to);
                if self.restoring {
                    self.original.remove(&id);
                }
                return false;
            }
            let mut easing = Transition::new(0);
            easing.retarget(u16::MAX, DURATION_MS);
            easing.advance(elapsed as u32);
            let distance = motion.from.abs_diff(motion.to) as u128;
            let fraction = u128::from(easing.value());
            let absolute = u128::from(u16::MAX);
            let amount = ((distance * fraction + absolute / 2) / absolute) as usize;
            let offset = if motion.to >= motion.from {
                motion.from + amount
            } else {
                motion.from - amount
            };
            set_offset(id, offset);
            true
        });
    }
}
