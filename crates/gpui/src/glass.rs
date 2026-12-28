//! Glass: material that blurs and bends whatever was painted before it.
//!
//! The look of the liquid materials (the presets' values and the way light is computed in the
//! shaders) comes from rust-glass 0.4.0, Copyright (c) 2026 Mohammad Amara, MIT license.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::{
    Bounds, Corners, DevicePixels, Hsla, PaintGlass, Pixels, Point, ScaledPixels, Size,
    WindowAppearance, point, px,
};

/// How many times the picture behind glass is halved to blur it.
pub const GLASS_BLUR_LEVELS: u32 = 7;

/// Captured areas start and end at multiples of this, so that every blur level halves evenly.
pub const GLASS_CAPTURE_ALIGNMENT: u32 = 1 << GLASS_BLUR_LEVELS;

/// Whether glass is adjusted for dark text on a light interface or the other way around.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum GlassScheme {
    /// Bright glass, for dark content.
    Light,
    /// Dim glass, for light content.
    Dark,
}

impl From<WindowAppearance> for GlassScheme {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// The darkest and the brightest value glass lets through, from 0 to 1. What is behind the glass
/// is compressed into this range, which keeps the content on top of it readable.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlassRange {
    /// What black behind the glass turns into.
    pub low: f32,
    /// What white behind the glass turns into.
    pub high: f32,
}

impl GlassRange {
    /// Leaves brightness alone.
    pub const FULL: Self = Self { low: 0., high: 1. };

    /// A range from `low` to `high`.
    pub const fn new(low: f32, high: f32) -> Self {
        Self { low, high }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(lerp(self.low, other.low, t), lerp(self.high, other.high, t))
    }
}

/// Light under a finger or pointer that presses on glass.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlassGlow {
    /// Where the light is, relative to the window.
    pub position: Point<Pixels>,
    /// How far the light spreads.
    pub radius: Pixels,
    /// How strong the light is, from 0 to 1.
    pub strength: f32,
}

/// A material that shows what was painted before it blurred, bent and tinted.
///
/// Start from [`Glass::blur`] for frosted glass, or from [`Glass::regular`], [`Glass::clear`],
/// [`Glass::thick`] or [`Glass::lens`] for liquid glass, and adjust from there:
///
/// ```
/// use gpui::{Glass, black, div, prelude::*, px};
///
/// let toolbar = div().rounded_full().glass(Glass::regular());
/// let sidebar = div().glass(Glass::thick().tint(black().opacity(0.2)));
/// let popover = div().rounded_lg().backdrop_blur(px(16.));
/// # let _ = (toolbar, sidebar, popover);
/// ```
///
/// Glass works in opaque and in transparent windows. In a transparent window it blurs what the
/// window itself painted; blur the desktop behind it with
/// [`WindowBackgroundAppearance::Blurred`](crate::WindowBackgroundAppearance::Blurred).
///
/// Lengths are in logical pixels, everything else is a factor where 0 turns the effect off.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Glass {
    /// How far the curved edge moves the picture behind it inwards.
    pub refraction: Pixels,
    /// How wide the curved edge is.
    pub depth: Pixels,
    /// How far the outermost edge moves the picture outwards.
    pub outer_refraction: Pixels,
    /// How wide the outermost edge is.
    pub outer_depth: Pixels,
    /// How much the edge splits colors.
    pub dispersion: f32,
    /// The blur radius of the picture behind the glass, as in CSS `backdrop-filter: blur()`: the
    /// standard deviation of the blur. Limited to about 98 device pixels.
    pub blur: Pixels,
    /// How much the glass enlarges the picture behind it. 1 leaves the size alone.
    pub magnify: f32,
    /// The range of brightness for [`GlassScheme::Light`].
    pub light_range: GlassRange,
    /// The range of brightness for [`GlassScheme::Dark`].
    pub dark_range: GlassRange,
    /// Color strength of the picture behind the glass. 1 leaves colors alone.
    pub saturation: f32,
    /// Strength of the bright line around the edge.
    pub rim: f32,
    /// Width of the bright line.
    pub rim_width: Pixels,
    /// How bright the line is where no light falls on it, relative to where it does.
    pub rim_base: f32,
    /// Strength of the dark line inside the edge.
    pub dark_edge: f32,
    /// Strength of the soft shade where the surface curves away.
    pub edge_shade: f32,
    /// How much light from the surroundings spills onto the edge.
    pub light_spill: f32,
    /// Light gathered inside the side away from the light.
    pub inner_glow: f32,
    /// Shade inside the side facing the light.
    pub inner_shadow: f32,
    /// Strength of the shadow under the glass.
    pub shadow: f32,
    /// Blur radius of the shadow.
    pub shadow_radius: Pixels,
    /// How far down the shadow is moved.
    pub shadow_offset: Pixels,
    /// How much the shadow takes on the color of the picture behind the glass.
    pub shadow_tint: f32,
    /// How sharp the edge stays compared to the middle: 0 blurs both alike and 1 keeps the edge clear.
    pub edge_clarity: f32,
    /// A color laid over the glass, as strong as its alpha.
    pub tint: Option<Hsla>,
    /// How much the tint follows the brightness behind the glass.
    pub tint_follow: f32,
    /// Added to the red, green and blue of the glass, to pull it towards a theme's color.
    pub color_shift: [f32; 3],
    /// Lightens the whole glass, for example while it is hovered.
    pub brightness: f32,
    /// Turns the light, in radians. 0 is light from above.
    pub light_angle: f32,
    /// Light under a press.
    pub glow: Option<GlassGlow>,
    /// 0 rounds corners like GPUI's quads and 1 eases them into the sides, like Apple's.
    pub corner_smoothing: f32,
    /// Light or dark glass. `None` follows the window's appearance.
    pub scheme: Option<GlassScheme>,
}

