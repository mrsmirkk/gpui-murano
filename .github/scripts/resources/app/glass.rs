use gpui::{AnyElement, Glass, div, prelude::*, px};

pub(super) fn elements() -> Vec<AnyElement> {
    let glass = |x: f32, y: f32, width: f32, height: f32, label: &'static str| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(24.))
            .glass(Glass::regular())
            .child(label)
            .into_any_element()
    };
    let mut elements = vec![glass(520., 250., 400., 260., "Panel")];
    elements
        .extend((0..8).map(|index| glass(300. + 104. * index as f32, 730., 96., 48., "Button")));
    elements
}
