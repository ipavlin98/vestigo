use crate::i18n::Strings;
use crate::index::{Hit, Key};
use std::ops::Range;
use std::time::UNIX_EPOCH;

pub(in crate::app_window) const PAGE: usize = 400;
const AHEAD: usize = PAGE / 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Folder,
    Size,
    Modified,
}

impl Column {
    pub(super) fn label(self, strings: &Strings) -> &'static str {
        match self {
            Self::Name => strings.column_name,
            Self::Folder => strings.column_folder,
            Self::Size => strings.column_size,
            Self::Modified => strings.column_modified,
        }
    }

    pub(super) const ALL: [Self; 4] = [Self::Name, Self::Folder, Self::Size, Self::Modified];

    pub(super) fn key(self) -> Key {
        match self {
            Self::Name => Key::Name,
            Self::Folder => Key::Folder,
            Self::Size => Key::Size,
            Self::Modified => Key::Modified,
        }
    }

    pub(super) fn align(self) -> Align {
        match self {
            Self::Name | Self::Folder | Self::Modified => Align::Start,
            Self::Size => Align::End,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Align {
    Start,
    End,
}

pub(super) struct Reach {
    limit: usize,
    icons: Range<usize>,
}

impl Default for Reach {
    fn default() -> Self {
        Self { limit: PAGE, icons: 0..0 }
    }
}

impl Reach {
    pub(super) fn limit(&self) -> usize {
        self.limit
    }

    pub(super) fn needs_more(&self, shown: &Range<usize>, loaded: usize, total: usize) -> bool {
        loaded >= self.limit && loaded < total && shown.end + self.limit / 2 >= loaded
    }

    pub(super) fn needs_icons(&self, shown: &Range<usize>, loaded: usize) -> bool {
        shown.start.saturating_sub(AHEAD / 2) < self.icons.start || (shown.end + AHEAD / 2).min(loaded) > self.icons.end
    }

    pub(super) fn hold(&mut self, loaded: usize) {
        self.limit = self.limit.max(loaded);
    }

    pub(super) fn extend(&mut self, loaded: usize) {
        self.limit = loaded.max(self.limit).saturating_mul(2);
    }

    pub(super) fn cover(&mut self, shown: &Range<usize>, loaded: usize) -> Range<usize> {
        self.icons = shown.start.saturating_sub(AHEAD)..(shown.end + AHEAD).min(loaded);
        self.icons.clone()
    }
}

pub(super) fn fill_details(hits: &mut [Hit]) {
    for hit in hits.iter_mut().take(PAGE).filter(|hit| hit.modified.is_none()) {
        let Ok(metadata) = std::fs::metadata(&hit.path) else { continue };
        if metadata.is_file() {
            hit.size = Some(metadata.len());
        }
        let since = metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        hit.modified = since.and_then(|since| i64::try_from(since.as_secs()).ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_rows_load_before_the_list_ends_and_only_once() {
        let mut reach = Reach::default();
        assert!(!reach.needs_more(&(0..20), 400, 5_000));
        assert!(reach.needs_more(&(190..210), 400, 5_000));
        reach.extend(400);
        assert_eq!(reach.limit(), 800);
        assert!(!reach.needs_more(&(380..400), 400, 5_000), "already on its way");
        assert!(reach.needs_more(&(380..400), 800, 5_000));
        assert!(!reach.needs_more(&(380..400), 800, 800), "nothing is left");
    }

    #[test]
    fn icons_are_asked_for_ahead_of_the_rows_in_both_directions() {
        let mut reach = Reach::default();
        assert!(reach.needs_icons(&(0..20), 1_000));
        reach.cover(&(0..20), 1_000);
        assert!(!reach.needs_icons(&(60..80), 1_000));
        reach.cover(&(500..520), 1_000);
        assert!(!reach.needs_icons(&(500..520), 1_000));
        assert!(reach.needs_icons(&(320..340), 1_000));
        reach.cover(&(980..1_000), 1_000);
        assert!(!reach.needs_icons(&(980..1_000), 1_000));
    }
}