impl Glass {
    const PLAIN: Self = Self {
        refraction: px(0.),
        depth: px(1.),
        outer_refraction: px(0.),
        outer_depth: px(1.),
        dispersion: 0.,
        blur: px(0.),
        magnify: 1.,
        light_range: GlassRange::FULL,
        dark_range: GlassRange::FULL,
        saturation: 1.,
        rim: 0.,
        rim_width: px(1.),
        rim_base: 0.,
        dark_edge: 0.,
        edge_shade: 0.,
        light_spill: 0.,
        inner_glow: 0.,
        inner_shadow: 0.,
        shadow: 0.,
        shadow_radius: px(1.),
        shadow_offset: px(0.),
        shadow_tint: 0.,
        edge_clarity: 0.,
        tint: None,
        tint_follow: 0.,
        color_shift: [0.; 3],
        brightness: 0.,
        light_angle: 0.,
        glow: None,
        corner_smoothing: 0.,
        scheme: None,
    };

    const REGULAR: Self = Self {
        refraction: px(17.),
        depth: px(13.),
        outer_refraction: px(3.),
        outer_depth: px(4.),
        dispersion: 0.1,
        blur: px(3.1),
        light_range: GlassRange::new(0.62, 1.),
        dark_range: GlassRange::new(0.06, 0.52),
        saturation: 1.45,
        rim: 0.75,
        rim_width: px(0.8),
        rim_base: 0.34,
        dark_edge: 0.22,
        edge_shade: 0.05,
        light_spill: 0.18,
        inner_glow: 0.16,
        inner_shadow: 0.05,
        shadow: 0.16,
        shadow_radius: px(16.),
        shadow_offset: px(6.),
        shadow_tint: 0.35,
        edge_clarity: 0.55,
        tint_follow: 1.,
        corner_smoothing: 1.,
        ..Self::PLAIN
    };

    /// Frosted glass that only blurs, like CSS `backdrop-filter: blur()`. Lay a translucent
    /// background over it to color it.
    pub const fn blur(radius: Pixels) -> Self {
        Self {
            blur: radius,
            ..Self::PLAIN
        }
    }

    /// Liquid glass for buttons and bars.
    pub const fn regular() -> Self {
        Self::REGULAR
    }

