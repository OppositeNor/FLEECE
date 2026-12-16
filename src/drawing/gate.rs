//! Gate symbol geometry shared by the editor and export renderers.
//!
//! Both renderers describe a gate by its [`GateShape`], output inversion and body
//! size. Only proportions that intentionally differ between the editor and
//! static exports, such as the AND front arc, are passed in by the caller.

use super::{Cmd, Color, PathData, Scene};
use crate::model::{GateShape, Kind, Point};

/// Radius of input and output inversion bubbles, in world units.
pub(crate) const BUBBLE_RADIUS: f32 = 6.0;
/// Horizontal gap between the XOR back curve and the body's back curve.
const XOR_BACK_GAP: f32 = 7.0;
/// Depth of the concave OR/XOR back curve at mid-height.
const BACK_CURVE_DEPTH: f32 = 28.0;

/// How the AND front arc is proportioned. Export symbols use a circular front
/// sized by the body height; editor symbols keep the arc at half the body width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AndFront {
    /// Arc radius is half the body height.
    HalfHeight,
    /// Arc starts at half the body width.
    HalfWidth,
}

/// A gate symbol of a given size, in coordinates local to the node's top-left corner.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GateSymbol {
    shape: GateShape,
    inverted: bool,
    size: Point,
    and_front: AndFront,
}

impl GateSymbol {
    /// Describe a gate kind's symbol, or `None` for non-gate kinds.
    pub(crate) fn new(kind: Kind, size: Point, and_front: AndFront) -> Option<Self> {
        let gate = kind.gate_symbol()?;
        Some(Self {
            shape: gate.shape,
            inverted: gate.inverted,
            size,
            and_front,
        })
    }

    /// Closed body outline; an inverted gate leaves room for its output bubble.
    fn body(&self) -> PathData {
        let h = self.size.y;
        let w = self.size.x
            - if self.inverted {
                2.0 * BUBBLE_RADIUS
            } else {
                0.0
            };
        let p = Point::new;
        match self.shape {
            GateShape::And => {
                // Start of the front arc and its horizontal Bézier control.
                let (flat, control) = match self.and_front {
                    AndFront::HalfHeight => (w - h / 2.0, w - h * 0.224),
                    AndFront::HalfWidth => (w * 0.5, w * 0.776),
                };
                PathData(vec![
                    Cmd::Move(p(0.0, 0.0)),
                    Cmd::Line(p(flat, 0.0)),
                    Cmd::Cubic(p(control, 0.0), p(w, h * 0.224), p(w, h / 2.0)),
                    Cmd::Cubic(p(w, h * 0.776), p(control, h), p(flat, h)),
                    Cmd::Line(p(0.0, h)),
                    Cmd::Close,
                ])
            }
            GateShape::Or | GateShape::Xor => PathData(vec![
                Cmd::Move(p(0.0, 0.0)),
                Cmd::Cubic(p(w * 0.45, 0.0), p(w * 0.8, h * 0.08), p(w, h / 2.0)),
                Cmd::Cubic(p(w * 0.8, h * 0.92), p(w * 0.45, h), p(0.0, h)),
                Cmd::Quad(p(BACK_CURVE_DEPTH, h / 2.0), p(0.0, 0.0)),
                Cmd::Close,
            ]),
            GateShape::Buffer => PathData(vec![
                Cmd::Move(p(0.0, 0.0)),
                Cmd::Line(p(w, h / 2.0)),
                Cmd::Line(p(0.0, h)),
                Cmd::Close,
            ]),
        }
    }

    /// Draw the body, XOR back curve and output bubble with the node at `origin`.
    pub(crate) fn draw(&self, scene: &mut Scene, origin: Point, fill: Color, stroke: (Color, f32)) {
        let size = self.size;
        let p = |x: f32, y: f32| Point::new(origin.x + x, origin.y + y);
        scene.path(self.body().translated(origin), Some(fill), Some(stroke));
        if self.shape == GateShape::Xor {
            scene.path(
                PathData(vec![
                    Cmd::Move(p(-XOR_BACK_GAP, 0.0)),
                    Cmd::Quad(
                        p(BACK_CURVE_DEPTH - XOR_BACK_GAP, size.y / 2.0),
                        p(-XOR_BACK_GAP, size.y),
                    ),
                ]),
                None,
                Some(stroke),
            );
        }
        if self.inverted {
            scene.path(
                PathData::circle(p(size.x - BUBBLE_RADIUS, size.y / 2.0), BUBBLE_RADIUS),
                Some(fill),
                Some(stroke),
            );
        }
    }

    /// Horizontal offset from the body's left edge where an input lead at local
    /// height `y` meets the outline: the back curve for OR/XOR, zero otherwise.
    pub(crate) fn input_edge(&self, y: f32) -> f32 {
        if self.shape.curved_back() {
            // A quadratic with control depth d peaks at d/2; 4·(d/2)·t(1-t) traces it.
            let t = y / self.size.y;
            2.0 * BACK_CURVE_DEPTH * t * (1.0 - t)
        } else {
            0.0
        }
    }

    /// Extra clearance an input bubble keeps from the outline, so XOR bubbles
    /// sit outside the additional back curve.
    pub(crate) fn input_bubble_clearance(&self) -> f32 {
        if self.shape == GateShape::Xor {
            XOR_BACK_GAP
        } else {
            0.0
        }
    }
}
