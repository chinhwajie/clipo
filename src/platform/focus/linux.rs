#[derive(Clone)]
pub(crate) struct ExternalApplication;

impl ExternalApplication {
    pub fn capture_foreground() -> Option<Self> {
        None
    }

    pub fn restore_focus(self) {}
}
