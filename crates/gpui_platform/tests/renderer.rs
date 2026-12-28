//! Rendering behavior that every platform's renderer must share.
//!
//! These tests draw scenes with [`gpui_platform::current_headless_renderer`]: Metal on macOS,
//! Direct3D 11 on Windows and wgpu on Linux, and read back the pixels.

use std::borrow::Cow;

use anyhow::{Context as _, Result};
use gpui::{
    AtlasKey, AtlasTile, Background, BgraImage, BorderStyle, Bounds, ColorSpace, ContentMask,
    Corners, DevicePixels, Edges, GlassParams, Hsla, ImageId, MonochromeSprite, PaintGlass,
    PlatformAtlas, PlatformHeadlessRenderer, Point, PolychromeSprite, Quad, RenderImageParams,
    RenderSvgParams, ScaledPixels, Scene, SharedString, Size, TransformationMatrix,
    linear_color_stop, linear_gradient,
};

/// Channels may differ by this much from the expected value, so the assertions hold across
/// drivers and gradient dithering without pinning exact rasterizer output.
const TOLERANCE: u8 = 3;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn headless_renderer() -> Result<Box<dyn PlatformHeadlessRenderer>> {
    gpui_platform::current_headless_renderer()?.context("this platform has no headless renderer")
}

fn render_gradient(
    renderer: &mut dyn PlatformHeadlessRenderer,
    width: i32,
    height: i32,
    background: Background,
) -> Result<BgraImage> {
    let mut quad = solid_quad(0., 0., width as f32, height as f32, gpui::black());
    quad.background = background;
    let mut scene = Scene::default();
    scene.insert_primitive(quad);
    scene.finish();
    renderer.render_scene_to_image(&scene, device_size(width, height))
}

/// Draws a horizontal gradient from `from` to `to` and returns the pixel halfway along it.
fn gradient_midpoint(
    renderer: &mut dyn PlatformHeadlessRenderer,
    from: Hsla,
    to: Hsla,
    color_space: ColorSpace,
) -> Result<[u8; 4]> {
    // An odd width puts the middle pixel's center exactly halfway along the gradient.
    let (width, height) = (65, 4);
    let background = linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))
        .color_space(color_space);
    let image = render_gradient(renderer, width, height, background)?;
    Ok(rgba_pixel(&image, width as usize / 2, height as usize / 2))
}

#[track_caller]
fn assert_color(actual: [u8; 4], expected: [u8; 4]) {
    assert!(
        colors_match(actual, expected),
        "pixel was {actual:?}, expected {expected:?}"
    );
}

fn colors_match(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(actual, expected)| actual.abs_diff(expected) <= TOLERANCE)
}

#[test]
fn gradients_interpolate_in_their_color_space() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let renderer = renderer.as_mut();

    // Halfway between red and blue, as CSS `color-mix()` gives it in each space.
    let (red, blue) = (gpui::red(), gpui::blue());
    let midpoint = gradient_midpoint(renderer, red, blue, ColorSpace::Srgb)?;
    assert_color(midpoint, [128, 0, 128, 255]);
    let midpoint = gradient_midpoint(renderer, red, blue, ColorSpace::Oklab)?;
    assert_color(midpoint, [140, 83, 162, 255]);

    // Red and blue have only 0 and 1 channels, which every transfer function leaves alone.
    // Mid-tone stops check that the stops are read in the right space: mixing them as linear
    // values gives 118 in sRGB and 117 in Oklab.
    let dark: Hsla = gpui::rgb(0x404040).into();
    let light: Hsla = gpui::rgb(0xc0c0c0).into();
    let midpoint = gradient_midpoint(renderer, dark, light, ColorSpace::Srgb)?;
    assert_color(midpoint, [128, 128, 128, 255]);
    let midpoint = gradient_midpoint(renderer, dark, light, ColorSpace::Oklab)?;
    assert_color(midpoint, [125, 125, 125, 255]);
    Ok(())
}

