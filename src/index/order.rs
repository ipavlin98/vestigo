use super::Hit;
use super::volume::Volume;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Name,
    Folder,
    Size,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sort {
    pub(crate) key: Key,
    pub(crate) descending: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Page {
    pub(crate) limit: usize,
    pub(crate) sort: Option<Sort>,
    pub(crate) around_kept: bool,
}

impl Page {
    pub(crate) fn around_kept(limit: usize) -> Self {
        Self { limit, sort: None, around_kept: true }
    }

    pub(crate) fn from_start(limit: usize, sort: Option<Sort>) -> Self {
        Self { limit, sort, around_kept: false }
    }
}

impl Sort {
    fn compare<T: Ord>(self, left: &T, right: &T) -> Ordering {
        if self.descending { right.cmp(left) } else { left.cmp(right) }
    }

    fn known_first<T: Ord>(self, left: &Option<T>, right: &Option<T>) -> Ordering {
        match (left, right) {
            (Some(left), Some(right)) => self.compare(left, right),
            _ => right.is_some().cmp(&left.is_some()),
        }
    }

    pub(crate) fn hits(self, hits: Vec<Hit>) -> Vec<Hit> {
        match self.key {
            Key::Name => arranged(hits, |hit| hit.name().to_lowercase(), |left, right| self.compare(left, right)),
            Key::Folder => arranged(
                hits,
                |hit| (hit.folder().to_lowercase(), hit.name().to_lowercase()),
                |left, right| self.compare(left, right),
            ),
            Key::Size => arranged(hits, |hit| hit.size, |left, right| self.known_first(left, right)),
            Key::Modified => arranged(hits, |hit| hit.modified, |left, right| self.known_first(left, right)),
        }
    }

    pub(super) fn files(self, files: Vec<u32>, facts: impl Fn(u32) -> (String, u64, u32) + Sync) -> Vec<u32> {
        let split = |path: String| {
            let (folder, name) = path.rsplit_once('\\').unwrap_or(("", &path));
            (folder.to_owned(), name.to_owned())
        };
        let all = files.len();
        match self.key {
            Key::Name => first(files, all, |file| split(facts(file).0).1, |left, right| self.compare(left, right)),
            Key::Folder => first(files, all, |file| split(facts(file).0), |left, right| self.compare(left, right)),
            Key::Size => first(files, all, |file| facts(file).1, |left, right| self.compare(left, right)),
            Key::Modified => first(files, all, |file| facts(file).2, |left, right| self.compare(left, right)),
        }
    }
}

fn arranged<K: Send>(
    hits: Vec<Hit>,
    key: impl Fn(&Hit) -> K + Sync,
    compare: impl Fn(&K, &K) -> Ordering + Sync,
) -> Vec<Hit> {
    let mut keyed: Vec<(K, Hit)> = hits.into_par_iter().map(|hit| (key(&hit), hit)).collect();
    keyed.par_sort_by(|left, right| compare(&left.0, &right.0));
    keyed.into_iter().map(|(_, hit)| hit).collect()
}

fn first<K: Send>(
    items: Vec<u32>,
    limit: usize,
    key: impl Fn(u32) -> K + Sync,
    compare: impl Fn(&K, &K) -> Ordering + Sync,
) -> Vec<u32> {
    let mut keyed: Vec<(K, u32)> = items.into_par_iter().map(|item| (key(item), item)).collect();
    let order = |left: &(K, u32), right: &(K, u32)| compare(&left.0, &right.0).then_with(|| left.1.cmp(&right.1));
    if keyed.len() > limit {
        keyed.select_nth_unstable_by(limit, order);
        keyed.truncate(limit);
    }
    keyed.par_sort_unstable_by(order);
    keyed.into_iter().map(|(_, item)| item).collect()
}

impl Volume {
    pub(super) fn first_by(&self, sort: Sort, found: Vec<u32>, limit: usize) -> Vec<u32> {
        match sort.key {
            Key::Name => first(found, limit, |index| self.lower_name(index), |left, right| sort.compare(left, right)),
            Key::Folder => {
                let places = self.places(&found);
                let key = |index| {
                    let place = self.parent(index).and_then(|parent| places.get(&parent)).copied();
                    (place, self.lower_name(index))
                };
                first(found, limit, key, |left, right| sort.compare(left, right))
            }
            Key::Size => first(found, limit, |index| self.size(index), |left, right| sort.known_first(left, right)),
            Key::Modified => {
                let modified = |index| self.meta(index).map(|meta| meta.modified);
                first(found, limit, modified, |left, right| sort.known_first(left, right))
            }
        }
    }

    fn places(&self, found: &[u32]) -> FxHashMap<u32, u32> {
        let mut parents: Vec<u32> = found.par_iter().filter_map(|&index| self.parent(index)).collect();
        parents.par_sort_unstable();
        parents.dedup();
        let mut paths: Vec<(String, u32)> =
            parents.into_par_iter().map(|parent| (self.path(parent).to_lowercase(), parent)).collect();
        paths.par_sort_unstable();
        paths.into_iter().enumerate().map(|(place, (_, parent))| (parent, place as u32)).collect()
    }
}
