//! A page for comparing what this fork and GPUI need, which copy this directory to their examples.
//! It stays still for some seconds and is animated for some more, and prints when a phase begins.
//! Run it with `glass` for a panel and a row of buttons of glass over the page.

use std::time::Duration;

use gpui::{
    App, Bounds, Context, Window, WindowBounds, WindowOptions, div, hsla, linear_color_stop,
    linear_gradient, prelude::*, px, relative, rgb, size,
};
use gpui_platform::application;

mod glass;

struct Page {
    is_animated: bool,
    has_glass: bool,
    frames: u32,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        if self.is_animated {
            window.request_animation_frame();
        }
        let progress = (self.frames % 240) as f32 / 240.;
        let sidebar = div()
            .w(px(220.))
            .h_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgb(0x20242c))
            .text_color(rgb(0xd0d4dc))
            .children((0..24).map(|index| {
                div()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .when(index == 3, |item| item.bg(rgb(0x3b4252)))
                    .child(format!("Section {index}"))
            }));
        let cards = div().flex().gap_3().children((0..4).map(|index| {
            let hue = index as f32 / 4.;
            div()
                .flex_1()
                .h(px(120.))
                .p_3()
                .flex()
                .flex_col()
                .justify_between()
                .rounded_xl()
                .shadow_md()
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(hsla(hue, 0.7, 0.6, 1.), 0.),
                    linear_color_stop(hsla(hue, 0.7, 0.4, 1.), 1.),
                ))
                .text_color(rgb(0xffffff))
                .child(format!("Card {index}"))
                .child(
                    div().h_2().rounded_full().bg(hsla(0., 0., 1., 0.3)).child(
                        div()
                            .h_full()
                            .w(relative(progress))
                            .rounded_full()
                            .bg(rgb(0xffffff)),
                    ),
                )
        }));
        let table = div().flex().flex_col().children((0..22).map(|row| {
            div()
                .flex()
                .px_2()
                .py_0p5()
                .when(row % 2 == 0, |line| line.bg(rgb(0xeceff4)))
                .children((0..5).map(|column| {
                    div()
                        .flex_1()
                        .child(format!("Value {}", row * 37 + column * 11))
                }))
        }));
        div()
            .relative()
            .size_full()
            .flex()
            .bg(rgb(0xffffff))
            .text_sm()
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(cards)
                    .child(table),
            )
            .when(self.has_glass, |page| page.children(glass::elements()))
    }
}

fn main() {
    let has_glass = std::env::args().nth(1).as_deref() == Some("glass");
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let window = cx
            .open_window(options, |_, cx| {
                cx.new(|_| Page {
                    is_animated: false,
                    has_glass,
                    frames: 0,
                })
            })
            .expect("opening a window");
        cx.activate(true);
        cx.spawn(async move |cx| {
            // The first frames, caches and the display settle.
            let phases = [("still", false, 3), ("animated", true, 4), ("end", true, 6)];
            cx.background_executor().timer(Duration::from_secs(3)).await;
            for (name, is_animated, seconds) in phases {
                window
                    .update(cx, |page, _, cx| {
                        println!("{name} {}", page.frames);
                        if page.is_animated != is_animated {
                            page.is_animated = is_animated;
                            cx.notify();
                        }
                    })
                    .expect("updating the window");
                cx.background_executor()
                    .timer(Duration::from_secs(seconds))
                    .await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