#[test]
fn gradient_angle_is_independent_of_aspect_ratio() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let background = linear_gradient(
        45.,
        linear_color_stop(gpui::red(), 0.),
        linear_color_stop(gpui::blue(), 1.),
    );
    for (width, height, dx, dy) in [(81, 23, 21, 5), (23, 81, 5, 21)] {
        let image = render_gradient(renderer.as_mut(), width, height, background)?;
        let (x, y) = (width as usize / 2, height as usize / 2);
        assert_pixel(&image, x + 5, y + 5, [128, 0, 128, 255]);
        assert_pixel(&image, x + dx, y - dy, [64, 0, 191, 255]);
        assert_pixel(&image, 0, height as usize - 1, [253, 0, 2, 255]);
        assert_pixel(&image, width as usize - 1, 0, [2, 0, 253, 255]);
    }
    Ok(())
}

#[test]
fn gradient_interpolates_between_stop_positions() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let background = linear_gradient(
        90.,
        linear_color_stop(gpui::red(), 0.125),
        linear_color_stop(gpui::blue(), 0.625),
    );
    let image = render_gradient(renderer.as_mut(), 68, 5, background)?;
    assert_pixel(&image, 0, 2, RED);
    assert_pixel(&image, 8, 2, RED);
    assert_pixel(&image, 25, 2, [128, 0, 128, 255]);
    assert_pixel(&image, 42, 2, BLUE);
    assert_pixel(&image, 67, 2, BLUE);
    Ok(())
}

#[test]
fn gradient_preserves_hard_stop_order() -> Result<()> {
    let mut renderer = headless_renderer()?;
    for to in [0.625, 0.25] {
        let background = linear_gradient(
            90.,
            linear_color_stop(gpui::red(), 0.625),
            linear_color_stop(gpui::blue(), to),
        );
        let image = render_gradient(renderer.as_mut(), 68, 5, background)?;
        assert_pixel(&image, 41, 2, RED);
        assert_pixel(&image, 42, 2, BLUE);
        assert_pixel(&image, 43, 2, BLUE);
    }
    Ok(())
}

#[test]
fn quads_draw_with_distinct_colors() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 32., 32., gpui::red()));
    scene.insert_primitive(solid_quad(32., 0., 32., 32., gpui::blue()));
    scene.finish();

    let image = renderer.render_scene_to_image(&scene, device_size(64, 32))?;
    assert_eq!(image.size(), device_size(64, 32));
    assert_pixel(&image, 8, 16, RED);
    assert_pixel(&image, 24, 16, RED);
    assert_pixel(&image, 40, 16, BLUE);
    assert_pixel(&image, 56, 16, BLUE);
    Ok(())
}

#[test]
fn images_have_each_requested_size() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(2., 2., 4., 3., gpui::red()));
    scene.finish();

    // 13 px rows are 52 bytes, so readback must strip any row padding the GPU adds.
    let image = renderer.render_scene_to_image(&scene, device_size(13, 7))?;
    assert_eq!(image.size(), device_size(13, 7));
    assert_pixel(&image, 0, 0, BLACK);
    assert_pixel(&image, 3, 3, RED);
    assert_pixel(&image, 12, 6, BLACK);

    let image = renderer.render_scene_to_image(&scene, device_size(17, 9))?;
    assert_eq!(image.size(), device_size(17, 9));
    assert_pixel(&image, 3, 3, RED);
    assert_pixel(&image, 16, 8, BLACK);

    let image = renderer.render_scene_to_image(&Scene::default(), device_size(13, 7))?;
    assert_eq!(image.size(), device_size(13, 7));
    assert!(image.pixels().iter().all(|pixel| *pixel == BLACK));
    Ok(())
}

