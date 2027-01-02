use super::{DEAD, DIR, HEADROOM, MAX_DEPTH, NONE, Volume};

#[derive(Default)]
pub(super) struct Totals(Option<Vec<u64>>);

impl Totals {
    pub(super) fn storage(&mut self) -> Option<&mut Vec<u64>> {
        self.0.as_mut()
    }
}

impl Volume {
    pub(crate) fn totals_ready(&self) -> bool {
        self.totals.0.is_some()
    }

    pub(crate) fn total_up(&mut self) {
        if !self.totals_ready() {
            self.totals = Totals(Some(self.summed()));
        }
    }

    pub(crate) fn drop_totals(&mut self) {
        self.totals = Totals::default();
    }

    pub(crate) fn size(&self, index: u32) -> Option<u64> {
        if self.is_dir(index) {
            return self.totals.0.as_ref().filter(|_| self.details.complete)?.get(index as usize).copied();
        }
        self.meta(index).map(|meta| meta.size)
    }

    pub(super) fn summed(&self) -> Vec<u64> {
        let count = self.nodes.len();
        let mut own = vec![0u64; count];
        for (node, &size) in self.nodes.iter().zip(&self.details.sizes) {
            if size > 0
                && !node.has(DIR | DEAD)
                && let Some(sum) = own.get_mut(node.parent as usize)
            {
                *sum += size;
            }
        }
        let mut totals = Vec::with_capacity(count + count / HEADROOM);
        totals.resize(count, 0);
        for (dir, &size) in own.iter().enumerate().filter(|(_, size)| **size > 0) {
            self.lift(&mut totals, dir as u32, size as i64);
        }
        totals
    }

    fn lift(&self, totals: &mut [u64], from: u32, change: i64) {
        let mut current = from;
        for _ in 0..MAX_DEPTH {
            let (Some(total), Some(node)) = (totals.get_mut(current as usize), self.nodes.get(current as usize)) else {
                break;
            };
            *total = total.wrapping_add_signed(change);
            if node.has(DEAD) || node.parent == NONE {
                break;
            }
            current = node.parent;
        }
    }

    pub(super) fn add_to_totals(&mut self, folder: u32, change: i64) {
        if change == 0 {
            return;
        }
        if let Some(mut totals) = self.totals.0.take() {
            self.lift(&mut totals, folder, change);
            self.totals = Totals(Some(totals));
        }
    }

    pub(super) fn weight(&self, index: u32) -> i64 {
        let (Some(node), Some(totals)) = (self.nodes.get(index as usize), &self.totals.0) else { return 0 };
        let sizes = if node.has(DIR) { totals } else { &self.details.sizes };
        if node.has(DEAD) { 0 } else { sizes.get(index as usize).map_or(0, |&size| size as i64) }
    }
}
