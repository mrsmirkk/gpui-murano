use super::{DrawOrder, PrimitiveKind, bounds_tree::BoundsTree, bounds_tree::Key};
use crate::{Bounds, ScaledPixels};

/// Assigns draw orders, so that what overlaps is drawn in the order it was painted.
///
/// Drawing glass starts with copying and blurring what is beneath it, once for each draw order that
/// glass has. So glass beside other glass shares its order: the shapes don't overlap, though the
/// shadow of one can reach the other and what is painted on it. Such glass neither shows nor
/// darkens its neighbor, which is as if all of them were painted first and then what is on them.
#[derive(Default)]
pub(super) struct DrawOrders {
    /// Everything but glass and what is painted on it.
    others: BoundsTree,
    glasses: Vec<GlassLayer>,
    /// Trees of former frames, to reuse their memory.
    spare_trees: Vec<BoundsTree>,
}

struct GlassLayer {
    /// The visible part of the glass, without its shadow.
    shape: Bounds<ScaledPixels>,
    /// What the glass draws into or shows, which includes the shape.
    reach: Bounds<ScaledPixels>,
    key: Key,
    /// The topmost glass that this one is painted on.
    host: Option<usize>,
    /// What is painted within the shape, but not on other glass that lies on this one.
    contents: BoundsTree,
}

impl DrawOrders {
    pub(super) fn clear(&mut self) {
        self.others.clear();
        for glass in self.glasses.drain(..) {
            let mut contents = glass.contents;
            contents.clear();
            self.spare_trees.push(contents);
        }
    }

    /// Returns the order of a primitive other than glass, or of several that are drawn as one.
    /// It can only share the order of primitives beneath it that are at most of `max_shared_kind`.
    pub(super) fn insert(
        &mut self,
        bounds: Bounds<ScaledPixels>,
        kind: PrimitiveKind,
        max_shared_kind: PrimitiveKind,
    ) -> DrawOrder {
        let mut beneath = Key::MIN;
        let mut host = None;
        for (index, glass) in self.glasses.iter_mut().enumerate() {
            if !glass.reach.intersects(&bounds) {
                continue;
            }
            beneath = beneath.max(glass.key);
            if glass.shape.intersects(&bounds) {
                beneath = beneath.max(glass.contents.max_key(&bounds));
                if covers(&glass.shape, &bounds) {
                    host = host.max(Some((glass.key, index)));
                }
            }
        }
        match host {
            None => self
                .others
                .insert_above(beneath, bounds, kind, max_shared_kind),
            Some((_, index)) => {
                let beneath = beneath.max(self.others.max_key(&bounds));
                self.glasses[index]
                    .contents
                    .insert_above(beneath, bounds, kind, max_shared_kind)
            }
        }
    }

    /// Returns the order of glass. `shape` is where it covers what is beneath it, and `reach` also
    /// includes its shadow and what it shows from around the shape.
    pub(super) fn insert_glass(
        &mut self,
        shape: Bounds<ScaledPixels>,
        reach: Bounds<ScaledPixels>,
    ) -> DrawOrder {
        let mut beneath = self.others.max_key(&reach);
        let mut host = None;
        for (index, glass) in self.glasses.iter_mut().enumerate() {
            if !glass.shape.intersects(&shape) {
                continue;
            }
            beneath = beneath.max(glass.key).max(glass.contents.max_key(&reach));
            if covers(&glass.shape, &shape) {
                host = host.max(Some((glass.key, index)));
            }
        }
        let host = host.map(|(_, index)| index);
        let mut order = beneath.order_above(PrimitiveKind::Glass.max_shared_kind());
        // Glass can lie on more than its neighbors do, but isn't drawn before them.
        for glass in &self.glasses {
            if glass.host == host && glass.reach.intersects(&reach) {
                order = order.max(glass.key.ordering());
            }
        }
        self.glasses.push(GlassLayer {
            shape,
            reach,
            key: Key::new(order, PrimitiveKind::Glass),
            host,
            contents: self.spare_trees.pop().unwrap_or_default(),
        });
        order
    }
}

/// Unlike [`Bounds::is_contained_within`], bounds cover others that share an edge with them.
fn covers(outer: &Bounds<ScaledPixels>, inner: &Bounds<ScaledPixels>) -> bool {
    outer.left() <= inner.left()
        && outer.top() <= inner.top()
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{point, size};
    use rand::{Rng, SeedableRng};

    struct Painted {
        kind: PrimitiveKind,
        /// The shape of glass, and the bounds of everything else.
        shape: Bounds<ScaledPixels>,
        reach: Bounds<ScaledPixels>,
        order: DrawOrder,
    }

    fn random_bounds(rng: &mut impl Rng, largest: f32) -> Bounds<ScaledPixels> {
        let mut length =
            |range: std::ops::Range<f32>| ScaledPixels(rng.random_range(range).round());
        Bounds {
            origin: point(length(0.0..200.), length(0.0..200.)),
            size: size(length(1.0..largest), length(1.0..largest)),
        }
    }

    #[test]
    fn what_overlaps_is_drawn_in_paint_order() {
        const KINDS: [PrimitiveKind; 4] = [
            PrimitiveKind::Shadow,
            PrimitiveKind::Quad,
            PrimitiveKind::MonochromeSprite,
            PrimitiveKind::NativeView,
        ];
        let mut orders = DrawOrders::default();
        let mut neighbors = 0;
        for seed in 0..500 {
            let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
            orders.clear();
            let mut painted = Vec::<Painted>::new();
            for _ in 0..60 {
                let above = if rng.random_bool(0.3) {
                    let shape = random_bounds(&mut rng, 80.);
                    let reach = shape.dilate(ScaledPixels(rng.random_range(0.0..30.)));
                    Painted {
                        kind: PrimitiveKind::Glass,
                        shape,
                        reach,
                        order: orders.insert_glass(shape, reach),
                    }
                } else {
                    let bounds = random_bounds(&mut rng, 40.);
                    let kind = KINDS[rng.random_range(0..KINDS.len())];
                    Painted {
                        kind,
                        shape: bounds,
                        reach: bounds,
                        order: orders.insert(bounds, kind, kind.max_shared_kind()),
                    }
                };
                for beneath in &painted {
                    if !beneath.reach.intersects(&above.reach) {
                        continue;
                    }
                    let is_glass = above.kind == PrimitiveKind::Glass;
                    // What may be drawn as if it was painted later: glass beside this glass, and
                    // what lies on that.
                    let is_beside = is_glass
                        && !beneath.shape.intersects(&above.shape)
                        && (beneath.kind == PrimitiveKind::Glass
                            || painted.iter().any(|host| {
                                host.kind == PrimitiveKind::Glass
                                    && covers(&host.shape, &beneath.shape)
                                    && !host.shape.intersects(&above.shape)
                            }));
                    if is_beside {
                        neighbors += 1;
                        continue;
                    }
                    let shares = beneath.kind <= above.kind.max_shared_kind();
                    assert!(
                        beneath.order < above.order || shares && beneath.order == above.order,
                        "seed {seed}: {:?} {:?} of order {} is beneath {:?} {:?} of order {}",
                        beneath.kind,
                        beneath.shape,
                        beneath.order,
                        above.kind,
                        above.shape,
                        above.order,
                    );
                }
                painted.push(above);
            }
        }
        assert!(neighbors > 1000, "only {neighbors} neighbors");
    }
}