#[test]
fn invalid_sizes_are_rejected() -> Result<()> {
    let mut renderer = headless_renderer()?;
    // Larger than any GPU's texture size limit.
    let too_large = 1 << 16;

    for size in [
        device_size(0, 8),
        device_size(8, 0),
        device_size(-1, 8),
        device_size(too_large, 8),
    ] {
        assert!(
            renderer.render_scene(&Scene::default(), size).is_err(),
            "render_scene should reject {size:?}"
        );
        assert!(
            renderer
                .render_scene_to_image(&Scene::default(), size)
                .is_err(),
            "render_scene_to_image should reject {size:?}"
        );
    }

    let image = renderer.render_scene_to_image(&Scene::default(), device_size(4, 4))?;
    assert_eq!(
        image.size(),
        device_size(4, 4),
        "a rejected size leaves the renderer usable"
    );
    Ok(())
}

/// An image drawn bigger than it is shows only its own pixels, up to its edges, where
/// filtering could otherwise blend in the image next to it in the atlas.
#[test]
fn images_sample_only_inside_their_tile() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let red = insert_image(&*atlas, 1, device_size(2, 2), &bgra(RED).repeat(4))?;
    let blue = insert_image(&*atlas, 2, device_size(2, 2), &bgra(BLUE).repeat(4))?;
    assert_eq!(red.texture_id, blue.texture_id);

    let image = renderer.render_scene_to_image(&sprite_scene(red, 64.), device_size(64, 64))?;
    for along in [0, 32, 63] {
        for (x, y) in [(along, 0), (along, 63), (0, along), (63, along)] {
            assert_pixel(&image, x, y, RED);
        }
    }
    Ok(())
}

#[test]
fn svg_dimensions_follow_the_atlas_tile() -> Result<()> {
    let renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let key = RenderSvgParams {
        path: "fractional".into(),
        size: device_size(20, 20),
    };
    for intrinsic_size in [Size::new(3., 1.), Size::new(3.1, 1.)] {
        let entry = atlas
            .get_or_insert_svg_with(key.clone(), &mut || {
                Ok(Some(gpui::SvgAlphaMask {
                    intrinsic_size,
                    size: device_size(20, 6),
                    bytes: vec![255; 120],
                }))
            })?
            .context("missing SVG tile")?;
        assert_eq!(entry.svg_size, Some(intrinsic_size));
        let hit = atlas
            .get_or_insert_svg_with(key.clone(), &mut || anyhow::bail!("unexpected rebuild"))?
            .context("missing cached SVG tile")?;
        assert_eq!(hit.tile, entry.tile);
        assert_eq!(hit.svg_size, Some(intrinsic_size));
        atlas.remove(&AtlasKey::Svg(key.clone()));
    }
    Ok(())
}

/// A monochrome sprite, such as an SVG icon, drawn bigger than its tile shows only its own
/// coverage up to its edges, where filtering could otherwise blend in the coverage of the
/// sprite next to it in the atlas.
#[test]
fn monochrome_sprites_sample_only_inside_their_tile() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let blank = insert_svg(&*atlas, "blank", device_size(2, 2), &[0; 4])?;
    let solid = insert_svg(&*atlas, "solid", device_size(2, 2), &[255; 4])?;
    assert_eq!(blank.texture_id, solid.texture_id);

    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 128., 64., gpui::black()));
    for (tile, x) in [(blank, 0.), (solid, 64.)] {
        let bounds = Bounds {
            origin: Point::new(ScaledPixels(x), ScaledPixels(0.)),
            size: Size::new(ScaledPixels(64.), ScaledPixels(64.)),
        };
        scene.insert_primitive(MonochromeSprite {
            order: 1,
            animation: Default::default(),
            tile,
            bounds,
            content_mask: ContentMask { bounds },
            color: gpui::red(),
            transformation: TransformationMatrix::unit(),
        });
    }
    scene.finish();

    let image = renderer.render_scene_to_image(&scene, device_size(128, 64))?;
    for along in [0, 32, 63] {
        for (x, y) in [(along, 0), (along, 63), (0, along), (63, along)] {
            assert_pixel(&image, x, y, BLACK);
            assert_pixel(&image, x + 64, y, RED);
        }
    }
    Ok(())
}

