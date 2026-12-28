use gpui::{
    Bounds, Glass, GlassScheme, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, black,
    div, fill, hsla, linear_color_stop, linear_gradient, point, px, size, white,
};

use crate::cells::{Grid, label, painted, scene_root};
use crate::scene::{Palette, SceneSpec, element_view};

/// Plain blur of several radii and corners.
pub(crate) fn glass_blur() -> SceneSpec {
    SceneSpec::new(
        "glass_blur",
        "Each cell has a rounded panel over colored stripes. The stripes are sharp around every \
         panel and at radius 0, and get softer from left to right without getting darker or \
         shifting. Panels have the same outline as the thin line drawn over it. The second row \
         has a translucent white background over the blur, and the third is half transparent, so \
         sharp stripes show through the blurred ones.",
        size(px(620.), px(400.)),
        |palette, _, cx| {
            let palette = *palette;
            element_view(cx, move |_, _| {
                let radii = [0., 2., 8., 24.];
                let panel = move |radius: f32| {
                    div()
                        .w(px(72.))
                        .h(px(56.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(palette.border)
                        .backdrop_blur(px(radius))
                };
                scene_root(&palette, "glass · blur").child(
                    Grid::new(
                        &palette,
                        size(px(104.), px(88.)),
                        radii.map(|radius| format!("{radius} px")),
                    )
                    .row("blur", radii.map(|radius| on_stripes(panel(radius))))
                    .row(
                        "blur + background",
                        radii.map(|radius| on_stripes(panel(radius).bg(white().opacity(0.4)))),
                    )
                    .row(
                        "opacity 0.5",
                        radii.map(|radius| on_stripes(panel(radius).opacity(0.5))),
                    ),
                )
            })
        },
    )
}

/// The liquid materials in several shapes.
pub(crate) fn glass_materials() -> SceneSpec {
    SceneSpec::new(
        "glass_materials",
        "Rows are materials and columns are shapes over stripes. Stripes bend at the edges of \
         every shape and continue straight in the middle. Regular glass blurs slightly, clear \
         glass hardly, thick glass strongly and the lens not at all. A fine bright line runs \
         around each shape, brightest at the top and the bottom, and a soft shadow lies below. \
         Light glass is brighter than the stripes and dark glass is dimmer. The tinted column \
         is blue.",
        size(px(700.), px(700.)),
        |palette, _, cx| {
            let palette = *palette;
            element_view(cx, move |_, _| {
                let cell = size(px(120.), px(100.));
                let shapes = move |glass: Glass| {
                    [
                        on_stripes(div().w(px(96.)).h(px(36.)).rounded_full().glass(glass)),
                        on_stripes(div().w(px(88.)).h(px(64.)).rounded(px(16.)).glass(glass)),
                        on_stripes(div().size(px(56.)).rounded_full().glass(glass)),
                        on_stripes(
                            div()
                                .w(px(96.))
                                .h(px(36.))
                                .rounded_full()
                                .glass(glass.tint(hsla(0.58, 0.9, 0.5, 0.7))),
                        ),
                    ]
                };
                scene_root(&palette, "glass · materials").child(
                    Grid::new(
                        &palette,
                        cell,
                        ["capsule", "rounded", "circle", "tinted capsule"],
                    )
                    .row(
                        "regular, light",
                        shapes(Glass::regular().scheme(GlassScheme::Light)),
                    )
                    .row(
                        "regular, dark",
                        shapes(Glass::regular().scheme(GlassScheme::Dark)),
                    )
                    .row(
                        "clear, light",
                        shapes(Glass::clear().scheme(GlassScheme::Light)),
                    )
                    .row(
                        "thick, light",
                        shapes(Glass::thick().scheme(GlassScheme::Light)),
                    )
                    .row("lens", shapes(Glass::lens().scheme(GlassScheme::Light))),
                )
            })
        },
    )
}

/// What glass shows depends on what is painted before and after it.
pub(crate) fn glass_order() -> SceneSpec {
    SceneSpec::new(
        "glass_order",
        "The orange square is blurred where a panel covers it and it was painted before, and \
         sharp over the panel where it was painted after. In a layer it is the same. Of two \
         overlapping panels, the upper one shows the lower one's edge blurred. Clipped glass \
         ends at a sharp vertical line without a shadow or bright edge there. The opaque square \
         next to the glass stays sharp up to the panel's edge.",
        size(px(620.), px(300.)),
        |palette, _, cx| {
            let palette = *palette;
            element_view(cx, move |_, _| {
                let cell =
                    |name: &'static str, paint: fn(Bounds<Pixels>, &Palette, &mut Window)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(label(&palette, name))
                            .child(div().w(px(180.)).h(px(96.)).child(painted(
                                move |bounds, window, _| {
                                    window.paint_quad(fill(bounds, palette.surface));
                                    paint(bounds, &palette, window);
                                },
                            )))
                    };
                scene_root(&palette, "glass · draw order").child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .child(cell("square before", |bounds, _, window| {
                            window.paint_quad(square(bounds, 60.));
                            paint_panel(bounds, 20., Glass::blur(px(6.)), window);
                        }))
                        .child(cell("square after", |bounds, _, window| {
                            paint_panel(bounds, 20., Glass::blur(px(6.)), window);
                            window.paint_quad(square(bounds, 60.));
                        }))
                        .child(cell("before and after in a layer", |bounds, _, window| {
                            window.paint_layer(|window| {
                                window.paint_quad(square(bounds, 34.));
                                paint_panel(bounds, 20., Glass::blur(px(6.)), window);
                                window.paint_quad(square(bounds, 90.));
                            });
                        }))
                        .child(cell("glass over glass", |bounds, _, window| {
                            window.paint_quad(square(bounds, 40.));
                            paint_panel(bounds, 8., Glass::regular(), window);
                            paint_panel(bounds, 64., Glass::regular(), window);
                        }))
                        .child(cell("clipped", |bounds, _, window| {
                            window.paint_quad(square(bounds, 40.));
                            let mut mask = bounds;
                            mask.size.width = px(90.);
                            window.with_content_mask(
                                Some(gpui::ContentMask { bounds: mask }),
                                |window| paint_panel(bounds, 20., Glass::regular(), window),
                            );
                        }))
                        .child(cell("square beside", |bounds, _, window| {
                            paint_panel(bounds, 8., Glass::thick().without_shadow(), window);
                            window.paint_quad(square(bounds, 108.));
                        })),
                )
            })
        },
    )
}