    /// Liquid glass that stays transparent, for controls over pictures and video.
    pub const fn clear() -> Self {
        Self {
            refraction: px(24.),
            depth: px(18.),
            outer_refraction: px(4.),
            dispersion: 0.2,
            blur: px(1.),
            light_range: GlassRange::new(0.10, 1.),
            dark_range: GlassRange::new(0.04, 0.92),
            saturation: 1.25,
            rim: 0.85,
            inner_glow: 0.12,
            inner_shadow: 0.07,
            ..Self::REGULAR
        }
    }

    /// Liquid glass for large surfaces that hold text: sidebars, cards, menus and dialogs.
    pub const fn thick() -> Self {
        Self {
            refraction: px(34.),
            depth: px(26.),
            outer_refraction: px(4.),
            outer_depth: px(5.),
            blur: px(7.),
            light_range: GlassRange::new(0.68, 1.),
            dark_range: GlassRange::new(0.09, 0.44),
            saturation: 1.6,
            shadow: 0.26,
            shadow_radius: px(34.),
            shadow_offset: px(14.),
            light_spill: 0.26,
            inner_glow: 0.10,
            ..Self::REGULAR
        }
    }

    /// A clear drop that bends without blurring, for thumbs of sliders and switches.
    pub const fn lens() -> Self {
        Self {
            refraction: px(20.),
            depth: px(9.4),
            outer_refraction: px(6.),
            outer_depth: px(1.6),
            dispersion: 0.17,
            blur: px(0.),
            light_range: GlassRange::new(0.15, 1.),
            dark_range: GlassRange::new(0.06, 1.),
            saturation: 1.06,
            rim: 1.,
            rim_width: px(0.75),
            rim_base: 0.06,
            dark_edge: 0.9,
            light_spill: 0.,
            inner_glow: 0.20,
            inner_shadow: 0.09,
            shadow: 0.17,
            shadow_radius: px(9.),
            shadow_offset: px(5.),
            shadow_tint: 0.95,
            ..Self::REGULAR
        }
    }

    /// Lays `color` over the glass, as strong as its alpha.
    pub fn tint(mut self, color: impl Into<Hsla>) -> Self {
        self.tint = Some(color.into());
        self
    }

    /// Sets the blur radius of the picture behind the glass.
    pub fn blur_radius(mut self, radius: Pixels) -> Self {
        self.blur = radius;
        self
    }

    /// Sets how far the curved edge moves the picture and how wide that edge is.
    pub fn refract(mut self, amount: Pixels, depth: Pixels) -> Self {
        self.refraction = amount;
        self.depth = depth;
        self
    }

    /// Sets how much the edge splits colors.
    pub fn dispersion(mut self, dispersion: f32) -> Self {
        self.dispersion = dispersion;
        self
    }

    /// Sets the color strength of the picture behind the glass.
    pub fn saturation(mut self, saturation: f32) -> Self {
        self.saturation = saturation;
        self
    }

    /// Lightens the whole glass by `brightness`, from 0 to 1.
    pub fn brightness(mut self, brightness: f32) -> Self {
        self.brightness = brightness;
        self
    }

    /// Lights the glass up around a press.
    pub fn glow(mut self, glow: GlassGlow) -> Self {
        self.glow = Some(glow);
        self
    }

    /// Paints no shadow under the glass.
    pub fn without_shadow(mut self) -> Self {
        self.shadow = 0.;
        self
    }

    /// Uses light or dark glass regardless of the window's appearance.
    pub fn scheme(mut self, scheme: GlassScheme) -> Self {
        self.scheme = Some(scheme);
        self
    }