/// Image bytes are BGRA rows from the top, and the drawn image keeps that orientation and
/// channel order.
#[test]
fn images_draw_their_pixels_in_place() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let bytes = [RED, GREEN, BLUE, WHITE].map(bgra).concat();
    let tile = insert_image(&*atlas, 1, device_size(2, 2), &bytes)?;

    let image = renderer.render_scene_to_image(&sprite_scene(tile, 64.), device_size(64, 64))?;
    assert_pixel(&image, 4, 4, RED);
    assert_pixel(&image, 59, 4, GREEN);
    assert_pixel(&image, 4, 59, BLUE);
    assert_pixel(&image, 59, 59, WHITE);
    Ok(())
}

#[test]
fn removing_a_tile_frees_its_space_for_reuse() -> Result<()> {
    let renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let small = device_size(64, 64);
    let medium = device_size(500, 500);

    let keeper = insert_blank_image(&*atlas, 1, small)?;
    let removed = insert_blank_image(&*atlas, 2, medium)?;
    let kept = insert_blank_image(&*atlas, 3, medium)?;
    assert_eq!(removed.texture_id, keeper.texture_id);
    assert_eq!(kept.texture_id, keeper.texture_id);

    atlas.remove(&image_key(2));
    let replacement = insert_blank_image(&*atlas, 4, medium)?;
    assert_eq!(replacement.texture_id, keeper.texture_id);
    Ok(())
}

#[test]
fn removing_a_missing_tile_does_nothing() -> Result<()> {
    let renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    atlas.remove(&image_key(1));

    let tile = insert_blank_image(&*atlas, 1, device_size(4, 4))?;
    atlas.remove(&image_key(2));
    assert_eq!(insert_blank_image(&*atlas, 1, device_size(4, 4))?, tile);
    Ok(())
}

#[test]
fn tiles_too_wide_for_a_shared_texture_get_their_own() -> Result<()> {
    let renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let wide_size = device_size(1400, 300);

    let wide = insert_blank_image(&*atlas, 1, wide_size)?;
    let small = insert_blank_image(&*atlas, 2, device_size(32, 32))?;
    assert_ne!(wide.texture_id, small.texture_id);
    assert_eq!(wide.bounds.size, wide_size);
    Ok(())
}

/// Removing many tiny tiles and adding another never hands out the place of a tile that is
/// still in the atlas.
#[test]
fn tiny_tile_churn_does_not_overlap_a_live_tile() -> Result<()> {
    let renderer = headless_renderer()?;
    let atlas = renderer.sprite_atlas();
    let total = 65_535;

    let tiny = device_size(1, 1);
    let mut keeper = None;
    for id in 1..=total {
        keeper = Some(insert_image(&*atlas, id, tiny, &bgra(BLACK))?);
    }
    let keeper = keeper.context("no tiles were added")?;
    for id in 1..total {
        atlas.remove(&image_key(id));
    }
    let replacement = insert_image(&*atlas, total + 1, tiny, &bgra(RED))?;
    assert_ne!(
        (replacement.texture_id, replacement.bounds.origin),
        (keeper.texture_id, keeper.bounds.origin)
    );

    let mono_size = device_size(1, 8);
    let mono_bytes = [255; 8];
    let svg_key = |name: String| {
        AtlasKey::Svg(RenderSvgParams {
            path: SharedString::from(name),
            size: mono_size,
        })
    };
    let insert_svg = |name: String| -> Result<AtlasTile> {
        atlas
            .get_or_insert_with(svg_key(name), &mut || {
                Ok(Some((mono_size, Cow::Borrowed(&mono_bytes))))
            })?
            .context("the glyph wasn't added to the atlas")
    };
    let mut keeper = None;
    for index in 0..total {
        keeper = Some(insert_svg(format!("g{index}"))?);
    }
    let keeper = keeper.context("no glyphs were added")?;
    for index in 0..total - 1 {
        atlas.remove(&svg_key(format!("g{index}")));
    }
    let replacement = insert_svg("replacement".to_string())?;
    assert_ne!(
        (replacement.texture_id, replacement.bounds.origin),
        (keeper.texture_id, keeper.bounds.origin)
    );
    Ok(())
}

