//! Liquid glass, blur and transparent windows.
//!
//! Drag the glass over the page, and switch the material and the window background with the
//! buttons, which are glass too.

#![cfg_attr(target_family = "wasm", no_main)]

#[path = "example_support/fonts.rs"]
mod example_support;

use gpui::{
    App, Bounds, Context, Glass, GlassGlow, GlassScheme, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, SharedString, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, div, hsla, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, size, white,
};
use gpui_platform::application;

/// The page is always light. Otherwise, glass follows the appearance of the window.
const PAGE_SCHEME: GlassScheme = GlassScheme::Light;
const PANEL: gpui::Size<Pixels> = size(px(260.), px(150.));

#[derive(Clone, Copy, PartialEq)]
enum Material {
    Regular,
    Clear,
    Thick,
    Lens,
    Tinted,
    Blur,
}

impl Material {
    const ALL: [Self; 6] = [
        Self::Regular,
        Self::Clear,
        Self::Thick,
        Self::Lens,
        Self::Tinted,
        Self::Blur,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Regular => "Regular",
            Self::Clear => "Clear",
            Self::Thick => "Thick",
            Self::Lens => "Lens",
            Self::Tinted => "Tinted",
            Self::Blur => "Blur",
        }
    }

    fn glass(self) -> Glass {
        let glass = match self {
            Self::Regular => Glass::regular(),
            Self::Clear => Glass::clear(),
            Self::Thick => Glass::thick(),
            Self::Lens => Glass::lens(),
            Self::Tinted => Glass::regular().tint(hsla(0.58, 0.9, 0.5, 0.6)),
            Self::Blur => Glass::blur(px(12.)),
        };
        glass.scheme(PAGE_SCHEME)
    }
}

struct GlassExample {
    material: Material,
    background: WindowBackgroundAppearance,
    panel: Point<Pixels>,
    /// Where the panel was grabbed, relative to its origin.
    grabbed: Option<Point<Pixels>>,
    pointer: Point<Pixels>,
}

impl GlassExample {
    fn button<F: Fn(&mut Self, &mut Window) + 'static>(
        &self,
        label: &'static str,
        selected: bool,
        cx: &mut Context<Self>,
        select: F,
    ) -> impl IntoElement + use<F> {
        let glass = if selected {
            Glass::regular().tint(hsla(0.58, 0.9, 0.5, 0.75))
        } else {
            Glass::regular()
        }
        .scheme(PAGE_SCHEME);
        div()
            .id(label)
            .px_4()
            .py_2()
            .rounded_full()
            .glass(glass)
            .cursor_pointer()
            .text_sm()
            .text_color(if selected {
                white()
            } else {
                rgb(0x1c1c28).into()
            })
            .hover(|style| style.glass(glass.brightness(0.25)))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                select(this, window);
                cx.notify();
            }))
    }

    /// Something colorful and sharp to look at through the glass.
    fn page(&self) -> impl IntoElement {
        let card = |title: &'static str, from: Hsla, to: Hsla| {
            div()
                .flex_1()
                .h(px(130.))
                .p_4()
                .rounded(px(18.))
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(from, 0.),
                    linear_color_stop(to, 1.),
                ))
                .text_color(white())
                .text_xl()
                .child(title)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(rgb(0xf4f4f8).opacity(match self.background {
                WindowBackgroundAppearance::Opaque => 1.,
                WindowBackgroundAppearance::Transparent
                | WindowBackgroundAppearance::Blurred
                | WindowBackgroundAppearance::MicaBackdrop
                | WindowBackgroundAppearance::MicaAltBackdrop => 0.5,
            }))
            .child(div().text_3xl().child("Liquid glass in GPUI"))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(card(
                        "Refraction",
                        hsla(0.95, 0.9, 0.6, 1.),
                        hsla(0.08, 0.95, 0.55, 1.),
                    ))
                    .child(card(
                        "Blur",
                        hsla(0.55, 0.9, 0.5, 1.),
                        hsla(0.72, 0.8, 0.6, 1.),
                    ))
                    .child(card(
                        "Transparency",
                        hsla(0.35, 0.7, 0.4, 1.),
                        hsla(0.5, 0.8, 0.5, 1.),
                    )),
            )
            .children((0..3).map(|_| {
                SharedString::from(
                    "Glass shows whatever was painted before it. It bends the picture at its \
                     edges, splits light into colors, blurs, and leaves transparent windows \
                     transparent.",
                )
            }))
            .child(div().flex().h(px(60.)).children((0..36).map(|stripe| {
                div().flex_1().h_full().bg(if stripe % 2 == 0 {
                    hsla(stripe as f32 / 36., 0.85, 0.55, 1.)
                } else {
                    white()
                })
            })))
    }
}

impl Render for GlassExample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glass = self.material.glass().glow(GlassGlow {
            position: self.pointer - self.panel,
            radius: px(90.),
            strength: 0.25,
        });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .text_color(rgb(0x1c1c28))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.pointer = event.position;
                if event.pressed_button != Some(MouseButton::Left) {
                    this.grabbed = None;
                }
                if let Some(grabbed) = this.grabbed {
                    this.panel = event.position - grabbed;
                }
                cx.notify();
            }))
            .child(self.page())
            .child(
                div()
                    .absolute()
                    .left(self.panel.x)
                    .top(self.panel.y)
                    .w(PANEL.width)
                    .h(PANEL.height)
                    .rounded(px(36.))
                    .glass(glass)
                    .cursor_grab()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xl()
                    .child(self.material.name())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            this.grabbed = Some(event.position - this.panel);
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.grabbed = None),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom_5()
                    .left_0()
                    .right_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(div().flex().gap_3().children(Material::ALL.map(|material| {
                        self.button(
                            material.name(),
                            self.material == material,
                            cx,
                            move |this, _| this.material = material,
                        )
                    })))
                    .child(
                        div().flex().gap_3().children(
                            [
                                ("Opaque window", WindowBackgroundAppearance::Opaque),
                                (
                                    "Transparent window",
                                    WindowBackgroundAppearance::Transparent,
                                ),
                                ("Blurred window", WindowBackgroundAppearance::Blurred),
                            ]
                            .map(|(label, background)| {
                                self.button(
                                    label,
                                    self.background == background,
                                    cx,
                                    move |this, window| {
                                        this.background = background;
                                        window.set_background_appearance(background);
                                    },
                                )
                            }),
                        ),
                    ),
            )
    }
}

fn run_example() {
    application().run(|cx: &mut App| {
        if !example_support::load_fonts(cx) {
            return;
        }
        let bounds = Bounds::centered(None, size(px(820.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Glass".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| GlassExample {
                    material: Material::Regular,
                    background: WindowBackgroundAppearance::Opaque,
                    panel: point(px(290.), px(130.)),
                    grabbed: None,
                    pointer: Point::default(),
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    run_example();
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    run_example();
}