    /// The material `t` of the way from this one to `other`, for animating between materials.
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        // Destructured so that a new property has to be interpolated too.
        let Self {
            refraction,
            depth,
            outer_refraction,
            outer_depth,
            dispersion,
            blur,
            magnify,
            light_range,
            dark_range,
            saturation,
            rim,
            rim_width,
            rim_base,
            dark_edge,
            edge_shade,
            light_spill,
            inner_glow,
            inner_shadow,
            shadow,
            shadow_radius,
            shadow_offset,
            shadow_tint,
            edge_clarity,
            tint,
            tint_follow,
            color_shift,
            brightness,
            light_angle,
            glow,
            corner_smoothing,
            scheme,
        } = *self;
        let length = |from: Pixels, to: Pixels| px(lerp(from.0, to.0, t));
        let nearest = if t < 0.5 { self } else { other };
        Self {
            refraction: length(refraction, other.refraction),
            depth: length(depth, other.depth),
            outer_refraction: length(outer_refraction, other.outer_refraction),
            outer_depth: length(outer_depth, other.outer_depth),
            dispersion: lerp(dispersion, other.dispersion, t),
            blur: length(blur, other.blur),
            magnify: lerp(magnify, other.magnify, t),
            light_range: light_range.lerp(other.light_range, t),
            dark_range: dark_range.lerp(other.dark_range, t),
            saturation: lerp(saturation, other.saturation, t),
            rim: lerp(rim, other.rim, t),
            rim_width: length(rim_width, other.rim_width),
            rim_base: lerp(rim_base, other.rim_base, t),
            dark_edge: lerp(dark_edge, other.dark_edge, t),
            edge_shade: lerp(edge_shade, other.edge_shade, t),
            light_spill: lerp(light_spill, other.light_spill, t),
            inner_glow: lerp(inner_glow, other.inner_glow, t),
            inner_shadow: lerp(inner_shadow, other.inner_shadow, t),
            shadow: lerp(shadow, other.shadow, t),
            shadow_radius: length(shadow_radius, other.shadow_radius),
            shadow_offset: length(shadow_offset, other.shadow_offset),
            shadow_tint: lerp(shadow_tint, other.shadow_tint, t),
            edge_clarity: lerp(edge_clarity, other.edge_clarity, t),
            tint: match (tint, other.tint) {
                (None, None) => None,
                (Some(tint), None) => Some(tint.opacity(1. - t)),
                (None, Some(tint)) => Some(tint.opacity(t)),
                (Some(from), Some(to)) => Some(lerp_color(from, to, t)),
            },
            tint_follow: lerp(tint_follow, other.tint_follow, t),
            color_shift: std::array::from_fn(|channel| {
                lerp(color_shift[channel], other.color_shift[channel], t)
            }),
            brightness: lerp(brightness, other.brightness, t),
            light_angle: lerp(light_angle, other.light_angle, t),
            glow: match (glow, other.glow) {
                (None, None) => None,
                (Some(glow), None) => Some(GlassGlow {
                    strength: glow.strength * (1. - t),
                    ..glow
                }),
                (None, Some(glow)) => Some(GlassGlow {
                    strength: glow.strength * t,
                    ..glow
                }),
                (Some(from), Some(to)) => Some(GlassGlow {
                    position: point(
                        length(from.position.x, to.position.x),
                        length(from.position.y, to.position.y),
                    ),
                    radius: length(from.radius, to.radius),
                    strength: lerp(from.strength, to.strength, t),
                }),
            },
            corner_smoothing: lerp(corner_smoothing, other.corner_smoothing, t),
            scheme: if scheme == other.scheme {
                scheme
            } else {
                nearest.scheme
            },
        }
    }

    /// How far beyond its shape the glass draws, in logical pixels.
    pub(crate) fn overdraw(&self) -> Pixels {
        // One pixel is for the antialiased edge.
        if self.shadow > 0. {
            self.shadow_radius.max(px(0.)) * 2. + self.shadow_offset.abs() + px(3.)
        } else {
            px(1.)
        }
    }

    /// Resolves the material for one shape, which is in device pixels.
    pub(crate) fn resolve(
        &self,
        shape: Bounds<ScaledPixels>,
        corner_radii: Corners<ScaledPixels>,
        scale: f32,
        opacity: f32,
        appearance: WindowAppearance,
    ) -> GlassParams {
        let half_size = [shape.size.width.0 * 0.5, shape.size.height.0 * 0.5];
        let half_min = half_size[0].min(half_size[1]);
        let (radii, power) = smooth_corners(corner_radii, half_size, self.corner_smoothing);
        let scheme = self.scheme.unwrap_or_else(|| appearance.into());
        let (range, darkness) = match scheme {
            GlassScheme::Light => (self.light_range, 0.),
            GlassScheme::Dark => (self.dark_range, 1.),
        };
        let length = |length: Pixels| length.0.max(0.) * scale;
        // The curved edge is never wider than the shape itself.
        let fit = (half_min * 0.98 / length(self.depth).max(0.1)).min(1.);
        let tint = self.tint.map_or([0.; 4], |tint| {
            let tint = tint.to_rgb();
            [tint.r, tint.g, tint.b, tint.a]
        });
        let glow = self.glow.unwrap_or(GlassGlow {
            position: Point::default(),
            radius: px(1.),
            strength: 0.,
        });
        let (sin, cos) = self.light_angle.sin_cos();
        GlassParams {
            center: [
                shape.origin.x.0 + half_size[0],
                shape.origin.y.0 + half_size[1],
            ],
            half_size,
            radii,
            tint,
            color_shift: self.color_shift,
            edge_blur: 1. - self.edge_clarity.clamp(0., 1.),
            power,
            scale,
            darkness,
            tint_follow: self.tint_follow,
            inner_amount: length(self.refraction) * fit.max(0.35),
            inner_height: length(self.depth) * fit,
            outer_amount: length(self.outer_refraction) * fit,
            outer_height: length(self.outer_depth) * fit,
            dispersion: self.dispersion,
            blur: kernel_radius(length(self.blur)),
            magnify: self.magnify.max(0.05),
            opacity: opacity.clamp(0., 1.),
            range_low: range.low.min(range.high),
            range_high: range.high,
            saturation: self.saturation.max(0.),
            brightness: self.brightness.clamp(0., 1.),
            rim: (self.rim * lerp(1., 0.72, darkness)).clamp(0., 1.),
            rim_width: self.rim_width.0.max(0.) * scale.max(1.),
            rim_base: self.rim_base,
            dark_edge: self.dark_edge.clamp(0., 0.9),
            light_spill: self.light_spill.clamp(0., 1.),
            inner_glow: self.inner_glow * lerp(1., 0.6, darkness),
            inner_shadow: self.inner_shadow,
            edge_shade: self.edge_shade * (1. - darkness),
            shadow: self.shadow.clamp(0., 1.),
            shadow_radius: length(self.shadow_radius).max(0.01),
            shadow_offset: self.shadow_offset.0 * scale,
            shadow_tint: self.shadow_tint,
            glow: glow.strength.clamp(0., 1.),
            glow_radius: length(glow.radius).max(1.),
            glow_position: [glow.position.x.0 * scale, glow.position.y.0 * scale],
            light: [sin, -cos],
        }
    }
}