#[test]
fn glass_blurs_what_is_beneath_it() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = red_and_blue_halves();
    scene.insert_primitive(glass(20., 20., 60., 60., 6.));
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    // The edge between the halves is soft inside of the glass and sharp outside of it.
    assert_pixel(&image, 48, 10, RED);
    assert_pixel(&image, 51, 10, BLUE);
    let [red, green, blue, alpha] = rgba_pixel(&image, 48, 50);
    assert!((110..180).contains(&red), "red was {red}");
    assert!((80..150).contains(&blue), "blue was {blue}");
    assert!(green <= TOLERANCE, "green was {green}");
    assert_eq!(alpha, 255);
    // Blurring neither shifts nor darkens the picture.
    assert_pixel(&image, 24, 50, RED);
    assert_pixel(&image, 76, 50, BLUE);
    let [mirrored_red, _, mirrored_blue, _] = rgba_pixel(&image, 51, 50);
    assert!(red.abs_diff(mirrored_blue) <= TOLERANCE);
    assert!(blue.abs_diff(mirrored_red) <= TOLERANCE);
    Ok(())
}

#[test]
fn glass_does_not_show_what_is_drawn_after_it() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = red_and_blue_halves();
    scene.insert_primitive(glass(20., 20., 60., 60., 6.));
    scene.insert_primitive(solid_quad(40., 40., 20., 20., gpui::rgb(0x00ff00).into()));
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    // An opaque quad could be drawn early, but not beneath the glass.
    for (x, y) in [(40, 40), (50, 50), (59, 59)] {
        assert_pixel(&image, x, y, GREEN);
    }
    // It doesn't bleed into the glass around it either.
    for (x, y) in [(37, 50), (62, 50), (50, 37), (50, 62)] {
        let [_, green, _, _] = rgba_pixel(&image, x, y);
        assert!(green <= TOLERANCE, "green was {green} at {x}, {y}");
    }
    Ok(())
}

#[test]
fn glass_shows_the_glass_beneath_it() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 100., gpui::white()));
    let mut lower = glass(10., 30., 50., 40., 0.);
    lower.params.tint = [0., 0., 1., 1.];
    scene.insert_primitive(lower);
    scene.insert_primitive(glass(40., 10., 50., 80., 6.));
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    assert_pixel(&image, 20, 50, BLUE);
    assert_pixel(&image, 5, 50, WHITE);
    // The right edge of the lower glass at 60 is soft where the upper one covers it.
    let [red, _, blue, _] = rgba_pixel(&image, 60, 50);
    assert!((80..180).contains(&red), "red was {red}");
    assert_eq!(blue, 255);
    assert_pixel(&image, 85, 50, WHITE);
    Ok(())
}

#[test]
fn glass_shadows_do_not_fall_on_the_glass_beside_them() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 100., gpui::white()));
    let mut left = shadowed_glass(10., 30., 36., 40.);
    left.params.tint = [0., 0., 1., 1.];
    scene.insert_primitive(left);
    let mut right = shadowed_glass(54., 30., 36., 40.);
    right.params.tint = [0., 1., 0., 1.];
    scene.insert_primitive(right);
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    assert_pixel(&image, 44, 50, BLUE);
    assert_pixel(&image, 55, 50, GREEN);
    // Between them, both shadows add up: each lets less than two thirds of the light through.
    for x in [49, 50] {
        let [red, green, blue, _] = rgba_pixel(&image, x, 50);
        assert!((96..=106).contains(&red), "red was {red} at {x}");
        assert!(red == green && green == blue, "the shadow is colored");
    }
    Ok(())
}

#[test]
fn glass_fading_in_keeps_the_shadow_beneath_it() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 100., gpui::white()));
    scene.insert_primitive(shadowed_glass(10., 30., 36., 40.));
    scene.finish();
    let expected = renderer.render_scene_to_image(&scene, device_size(100, 100))?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 100., gpui::white()));
    scene.insert_primitive(shadowed_glass(10., 30., 36., 40.));
    let mut fading = glass(50., 30., 36., 40., 0.);
    fading.params.opacity = 0.004;
    scene.insert_primitive(fading);
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    for x in [50, 52, 60] {
        assert_pixel(&image, x, 50, rgba_pixel(&expected, x, 50));
    }
    assert!(rgba_pixel(&expected, 52, 50)[0] < 200, "there is no shadow");
    Ok(())
}

