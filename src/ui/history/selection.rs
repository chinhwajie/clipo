use crate::core::history::EntryId;

pub(super) struct HistorySelection {
    query: String,
    entries: Vec<EntryId>,
    selected_index: usize,
}

impl HistorySelection {
    pub fn new(entries: Vec<EntryId>) -> Self {
        Self {
            query: String::new(),
            entries,
            selected_index: 0,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entry_at(&self, index: usize) -> Option<EntryId> {
        self.entries.get(index).copied()
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_id().map(|_| self.selected_index)
    }

    pub fn selected_id(&self) -> Option<EntryId> {
        self.entry_at(self.selected_index)
    }

    pub fn select_entry(&mut self, index: usize, id: EntryId) -> bool {
        if self.entry_at(index) != Some(id) {
            return false;
        }
        self.selected_index = index;
        true
    }

    pub fn replace(&mut self, query: String, entries: Vec<EntryId>) {
        self.query = query;
        self.entries = entries;
        self.selected_index = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        self.selected_index = self
            .selected_index
            .saturating_add_signed(delta)
            .min(self.entries.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_rows_cannot_select_a_different_entry_after_filtering() {
        let first = EntryId(1);
        let second = EntryId(2);
        let mut results = HistorySelection::new(vec![first, second]);

        results.move_selection(10);
        assert_eq!(results.selected_id(), Some(second));

        results.replace("first".to_owned(), vec![first]);
        assert!(!results.select_entry(0, second));
        assert_eq!(results.selected_id(), Some(first));

        results.replace("missing".to_owned(), Vec::new());
        results.move_selection(-1);
        assert_eq!(results.selected_index(), None);
    }
}