/// Glass as the shaders read it. Lengths and positions are in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
#[allow(missing_docs)]
pub struct GlassParams {
    pub center: [f32; 2],
    pub half_size: [f32; 2],
    /// Top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    /// Red, green, blue and alpha, not premultiplied.
    pub tint: [f32; 4],
    pub color_shift: [f32; 3],
    /// The blur radius at the edge, relative to `blur`.
    pub edge_blur: f32,
    /// The exponent of the corners' curve: 2 is a circle.
    pub power: f32,
    pub scale: f32,
    pub darkness: f32,
    pub tint_follow: f32,
    pub inner_amount: f32,
    pub inner_height: f32,
    pub outer_amount: f32,
    pub outer_height: f32,
    pub dispersion: f32,
    /// See [`kernel_radius`].
    pub blur: f32,
    pub magnify: f32,
    pub opacity: f32,
    pub range_low: f32,
    pub range_high: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub rim: f32,
    pub rim_width: f32,
    pub rim_base: f32,
    pub dark_edge: f32,
    pub light_spill: f32,
    pub inner_glow: f32,
    pub inner_shadow: f32,
    pub edge_shade: f32,
    pub shadow: f32,
    pub shadow_radius: f32,
    pub shadow_offset: f32,
    pub shadow_tint: f32,
    pub glow: f32,
    pub glow_radius: f32,
    pub glow_position: [f32; 2],
    /// The direction the light comes from.
    pub light: [f32; 2],
}