#[test]
fn glass_is_clipped_and_mixed_by_opacity() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 100., gpui::red()));
    let mut clipped = glass(10., 10., 80., 30., 0.);
    clipped.params.tint = [0., 0., 1., 1.];
    clipped.content_mask.bounds.size.width = ScaledPixels(40.);
    scene.insert_primitive(clipped);
    let mut translucent = glass(10., 60., 80., 30., 0.);
    translucent.params.tint = [0., 0., 1., 1.];
    translucent.params.opacity = 0.5;
    scene.insert_primitive(translucent);
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    let clip = 9 + 40;
    assert_pixel(&image, clip - 2, 25, BLUE);
    assert_pixel(&image, clip + 1, 25, RED);
    assert_pixel(&image, 50, 75, [128, 0, 128, 255]);
    Ok(())
}

#[test]
fn glass_keeps_the_background_transparent() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut empty = Scene::default();
    empty.finish();
    let empty = renderer.render_scene_to_image(&empty, device_size(100, 100))?;
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 100., 30., gpui::red().opacity(0.5)));
    scene.insert_primitive(glass(10., 10., 80., 80., 0.));
    scene.finish();
    let image = renderer.render_scene_to_image(&scene, device_size(100, 100))?;

    // Neither the background nor what is half transparent gets more opaque through glass.
    assert_pixel(&image, 50, 70, rgba_pixel(&empty, 50, 70));
    assert_pixel(&image, 50, 20, rgba_pixel(&image, 5, 20));
    Ok(())
}

#[test]
fn drawing_glass_leaves_no_trace_in_later_frames() -> Result<()> {
    let mut renderer = headless_renderer()?;
    let mut plain = red_and_blue_halves();
    plain.finish();
    let expected = renderer.render_scene_to_image(&plain, device_size(100, 100))?;
    for size in [100, 60, 140] {
        let mut scene = red_and_blue_halves();
        scene.insert_primitive(glass(10., 10., 40., 40., 6.));
        scene.finish();
        renderer.render_scene_to_image(&scene, device_size(size, size))?;
    }
    let actual = renderer.render_scene_to_image(&plain, device_size(100, 100))?;
    for (x, y) in [(5, 5), (30, 30), (49, 30), (50, 30), (90, 90)] {
        assert_eq!(rgba_pixel(&actual, x, y), rgba_pixel(&expected, x, y));
    }
    Ok(())
}

/// A scene of 100 by 100 pixels that is red on the left and blue on the right.
fn red_and_blue_halves() -> Scene {
    let mut scene = Scene::default();
    scene.insert_primitive(solid_quad(0., 0., 50., 100., gpui::red()));
    scene.insert_primitive(solid_quad(50., 0., 50., 100., gpui::blue()));
    scene
}

/// Glass that only blurs, by a kernel of `blur` pixels. Like all glass, it draws one pixel beyond
/// its shape.
fn glass(x: f32, y: f32, width: f32, height: f32, blur: f32) -> PaintGlass {
    let bounds = solid_quad(x - 1., y - 1., width + 2., height + 2., gpui::black()).bounds;
    let half_size = [width / 2., height / 2.];
    PaintGlass {
        order: 0,
        bounds,
        content_mask: ContentMask { bounds },
        params: Box::new(GlassParams {
            center: [x + half_size[0], y + half_size[1]],
            half_size,
            edge_blur: 1.,
            power: 2.,
            scale: 1.,
            blur,
            magnify: 1.,
            opacity: 1.,
            range_high: 1.,
            saturation: 1.,
            shadow_radius: 1.,
            glow_radius: 1.,
            light: [0., -1.],
            ..GlassParams::default()
        }),
    }
}