fn square(cell: Bounds<Pixels>, x: f32) -> gpui::PaintQuad {
    fill(
        Bounds::new(cell.origin + point(px(x), px(28.)), size(px(40.), px(40.))),
        gpui::rgb(0xe8792b),
    )
}

fn paint_panel(cell: Bounds<Pixels>, x: f32, glass: Glass, window: &mut Window) {
    window.paint_glass(
        Bounds::new(cell.origin + point(px(x), px(18.)), size(px(100.), px(60.))),
        gpui::Corners::all(px(14.)),
        &glass,
    );
}

/// `content` in the middle of colored stripes that fill the cell.
fn on_stripes(content: impl IntoElement) -> impl IntoElement {
    div()
        .relative()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset_0()
                .child(painted(|bounds, window, _| paint_stripes(bounds, window))),
        )
        .child(content)
}

fn paint_stripes(bounds: Bounds<Pixels>, window: &mut Window) {
    window.paint_quad(fill(
        bounds,
        linear_gradient(
            90.,
            linear_color_stop(hsla(0.55, 0.7, 0.75, 1.), 0.),
            linear_color_stop(hsla(0.95, 0.7, 0.8, 1.), 1.),
        ),
    ));
    let width = px(6.);
    let colors: [Hsla; 4] = [
        gpui::rgb(0xd6336c).into(),
        black().opacity(0.8),
        gpui::rgb(0x1971c2).into(),
        white(),
    ];
    let count = (bounds.size.width / (width * 2.)) as usize;
    for index in 0..count {
        window.paint_quad(fill(
            Bounds::new(
                bounds.origin + point(width * (2 * index) as f32, px(0.)),
                size(width, bounds.size.height),
            ),
            colors[index % colors.len()],
        ));
    }
    let middle = bounds.origin.y + bounds.size.height * 0.5;
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.origin.x, middle - px(3.)),
            size(bounds.size.width, px(6.)),
        ),
        gpui::rgb(0xf59f00),
    ));
}
