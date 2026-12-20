use std::time::Duration;

use gpui::{App, AsyncApp, Bounds, Pixels, Point, Size, Window, point, px, size};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(target_os = "windows")]
use windows as native;

pub(crate) struct HistoryPlacement {
    pointer: Option<Point<Pixels>>,
    probe: Option<native::Probe>,
}

impl HistoryPlacement {
    pub async fn capture(cx: &AsyncApp) -> Self {
        let pointer = native::pointer();
        let executor = cx.background_executor();
        // Accessibility can involve IPC to an unresponsive foreground app.
        let probe = futures_lite::future::race(executor.spawn(async { native::probe() }), async {
            executor.timer(Duration::from_millis(55)).await;
            None
        })
        .await;
        Self { pointer, probe }
    }

    pub fn apply(&self, window: &mut Window) {
        native::apply(window, self.pointer, self.probe.as_ref());
    }
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn choose_placement(
    caret: Option<Bounds<Pixels>>,
    pointer: Option<Point<Pixels>>,
    screen_at: impl Fn(Point<Pixels>) -> Option<(Bounds<Pixels>, Size<Pixels>)>,
) -> Option<Bounds<Pixels>> {
    caret
        .and_then(|caret| {
            let (area, popup) = screen_at(caret.origin)?;
            beside_caret(caret, area, popup)
        })
        .or_else(|| {
            let pointer = pointer?;
            let (area, popup) = screen_at(pointer)?;
            Some(beside_pointer(pointer, area, popup))
        })
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn beside_caret(
    caret: Bounds<Pixels>,
    area: Bounds<Pixels>,
    popup: Size<Pixels>,
) -> Option<Bounds<Pixels>> {
    if caret.size.height <= px(0.)
        || !area.contains(&caret.origin)
        || !area.contains(&caret.bottom_left())
        || popup.width > area.size.width
    {
        return None;
    }
    let gap = px(8.);
    let below = caret.bottom() + gap;
    let above = caret.top() - gap - popup.height;

    let y = if below + popup.height <= area.bottom() {
        below
    } else if above >= area.top() {
        above
    } else {
        return None;
    };
    let x = caret.left().clamp(area.left(), area.right() - popup.width);
    Some(Bounds::new(point(x, y), popup))
}

fn beside_pointer(
    pointer: Point<Pixels>,
    area: Bounds<Pixels>,
    popup: Size<Pixels>,
) -> Bounds<Pixels> {
    let popup = size(
        popup.width.min(area.size.width),
        popup.height.min(area.size.height),
    );
    let gap = px(10.);
    let right = pointer.x + gap;
    let below = pointer.y + gap;
    let x = if right + popup.width <= area.right() {
        right
    } else {
        pointer.x - gap - popup.width
    };
    let y = if below + popup.height <= area.bottom() {
        below
    } else {
        pointer.y - gap - popup.height
    };
    Bounds::new(
        point(
            x.clamp(area.left(), area.right() - popup.width),
            y.clamp(area.top(), area.bottom() - popup.height),
        ),
        popup,
    )
}

pub(crate) fn enable_history_resize(_window: &Window) {
    #[cfg(target_os = "macos")]
    macos::enable_resize(_window);
}

pub(crate) fn resize_history(window: &mut Window, width: Pixels, cx: &App) -> Pixels {
    let width = window.display(cx).map_or(width, |display| {
        width.min(display.visible_bounds().size.width)
    });
    #[cfg(target_os = "macos")]
    if macos::resize_history(window, width, cx) {
        return width;
    }
    window.resize(size(width, window.viewport_size().height));
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn caret_can_anchor_to_either_side_on_a_secondary_display() {
        let area = bounds(-1050., 30., 1050., 750.);
        let popup = size(px(640.), px(460.));
        let below = beside_caret(bounds(-900., 60., 0., 18.), area, popup).unwrap();
        assert_eq!(below.origin, point(px(-900.), px(86.)));
        let above = beside_caret(bounds(-90., 700., 1., 18.), area, popup).unwrap();
        assert_eq!(above.origin, point(px(-640.), px(232.)));
    }

    #[test]
    fn a_caret_without_room_falls_back_to_a_clamped_pointer() {
        let area = bounds(40., 24., 700., 480.);
        let popup = size(px(640.), px(460.));
        let caret = bounds(190., 245., 1., 16.);
        let pointer = point(px(60.), px(44.));
        assert_eq!(
            choose_placement(Some(caret), Some(pointer), |_| Some((area, popup))),
            Some(beside_pointer(pointer, area, popup)),
        );

        let small_area = bounds(40., 24., 500., 300.);
        assert_eq!(
            beside_pointer(point(px(539.), px(323.)), small_area, popup),
            small_area,
        );
    }
}
