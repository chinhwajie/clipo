use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{App, Global, Pixels, Task, px};

use crate::core::settings::{HistoryGeometry, Settings};

pub(in crate::ui) const MIN_LIST_WIDTH: f32 = 176.;
pub(super) const DIVIDER_WIDTH: f32 = 7.;

pub(super) const PREVIEW_RESIZE_TIMEOUT: Duration = Duration::from_millis(300);

struct HistoryLayout {
    // GTK close callbacks can remember a measurement while GPUI owns the app borrow.
    geometry: Rc<Cell<HistoryGeometry>>,
    save_task: Option<Task<()>>,
}

impl Global for HistoryLayout {}

pub(in crate::ui) fn initialize(cx: &mut App) {
    cx.set_global(HistoryLayout {
        geometry: Rc::new(Cell::new(cx.global::<Settings>().history_geometry)),
        save_task: None,
    });
}

pub(in crate::ui) fn current(cx: &App) -> HistoryGeometry {
    cx.global::<HistoryLayout>().geometry.get()
}

#[cfg(target_os = "linux")]
pub(super) fn shared(cx: &App) -> Rc<Cell<HistoryGeometry>> {
    cx.global::<HistoryLayout>().geometry.clone()
}

pub(super) fn update(cx: &mut App, geometry: HistoryGeometry) {
    if geometry == current(cx) {
        return;
    }
    let save_task = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        cx.update(save);
    });
    let layout = cx.global_mut::<HistoryLayout>();
    layout.geometry.set(geometry);
    layout.save_task = Some(save_task);
}

pub(in crate::ui) fn save(cx: &mut App) {
    let geometry = current(cx);
    if geometry != cx.global::<Settings>().history_geometry {
        cx.global_mut::<Settings>().history_geometry = geometry;
    }
}

pub(super) fn preview_target_width(
    geometry: HistoryGeometry,
    visible: bool,
    list: Pixels,
) -> Pixels {
    if visible {
        popup_width(geometry, true)
    } else {
        list
    }
}

fn list_range(available: Pixels) -> (Pixels, Pixels) {
    let min = px(MIN_LIST_WIDTH).min(available * 0.5);
    let max = available - px(128.).min(available * 0.5);
    (min, max)
}

pub(super) fn panes(width: Pixels, split_permille: u16) -> (Pixels, Pixels) {
    let available = (width - px(DIVIDER_WIDTH)).max(px(0.));
    let (min, max) = list_range(available);
    let left = (available * (f32::from(split_permille) / 1000.)).round();
    (left.clamp(min, max), available)
}

pub(in crate::ui) fn split_for_width(width: Pixels, left: Pixels) -> u16 {
    let available = width - px(DIVIDER_WIDTH);
    let (min, max) = list_range(available);
    (left.clamp(min, max).as_f32() / available.as_f32() * 1000.).round() as u16
}

pub(in crate::ui) fn popup_width(geometry: HistoryGeometry, preview: bool) -> Pixels {
    let width = px(geometry.width as f32);
    if preview {
        width
    } else {
        panes(width, geometry.split_permille).0
    }
}

pub(in crate::ui) fn remember_resize(geometry: &mut HistoryGeometry, width: Pixels, preview: bool) {
    if preview {
        geometry.width = width.round().as_f32() as u32;
    } else {
        let old_width = px(geometry.width as f32);
        let old_list = popup_width(*geometry, false);
        let expanded = (old_width + width - old_list).max(px(HistoryGeometry::MIN_WIDTH as f32));
        geometry.width = expanded.round().as_f32() as u32;
        geometry.split_permille = split_for_width(expanded, width);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_the_collapsed_popup_keeps_the_preview_width() {
        let mut geometry = HistoryGeometry::default();
        let list = popup_width(geometry, false);
        let preview_and_divider = popup_width(geometry, true) - list;
        remember_resize(&mut geometry, list + px(53.), false);
        assert_eq!(popup_width(geometry, false), list + px(53.));
        assert_eq!(
            popup_width(geometry, true) - popup_width(geometry, false),
            preview_and_divider
        );
    }
}
