use super::volume::{Area, Prefer, ROOT, Volume};
use super::{Boosts, Counts, Facets, Focus, Hit, Index, Page, Ranking, Results, SHORTLIST, Token, context_score};
use crate::search::{Listed, Query, Reach, Tail};
use parking_lot::RwLock;
use rayon::prelude::*;
use std::sync::Arc;

enum Unanchored {
    Everywhere,
    Empty,
}

enum Scope {
    Everywhere,
    Children(Vec<Vec<u32>>),
    Subtree(Vec<Vec<u32>>),
}

impl Scope {
    fn listed(folders: &[Vec<u32>], volume: usize) -> Option<&[u32]> {
        folders.get(volume).map(Vec::as_slice).filter(|folders| !folders.is_empty())
    }

    fn area(&self, volume: usize) -> Option<Area<'_>> {
        match self {
            Self::Everywhere => Some(Area::Everywhere),
            Self::Children(folders) => Self::listed(folders, volume).map(Area::Children),
            Self::Subtree(folders) => Self::listed(folders, volume).map(Area::Subtree),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Rank {
    tier: usize,
    score: i32,
}

#[derive(Clone, Copy)]
struct Search<'a> {
    query: &'a Query,
    boosts: &'a Boosts,
    focus: &'a Focus,
    page: Page,
    facets: &'a Facets,
    token: &'a Token,
    ranking: &'a Ranking,
}

impl Search<'_> {
    fn contents(&self, volumes: &[Arc<RwLock<Volume>>], folders: &[Vec<u32>]) -> Option<(Results, Counts)> {
        let mut counts = Counts::new(self.facets);
        let mut results = Results { listed: Listed::Contents, ..Results::default() };
        let listed =
            volumes.iter().zip(folders).flat_map(|(volume, folders)| folders.iter().map(move |&f| (volume, f)));
        for (volume, folder) in listed {
            let volume = volume.read();
            let sorter = self.facets.sorter();
            let excluded = &self.ranking.excluded;
            let found =
                volume.contents(folder, self.query, excluded, sorter.as_ref(), self.ranking.hidden_low, self.token);
            if self.token.cancelled() {
                return None;
            }
            results.total += found.total;
            counts.merge(&found.counts);
            let limit = self.page.limit;
            let listed: Vec<u32> = found.best.into_iter().map(|(_, index)| index).collect();
            let listed = match self.page.sort {
                Some(sort) => volume.first_by(sort, listed, usize::MAX),
                None => listed,
            };
            let kept = self.query.kept().and_then(|name| listed.iter().position(|&at| volume.lower_name(at) == name));
            let kept = kept.unwrap_or_default();
            let (start, count) = if self.page.around_kept {
                (kept.saturating_sub(limit / 2).min(listed.len().saturating_sub(limit)), limit)
            } else {
                (0, limit.max(kept + limit / 2))
            };
            let shown = listed.get(start..listed.len().min(start + count)).unwrap_or_default();
            results.hits.par_extend(shown.par_iter().map(|&index| hit(&volume, index)));
        }
        Some((results, counts))
    }

    fn folders(
        &self,
        volumes: &[Arc<RwLock<Volume>>],
        folders: &[Vec<u32>],
        named: Option<&Query>,
    ) -> (Results, Counts) {
        let mut hits: Vec<Hit> = volumes
            .iter()
            .zip(folders)
            .flat_map(|(volume, folders)| {
                let volume = volume.read();
                folders.iter().map(|&folder| hit(&volume, folder)).collect::<Vec<_>>()
            })
            .collect();
        hits.sort_by_cached_key(|hit| (hit.path.matches('\\').count(), hit.path.to_lowercase()));
        if let Some(sort) = self.page.sort {
            hits = sort.hits(hits);
        }
        let total = hits.len();
        hits.truncate(self.page.limit);
        for hit in &mut hits {
            hit.highlights = named.map(|query| query.highlights(hit.name())).unwrap_or_default();
        }
        (Results { hits, total, listed: Listed::Matches }, Counts::new(self.facets))
    }
}

fn resolve(volumes: &[Arc<RwLock<Volume>>], anchor: Option<&str>, path: &[&str]) -> Vec<Vec<u32>> {
    volumes.iter().map(|volume| volume.read().folders_at(anchor, path)).collect()
}

fn hit(volume: &Volume, index: u32) -> Hit {
    let mut hit = Hit::new(volume.path(index), volume.is_dir(index));
    if let Some(meta) = volume.meta(index) {
        hit.modified = Some(i64::from(meta.modified));
    }
    hit.size = volume.size(index);
    hit
}

