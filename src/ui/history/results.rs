use crate::core::history::{EntryId, EntryKind, EntrySummary, Page};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PageArrival {
    NextRow,
    NextPage,
    LastPage,
}

#[derive(Default)]
pub(super) struct HistoryResults {
    query: String,
    rows: Vec<EntrySummary>,
    page_starts: Vec<usize>,
    selected: Option<usize>,
    more: bool,
    request: u64,
    searching: bool,
    current: bool,
}

impl HistoryResults {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[EntrySummary] {
        &self.rows
    }

    pub fn page_starts(&self) -> &[usize] {
        &self.page_starts
    }

    pub fn page_index(&self, row: usize) -> usize {
        self.page_starts
            .partition_point(|&start| start <= row)
            .saturating_sub(1)
    }

    pub fn page_target(&self, page: usize, down: bool) -> Option<usize> {
        let target = if down { page + 1 } else { page.checked_sub(1)? };
        self.page_starts.get(target).copied()
    }

    pub fn matches_first_page(&self, page: &Page) -> bool {
        let end = self.page_starts.get(1).copied().unwrap_or(self.rows.len());
        self.is_current("")
            && page.rows.len() == end
            && page.more == (self.page_starts.len() > 1 || self.more)
            && self.rows[..end].iter().zip(&page.rows).all(|(a, b)| {
                a.id == b.id
                    && a.copy_order == b.copy_order
                    && a.first_copied_ms == b.first_copied_ms
                    && a.copied_ms == b.copied_ms
            })
    }

    pub fn more(&self) -> bool {
        self.more
    }

    pub fn searching(&self) -> bool {
        self.searching
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.page_starts.clear();
        self.selected = None;
        self.more = false;
        self.current = false;
    }

    pub fn request(&mut self, query: String) -> u64 {
        self.query = query;
        self.current = false;
        self.start_request()
    }

    pub fn request_more(&mut self, query: &str) -> Option<u64> {
        (self.is_current(query) && !self.searching && self.more).then(|| self.start_request())
    }

    fn start_request(&mut self) -> u64 {
        self.request += 1;
        self.searching = true;
        self.request
    }

    pub fn complete(&mut self, request: u64) -> bool {
        if request != self.request || !self.searching {
            return false;
        }
        self.searching = false;
        true
    }

    pub fn replace(&mut self, page: Page, preferred: Option<EntryId>) {
        self.request += 1;
        self.rows = page.rows;
        self.page_starts.clear();
        if !self.rows.is_empty() {
            self.page_starts.push(0);
        }
        self.more = page.more;
        self.searching = false;
        self.current = true;
        self.selected = preferred
            .and_then(|id| self.rows.iter().position(|entry| entry.id == id))
            .or_else(|| (!self.rows.is_empty()).then_some(0));
    }

    pub fn append(&mut self, page: Page) -> Option<usize> {
        let start = (!page.rows.is_empty()).then_some(self.rows.len());
        self.page_starts.extend(start);
        self.rows.extend(page.rows);
        self.more = page.more;
        self.current = true;
        start
    }

    pub fn at_end(&self) -> bool {
        self.selected.is_some() && self.selected == self.rows.len().checked_sub(1)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected(&self) -> Option<&EntrySummary> {
        self.rows.get(self.selected?)
    }

    pub fn select(&mut self, index: usize, id: EntryId) -> bool {
        if self.rows.get(index).map(|entry| entry.id) != Some(id) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    #[cfg(target_os = "linux")]
    pub fn deselect(&mut self) {
        self.selected = None;
    }

    pub fn move_selection(&mut self, delta: isize) {
        if !self.rows.is_empty() {
            self.selected = Some(self.selected.map_or(0, |index| {
                index.saturating_add_signed(delta).min(self.rows.len() - 1)
            }));
        }
    }

    pub fn copy_allowed(&self, query: &str, checking: bool, copying: bool) -> bool {
        self.is_current(query) && !checking && !copying
    }

    pub fn is_current(&self, query: &str) -> bool {
        self.current && self.query == query
    }
}

pub(super) fn preview_image(entry: Option<&EntrySummary>, visible: bool) -> Option<EntryId> {
    entry
        .filter(|entry| visible && entry.kind == EntryKind::Image)
        .map(|entry| entry.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(ids: &[u64]) -> Page {
        Page {
            rows: ids
                .iter()
                .map(|&id| EntrySummary::new(EntryId(id), EntryKind::Text, "text"))
                .collect(),
            more: false,
        }
    }

    #[test]
    fn stale_rows_cannot_select_a_different_entry_after_filtering() {
        let mut results = HistoryResults::default();
        results.replace(page(&[1, 2]), None);
        results.move_selection(10);
        assert_eq!(results.selected().map(|entry| entry.id), Some(EntryId(2)));

        results.replace(page(&[1]), Some(EntryId(2)));
        assert!(!results.select(0, EntryId(2)));
        assert_eq!(results.selected().map(|entry| entry.id), Some(EntryId(1)));

        results.replace(Page::default(), None);
        results.move_selection(-1);
        assert_eq!(results.selected_index(), None);
    }

    #[test]
    fn failed_search_and_outdated_results_do_not_enable_copy() {
        let mut results = HistoryResults::default();
        results.replace(page(&[1]), None);
        assert!(results.copy_allowed("", false, false));
        let earlier = results.request("earlier".into());
        let latest = results.request("latest".into());
        assert!(!results.complete(earlier));
        assert!(results.complete(latest));
        assert!(!results.copy_allowed("latest", false, false));

        let retry = results.request("latest".into());
        assert!(results.complete(retry));
        results.replace(page(&[2]), None);
        assert!(results.copy_allowed("latest", false, false));
        assert!(!results.copy_allowed("next", false, false));
    }

    #[test]
    fn a_snapshot_invalidates_an_outstanding_search() {
        let mut results = HistoryResults::default();
        let search = results.request("earlier".into());
        results.request(String::new());
        results.replace(page(&[2]), None);
        assert!(!results.complete(search));
        assert!(results.copy_allowed("", false, false));
    }

    #[test]
    fn appending_pages_preserves_selection_and_tracks_boundaries() {
        let mut results = HistoryResults::default();
        let first = Page {
            more: true,
            ..page(&[4, 3])
        };
        results.replace(
            Page {
                rows: first.rows.clone(),
                more: first.more,
            },
            None,
        );
        results.move_selection(1);
        let request = results.request_more("").unwrap();
        assert!(results.copy_allowed("", false, false));
        assert_eq!(results.request_more(""), None);
        assert!(results.complete(request));
        assert_eq!(results.append(page(&[2, 1])), Some(2));
        assert_eq!(results.selected_index(), Some(1));
        assert!(results.matches_first_page(&first));
        assert_eq!(results.page_target(results.page_index(1), true), Some(2));
        results.move_selection(1);
        assert_eq!(results.page_target(results.page_index(2), false), Some(0));
        assert_eq!(results.page_target(results.page_index(2), true), None);
        results.clear();
        assert!(results.page_starts().is_empty());
    }
}
