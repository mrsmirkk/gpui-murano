//! What glass adds to a frame: the same page without glass, and with glass of several sizes,
//! numbers and depths over it. Run with `--features bench-support`.

use std::{fmt, time::Duration};

use gpui::{
    AnyElement, BenchAppContext, Context, Glass, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, hsla, linear_color_stop, linear_gradient, px, size,
};

const WINDOW_WIDTH: f32 = 1920.;
const WINDOW_HEIGHT: f32 = 1080.;

#[derive(Clone, Copy)]
enum Scenario {
    NoGlass,
    Panel,
    BlurPanel,
    Toolbar,
    ToolbarWithoutShadows,
    /// Buttons side by side, as applications have them.
    LabelledToolbar,
    Stack,
    FullWindow,
}

impl Scenario {
    const ALL: [Self; 8] = [
        Self::NoGlass,
        Self::Panel,
        Self::BlurPanel,
        Self::Toolbar,
        Self::ToolbarWithoutShadows,
        Self::LabelledToolbar,
        Self::Stack,
        Self::FullWindow,
    ];

    fn glasses(self) -> usize {
        match self {
            Self::NoGlass => 0,
            Self::Panel | Self::BlurPanel | Self::FullWindow => 1,
            Self::Toolbar | Self::ToolbarWithoutShadows | Self::LabelledToolbar => 12,
            Self::Stack => 5,
        }
    }

    fn elements(self) -> Vec<AnyElement> {
        let panel = |x: f32, y: f32, width: f32, height: f32, glass: Glass| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .h(px(height))
                .rounded(px(24.))
                .glass(glass)
                .into_any_element()
        };
        let toolbar = |glass: Glass| {
            (0..self.glasses())
                .map(|index| {
                    let x = 60. + 150. * index as f32;
                    panel(x, 960., 96., 48., glass)
                })
                .collect::<Vec<_>>()
        };
        match self {
            Self::NoGlass => Vec::new(),
            Self::Panel => vec![panel(760., 390., 400., 300., Glass::regular())],
            Self::BlurPanel => vec![panel(760., 390., 400., 300., Glass::blur(px(12.)))],
            Self::Toolbar => toolbar(Glass::regular()),
            Self::ToolbarWithoutShadows => toolbar(Glass::regular().without_shadow()),
            Self::LabelledToolbar => (0..self.glasses())
                .map(|index| {
                    div()
                        .absolute()
                        .left(px(60. + 104. * index as f32))
                        .top(px(960.))
                        .w(px(96.))
                        .h(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(24.))
                        .glass(Glass::regular())
                        .child("Button")
                        .into_any_element()
                })
                .collect(),
            Self::Stack => (0..self.glasses())
                .map(|index| {
                    let offset = 40. * index as f32;
                    panel(600. + offset, 300. + offset, 400., 300., Glass::regular())
                })
                .collect(),
            Self::FullWindow => vec![panel(
                0.,
                0.,
                WINDOW_WIDTH,
                WINDOW_HEIGHT,
                Glass::blur(px(24.)),
            )],
        }
    }
}

impl fmt::Display for Scenario {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoGlass => "no-glass",
            Self::Panel => "panel",
            Self::BlurPanel => "blur-panel",
            Self::Toolbar => "toolbar-12",
            Self::ToolbarWithoutShadows => "toolbar-12-without-shadows",
            Self::LabelledToolbar => "toolbar-12-with-labels",
            Self::Stack => "stack-5",
            Self::FullWindow => "full-window-blur",
        })
    }
}

struct Page {
    scenario: Scenario,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_wrap()
                    .children((0..18 * 32).map(|index| {
                        let hue = index as f32 / (18. * 32.);
                        div().w(px(60.)).h(px(60.)).p_1().child(
                            div().size_full().rounded(px(8.)).bg(linear_gradient(
                                135.,
                                linear_color_stop(hsla(hue, 0.8, 0.6, 1.), 0.),
                                linear_color_stop(hsla(hue, 0.8, 0.3, 1.), 1.),
                            )),
                        )
                    })),
            )
            .children(self.scenario.elements())
    }
}

#[gpui::bench(inputs = Scenario::ALL, input_name = "scene", group = "Glass")]
fn glass(scenario: &Scenario, cx: &mut BenchAppContext) {
    let scenario = *scenario;
    let mut window = cx.add_empty_window();
    window.simulate_resize(size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)));
    let page = window.update(|window, cx| window.replace_root(cx, |_, _| Page { scenario }));
    cx.run_until_idle();
    window.update(|window, _| window.refresh());
    cx.run_until_idle();
    window.update(|window, _| {
        assert_eq!(window.rendered_scene().glasses.len(), scenario.glasses());
    });
    cx.bench_renderer(page, |_, window, cx| {
        window.refresh();
        cx.notify();
    });
}

gpui::bench_group! {
    name = benches;
    config = criterion::Criterion::default()
        .sample_size(20)
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(3))
        .without_plots();
    targets = glass
}
gpui::bench_main!(benches);