impl Index {
    pub(crate) fn search_until(
        &self,
        query: &Query,
        boosts: &Boosts,
        focus: &Focus,
        page: Page,
        facets: &Facets,
        token: &Token,
    ) -> Option<(Results, Counts)> {
        if let Some(content) = query.content() {
            return self.search_content(query, content, boosts, page, facets, token);
        }
        let volumes: Vec<Arc<RwLock<Volume>>> = self.volumes.read().clone();
        self.total_up(&volumes);
        let ranking = self.ranking.read().clone();
        let search = Search { query, boosts, focus, page, facets, token, ranking: &ranking };
        let Some(place) = query.place() else { return self.matching(&volumes, &search, &Scope::Everywhere) };
        match place.reach() {
            Reach::Subtree { whole } => {
                let folders = resolve(&volumes, place.anchor(), &place.path());
                if folders.iter().any(|found| !found.is_empty()) {
                    return self.matching(&volumes, &search, &Scope::Subtree(folders));
                }
                let Some(tail) = whole else {
                    return self.matching(&volumes, &search, &Scope::Subtree(folders));
                };
                let parents = place.above();
                let listing = query.for_contents();
                let search = Search { query: &listing, ..search };
                self.list_place(&volumes, &search, place.anchor(), &parents, Some(tail), Unanchored::Empty)
            }
            Reach::Contents(tail) => {
                let parents = place.parents();
                self.list_place(&volumes, &search, place.anchor(), &parents, tail.as_ref(), Unanchored::Everywhere)
            }
        }
    }

    fn list_place(
        &self,
        volumes: &[Arc<RwLock<Volume>>],
        search: &Search,
        anchor: Option<&str>,
        parents: &[&str],
        tail: Option<&Tail>,
        unanchored: Unanchored,
    ) -> Option<(Results, Counts)> {
        let mut path = parents.to_vec();
        if let Some(tail) = tail {
            path.push(&tail.name);
        }
        let folders = resolve(volumes, anchor, &path);
        match folders.iter().map(Vec::len).sum::<usize>() {
            0 => {}
            1 => return search.contents(volumes, &folders),
            _ => return Some(search.folders(volumes, &folders, tail.map(|tail| &*tail.query))),
        }
        let Some(tail) = tail else { return Some((Results::default(), Counts::new(search.facets))) };
        let search = Search { query: &tail.query, ..*search };
        if anchor.is_none() && parents.is_empty() {
            return match unanchored {
                Unanchored::Everywhere => self.matching(volumes, &search, &Scope::Everywhere),
                Unanchored::Empty => Some((Results::default(), Counts::new(search.facets))),
            };
        }
        let folders = resolve(volumes, anchor, parents);
        self.matching(volumes, &search, &Scope::Children(folders))
    }

    fn matching(&self, volumes: &[Arc<RwLock<Volume>>], search: &Search, scope: &Scope) -> Option<(Results, Counts)> {
        let Search { query, boosts, focus, page, facets, token, ranking } = *search;
        let Page { limit, sort, .. } = page;
        let shortlist = if sort.is_some() { usize::MAX } else { limit.max(1).next_multiple_of(SHORTLIST) };
        let mut counts = Counts::new(facets);
        let sorter = facets.sorter();
        let mut total = 0;
        let mut ranked = Vec::new();
        for (position, volume) in volumes.iter().enumerate() {
            let Some(area) = scope.area(position) else { continue };
            let volume = volume.read();
            let prefer = match focus {
                Focus::Programs => Prefer::Programs,
                Focus::Folder(path) => {
                    volume.locate(path).filter(|&folder| folder != ROOT).map_or(Prefer::Nothing, Prefer::Within)
                }
                Focus::Anything => Prefer::Nothing,
            };
            let found = volume.find(query, prefer, area, &ranking.excluded, sorter.as_ref(), shortlist, token);
            if token.cancelled() {
                return None;
            }
            total += found.total;
            counts.merge(&found.counts);
            if let Some(sort) = sort {
                let found: Vec<u32> = found.best.into_iter().map(|(_, index)| index).collect();
                let first = volume.first_by(sort, found, limit);
                ranked.par_extend(first.into_par_iter().map(|index| (Rank::default(), hit(&volume, index))));
                continue;
            }
            ranked.par_extend(found.ranked().into_par_iter().enumerate().map(|(place, (score, index))| {
                let hit = hit(&volume, index);
                let hidden = volume.is_hidden(index);
                let score = score + context_score(&hit.path, volume.depth(index), hidden, boosts, ranking);
                (Rank { tier: place / SHORTLIST, score }, hit)
            }));
        }
        if *focus == Focus::Programs && matches!(scope, Scope::Everywhere) {
            let apps = self.apps.read().matches(query, sorter.as_ref(), &mut counts, boosts, ranking);
            total += apps.len();
            ranked.extend(apps.into_iter().map(|(score, hit)| (Rank { tier: 0, score }, hit)));
        }
        let mut hits: Vec<Hit> = match sort {
            Some(sort) => sort.hits(ranked.into_iter().map(|(_, hit)| hit).collect()),
            None => {
                ranked.par_sort_by(|(a, left), (b, right)| {
                    let order = a.tier.cmp(&b.tier).then(b.score.cmp(&a.score));
                    order.then_with(|| left.path.len().cmp(&right.path.len()))
                });
                ranked.into_iter().map(|(_, hit)| hit).collect()
            }
        };
        hits.truncate(limit);
        let hits = hits
            .into_par_iter()
            .map(|mut hit| {
                hit.highlights = query.highlights(hit.name());
                hit.marks = query.marks(hit.folder());
                hit
            })
            .collect();
        Some((Results { hits, total, listed: Listed::Matches }, counts))
    }
}