impl GlassParams {
    /// How far beyond its shape the glass shows what is there, in device pixels.
    pub(crate) fn sight(&self) -> f32 {
        let spill = if self.light_spill > 0. {
            self.inner_height * 0.8 + 6. * self.scale
        } else {
            0.
        };
        let shrink = (1. / self.magnify - 1.).max(0.) * self.half_size[0].max(self.half_size[1]);
        self.outer_amount * (1. + self.dispersion.abs()) + self.blur * 2. + spill + shrink
    }

    /// How many levels of the blurred picture the shaders read for this glass.
    fn blur_levels(&self) -> u32 {
        let half_min = self.half_size[0].min(self.half_size[1]);
        let mut radius = self.blur;
        if self.light_spill > 0. {
            radius = radius.max(14. * self.scale);
        }
        if self.shadow > 0. && self.shadow_tint > 0. {
            radius = radius.max((half_min * 1.6).max(10. * self.scale));
        }
        if self.dark_edge > 0. {
            radius = radius.max((half_min * 0.85).max(6. * self.scale));
        }
        ((1. + radius * 0.75).log2().ceil() as u32).min(GLASS_BLUR_LEVELS)
    }

    /// How far beyond its shape the picture behind the glass has to be captured, which adds the
    /// size of the largest blur kernel to [`Self::sight`].
    fn capture_reach(&self) -> f32 {
        self.sight() + 4. * (1 << self.blur_levels()) as f32 + 2.
    }
}

/// The shaders read level `log2(1 + 0.75 * radius)` of the blurred picture. Returns the radius
/// that blurs with the standard deviation `deviation`.
///
/// Level `n` comes from `n` binomial filters, each with a variance of 5/4 of its source pixels, and
/// is read through a cubic B-spline with a variance of 1/3 of its own pixels, which adds up to
/// `3/4 * 4^n - 5/12`. Below level 1, the sharp picture is mixed with level 1 instead.
fn kernel_radius(deviation: f32) -> f32 {
    const LEVEL_1_VARIANCE: f32 = 31. / 12.;
    let variance = deviation * deviation;
    let level = if variance < LEVEL_1_VARIANCE {
        variance / LEVEL_1_VARIANCE
    } else {
        ((variance + 5. / 12.) * 4. / 3.).log2() * 0.5
    };
    (level.min(GLASS_BLUR_LEVELS as f32).exp2() - 1.) / 0.75
}

/// One glass as every renderer uploads it. It matches `Glass` in `glass.wgsl` and `glass.hlsl`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
#[allow(missing_docs)]
pub struct GlassInstance {
    /// Left, top, right and bottom edge of what the glass draws, shadow included.
    pub bounds: [f32; 4],
    /// Left, top, right and bottom edge of the content mask.
    pub clip: [f32; 4],
    pub params: GlassParams,
    pub viewport_size: [f32; 2],
    /// The viewport padded to a multiple of [`GLASS_CAPTURE_ALIGNMENT`], which is the size of
    /// blur level 0.
    pub padded_size: [f32; 2],
    pub _pad: [f32; 2],
}

// Uniform buffer offsets are aligned to 256 bytes at most, so instances can be packed.
const _: () = assert!(std::mem::size_of::<GlassInstance>() == 256);

impl GlassInstance {
    /// Prepares `glass` for drawing into a viewport of `viewport_size`.
    pub fn new(glass: &PaintGlass, viewport_size: Size<DevicePixels>) -> Self {
        let edges = |bounds: &Bounds<ScaledPixels>| {
            [
                bounds.left().0,
                bounds.top().0,
                bounds.right().0,
                bounds.bottom().0,
            ]
        };
        let padded = glass_padded_size(viewport_size);
        Self {
            bounds: edges(&glass.bounds),
            clip: edges(&glass.content_mask.bounds),
            params: *glass.params,
            viewport_size: [viewport_size.width.0 as f32, viewport_size.height.0 as f32],
            padded_size: padded.map(|length| length as f32),
            _pad: [0.; 2],
        }
    }

    /// The instance as the shaders read it.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: The instance is made of `f32`s without padding between them, so all of its
        // bytes are initialized, and they are borrowed as long as `self` is.
        unsafe {
            std::slice::from_raw_parts(std::ptr::from_ref(self).cast(), std::mem::size_of::<Self>())
        }
    }
}

