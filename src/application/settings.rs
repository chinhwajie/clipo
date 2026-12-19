#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SearchMode {
    #[default]
    Contains,
    StartsWith,
}

impl SearchMode {
    pub fn matches(self, text: &str, query: &str) -> bool {
        match self {
            Self::Contains => text.contains(query),
            Self::StartsWith => text.starts_with(query),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Settings {
    pub search_mode: SearchMode,
    pub history_shortcut: Option<String>,
}
