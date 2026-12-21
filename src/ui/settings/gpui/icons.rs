use gpui::{
    IntoElement, LineCap, LineJoin, PathBuilder, PathStyle, Rgba, StrokeOptions, canvas, point,
    prelude::*, px,
};

use super::Section;

pub(super) fn icon(section: Section, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x, y| bounds.origin + point(px(x), px(y));
            let mut path =
                PathBuilder::stroke(px(1.2)).with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: 1.2,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
            let mut line = |points: &[(f32, f32)]| {
                if let Some((&(x, y), rest)) = points.split_first() {
                    path.move_to(at(x, y));
                    for &(x, y) in rest {
                        path.line_to(at(x, y));
                    }
                }
            };
            match section {
                Section::General => {
                    line(&[(2., 4.), (14., 4.)]);
                    line(&[(5., 2.5), (5., 5.5)]);
                    line(&[(2., 8.), (14., 8.)]);
                    line(&[(11., 6.5), (11., 9.5)]);
                    line(&[(2., 12.), (14., 12.)]);
                    line(&[(7., 10.5), (7., 13.5)]);
                }
                Section::Capture => {
                    line(&[(2., 6.), (2., 3.), (5., 3.)]);
                    line(&[(11., 3.), (14., 3.), (14., 6.)]);
                    line(&[(14., 10.), (14., 13.), (11., 13.)]);
                    line(&[(5., 13.), (2., 13.), (2., 10.)]);
                    line(&[(6., 8.), (10., 8.)]);
                }
                Section::Updates => {
                    line(&[(11., 2.5), (13.5, 5.), (11., 5.)]);
                    line(&[(5., 13.5), (2.5, 11.), (5., 11.)]);
                    path.move_to(at(3., 7.));
                    path.curve_to(at(8., 3.), at(4.5, 3.));
                    path.curve_to(at(13.5, 5.), at(11.5, 3.));
                    path.move_to(at(13., 9.));
                    path.curve_to(at(8., 13.), at(11.5, 13.));
                    path.curve_to(at(2.5, 11.), at(4.5, 13.));
                }
                Section::Storage => {
                    line(&[(2., 8.5), (4.5, 4.), (11.5, 4.), (14., 8.5)]);
                    line(&[(5., 10.5), (6., 10.5)]);
                    path.move_to(at(3.5, 8.5));
                    path.line_to(at(12.5, 8.5));
                    path.curve_to(at(14., 10.), at(14., 8.5));
                    path.line_to(at(14., 11.5));
                    path.curve_to(at(12.5, 13.), at(14., 13.));
                    path.line_to(at(3.5, 13.));
                    path.curve_to(at(2., 11.5), at(2., 13.));
                    path.line_to(at(2., 10.));
                    path.curve_to(at(3.5, 8.5), at(2., 8.5));
                    path.close();
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(16.))
    .flex_none()
}