/// Glass that shows what is behind it as it is, with a shadow around it.
fn shadowed_glass(x: f32, y: f32, width: f32, height: f32) -> PaintGlass {
    let mut glass = glass(x, y, width, height, 0.);
    glass.params.shadow = 1.;
    glass.params.shadow_radius = 20.;
    glass.bounds = glass.bounds.dilate(ScaledPixels(42.));
    glass.content_mask.bounds = glass.bounds;
    glass
}

fn device_size(width: i32, height: i32) -> Size<DevicePixels> {
    Size {
        width: DevicePixels(width),
        height: DevicePixels(height),
    }
}

fn solid_quad(x: f32, y: f32, width: f32, height: f32, color: Hsla) -> Quad {
    let bounds = Bounds {
        origin: Point {
            x: x.into(),
            y: y.into(),
        },
        size: Size {
            width: width.into(),
            height: height.into(),
        },
    };
    Quad {
        order: 0,
        border_style: BorderStyle::Solid,
        bounds,
        content_mask: ContentMask { bounds },
        background: color.into(),
        border_color: color,
        corner_radii: Corners::default(),
        border_widths: Edges::default(),
    }
}

/// A scene drawing `tile` as a square `side` pixels wide at the origin.
fn sprite_scene(tile: AtlasTile, side: f32) -> Scene {
    let bounds = Bounds {
        origin: Point::default(),
        size: Size {
            width: ScaledPixels(side),
            height: ScaledPixels(side),
        },
    };
    let mut scene = Scene::default();
    scene.insert_primitive(PolychromeSprite {
        order: 0,
        pad: 0,
        tile,
        grayscale: false.into(),
        opacity: 1.0,
        bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Corners::default(),
    });
    scene.finish();
    scene
}

/// The bytes the atlas takes for an RGBA pixel.
fn bgra([red, green, blue, alpha]: [u8; 4]) -> [u8; 4] {
    [blue, green, red, alpha]
}

fn image_key(id: usize) -> AtlasKey {
    AtlasKey::Image(RenderImageParams {
        image_id: ImageId(id),
        frame_index: 0,
    })
}

fn insert_image(
    atlas: &dyn PlatformAtlas,
    id: usize,
    size: Size<DevicePixels>,
    bytes: &[u8],
) -> Result<AtlasTile> {
    atlas
        .get_or_insert_with(image_key(id), &mut || {
            Ok(Some((size, Cow::Borrowed(bytes))))
        })?
        .context("the image wasn't added to the atlas")
}

/// Adds a monochrome tile of one coverage byte per pixel, as an SVG icon would be.
fn insert_svg(
    atlas: &dyn PlatformAtlas,
    path: &'static str,
    size: Size<DevicePixels>,
    coverage: &[u8],
) -> Result<AtlasTile> {
    let key = AtlasKey::Svg(RenderSvgParams {
        path: SharedString::from(path),
        size,
    });
    atlas
        .get_or_insert_with(key, &mut || Ok(Some((size, Cow::Borrowed(coverage)))))?
        .context("the SVG wasn't added to the atlas")
}

fn insert_blank_image(
    atlas: &dyn PlatformAtlas,
    id: usize,
    size: Size<DevicePixels>,
) -> Result<AtlasTile> {
    let bytes = vec![0; size.width.0 as usize * size.height.0 as usize * 4];
    insert_image(atlas, id, size, &bytes)
}

fn rgba_pixel(image: &gpui::BgraImage, x: usize, y: usize) -> [u8; 4] {
    let [blue, green, red, alpha] = image.pixels()[y * usize::from(image.size().width) + x];
    [red, green, blue, alpha]
}

#[track_caller]
fn assert_pixel(image: &gpui::BgraImage, x: usize, y: usize, expected: [u8; 4]) {
    let actual = rgba_pixel(image, x, y);
    assert!(
        colors_match(actual, expected),
        "pixel ({x}, {y}) was {actual:?}, expected {expected:?}"
    );
}