/// Width and height of the viewport, padded so that every blur level halves evenly.
pub fn glass_padded_size(viewport_size: Size<DevicePixels>) -> [u32; 2] {
    [viewport_size.width, viewport_size.height]
        .map(|length| (length.0.max(1) as u32).next_multiple_of(GLASS_CAPTURE_ALIGNMENT))
}

/// A part of the window that has to be captured and blurred before glass is drawn over it, in
/// device pixels. The edges are multiples of [`GLASS_CAPTURE_ALIGNMENT`], so `right` and `bottom`
/// can be outside the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct GlassCaptureArea {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl GlassCaptureArea {
    fn intersects(&self, other: &Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    fn union(&self, other: &Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// What has to be captured of the window before drawing glass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlassCapture {
    /// The parts of the window that can be seen through the glass, without overlaps, so that
    /// nothing is blurred twice.
    pub areas: SmallVec<[GlassCaptureArea; 4]>,
    /// How many levels of blur to draw, starting with the sharpest.
    pub levels: u32,
}

/// What has to be captured of the window before drawing `glasses`.
pub fn glass_capture(glasses: &[PaintGlass], viewport_size: Size<DevicePixels>) -> GlassCapture {
    let [width, height] = glass_padded_size(viewport_size);
    let mut areas = SmallVec::<[GlassCaptureArea; 4]>::new();
    for glass in glasses {
        let reach = glass.params.capture_reach();
        let drawn = glass.bounds.intersect(&glass.content_mask.bounds);
        let low = |edge: ScaledPixels| {
            (edge.0 - reach).max(0.) as u32 / GLASS_CAPTURE_ALIGNMENT * GLASS_CAPTURE_ALIGNMENT
        };
        let high = |edge: ScaledPixels, limit: u32| {
            ((edge.0 + reach).clamp(0., limit as f32).ceil() as u32)
                .next_multiple_of(GLASS_CAPTURE_ALIGNMENT)
        };
        let mut area = GlassCaptureArea {
            left: low(drawn.left()),
            top: low(drawn.top()),
            right: high(drawn.right(), width),
            bottom: high(drawn.bottom(), height),
        };
        if area.left >= area.right || area.top >= area.bottom {
            continue;
        }
        while let Some(index) = areas.iter().position(|other| other.intersects(&area)) {
            area = area.union(&areas.swap_remove(index));
        }
        areas.push(area);
    }
    let levels = glasses
        .iter()
        .map(|glass| glass.params.blur_levels())
        .max()
        .unwrap_or(0);
    GlassCapture { areas, levels }
}

/// Radii and exponent of corners that ease into the sides. `smoothing` goes from GPUI's circular
/// corners at 0 to continuous ones at 1.
fn smooth_corners(
    corner_radii: Corners<ScaledPixels>,
    half_size: [f32; 2],
    smoothing: f32,
) -> ([f32; 4], f32) {
    let radii = [
        corner_radii.top_left.0,
        corner_radii.top_right.0,
        corner_radii.bottom_right.0,
        corner_radii.bottom_left.0,
    ];
    let half_min = half_size[0].min(half_size[1]);
    let half_max = half_size[0].max(half_size[1]);
    let largest = radii.into_iter().fold(0., f32::max);
    let smoothing = smoothing.clamp(0., 1.);
    if smoothing == 0. || largest <= 0. || half_min <= 0. {
        return (radii, 2.);
    }
    if largest >= half_min - 0.5 {
        // A capsule. The closer it is to a circle, the less there is to ease into.
        let amount = (half_max / half_min - 1.).clamp(0., 0.3) / 0.3 * smoothing;
        let ease = |radius: f32| {
            if radius >= half_min - 0.5 {
                lerp(radius, half_min * 1.16, amount)
            } else {
                radius
            }
        };
        (radii.map(ease), lerp(2., 2.18, amount))
    } else {
        // Continuous corners are longer. Ease only as far as there is room for that.
        let room = (half_min - largest) / (largest * 0.35).max(0.01);
        let amount = room.clamp(0., 1.) * smoothing;
        (
            radii.map(|radius| lerp(radius, radius * 1.35, amount)),
            lerp(2., 2.83, amount),
        )
    }
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Mixes in RGB, so that hues between the two don't show up.
fn lerp_color(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (from, to) = (from.to_rgb(), to.to_rgb());
    crate::Rgba {
        r: lerp(from.r, to.r, t),
        g: lerp(from.g, to.g, t),
        b: lerp(from.b, to.b, t),
        a: lerp(from.a, to.a, t),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContentMask, size};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds::new(
            point(ScaledPixels(x), ScaledPixels(y)),
            size(ScaledPixels(width), ScaledPixels(height)),
        )
    }

    fn paint(glass: Glass, shape: Bounds<ScaledPixels>) -> PaintGlass {
        PaintGlass {
            order: 0,
            bounds: shape,
            content_mask: ContentMask {
                bounds: bounds(0., 0., 1000., 1000.),
            },
            params: Box::new(glass.resolve(
                shape,
                Corners::default(),
                1.,
                1.,
                WindowAppearance::Light,
            )),
        }
    }

    fn viewport() -> Size<DevicePixels> {
        size(DevicePixels(1000), DevicePixels(1000))
    }

    #[test]
    fn capture_areas_are_aligned_and_cover_the_glass() {
        let GlassCapture { areas, levels } = glass_capture(
            &[paint(Glass::regular(), bounds(300., 400., 100., 40.))],
            viewport(),
        );
        assert!((1..=GLASS_BLUR_LEVELS).contains(&levels));
        let [area] = areas.as_slice() else {
            panic!("expected one area, got {areas:?}");
        };
        for edge in [area.left, area.top, area.right, area.bottom] {
            assert_eq!(edge % GLASS_CAPTURE_ALIGNMENT, 0);
        }
        assert!(area.left < 300 && area.right > 400);
        assert!(area.top < 400 && area.bottom > 440);
    }

    #[test]
    fn capture_areas_stay_in_the_padded_viewport_and_do_not_overlap() {
        let blur = Glass::blur(px(4.));
        let GlassCapture { areas, .. } = glass_capture(
            &[
                paint(blur, bounds(0., 0., 50., 50.)),
                paint(blur, bounds(40., 40., 50., 50.)),
                paint(blur, bounds(950., 950., 50., 50.)),
                paint(blur, bounds(2000., 2000., 50., 50.)),
            ],
            viewport(),
        );
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!(!areas[0].intersects(&areas[1]));
        assert!(areas.iter().all(|area| area.right <= 1024));
    }

    #[test]
    fn sharp_glass_needs_no_blur() {
        let glass = paint(Glass::blur(px(0.)), bounds(0., 0., 50., 50.));
        assert_eq!(glass_capture(&[glass], viewport()).levels, 0);
    }

    #[test]
    fn blur_reaches_whole_levels_at_their_deviation() {
        for level in 1..=GLASS_BLUR_LEVELS {
            let deviation = (0.75 * 4f32.powi(level as i32) - 5. / 12.).sqrt();
            let read = (1. + 0.75 * kernel_radius(deviation)).log2();
            assert!((read - level as f32).abs() < 1e-3, "{level}: {read}");
        }
        assert_eq!(kernel_radius(0.), 0.);
        assert_eq!(kernel_radius(1000.), kernel_radius(2000.));
    }

    #[test]
    fn unsmoothed_corners_match_quads() {
        let radii = Corners::all(ScaledPixels(12.));
        let (smoothed, power) = smooth_corners(radii, [100., 50.], 0.);
        assert_eq!((smoothed, power), ([12.; 4], 2.));
        let (smoothed, power) = smooth_corners(radii, [100., 50.], 1.);
        assert!(smoothed[0] > 12. && power > 2.);
    }

    #[test]
    fn circles_stay_circles() {
        let radii = Corners::all(ScaledPixels(20.));
        assert_eq!(smooth_corners(radii, [20., 20.], 1.), ([20.; 4], 2.));
    }

    #[test]
    fn lerp_reaches_both_ends() {
        let (from, to) = (Glass::blur(px(8.)), Glass::thick());
        assert_eq!(from.lerp(&to, 0.), from);
        assert_eq!(from.lerp(&to, 1.), to);
    }
}
