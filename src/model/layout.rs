//! Block size and pin placement shared by interactive and export geometry.
//!
//! Each kind names a [`BodyLayout`] in its catalog entry. The editor and static
//! exports apply the same layout rules with their own [`LayoutMetrics`], so
//! their proportions stay independent while a new kind needs no geometry code
//! when an existing layout fits.

use super::{BodyLayout, GRID, Node, Point};

/// Proportions for one geometry flavor (interactive editor or static export).
pub(crate) struct LayoutMetrics {
    /// Distance from the body edge to each pin.
    pub lead: f32,
    /// Body size of terminals and constant sources.
    pub terminal: Point,
    /// Body size of a gate.
    pub gate: fn(&Node) -> Point,
    /// Width of a multiport block, at least its minimum and wide enough for pin names.
    pub block_width: fn(&Node) -> f32,
    /// Vertical pitch per pin row of a multiport block.
    pub block_row: f32,
    /// Minimum multiport block height.
    pub block_min_height: f32,
    /// Register body width.
    pub register_width: f32,
    /// Register height excluding its per-bit rows.
    pub register_base_height: f32,
    /// Vertical pitch per register bit.
    pub register_row: f32,
    /// Offset of the first D/Q pin from the register top.
    pub register_first_data: f32,
    /// Offsets of the CLK and RST pins above the register bottom.
    pub register_controls: (f32, f32),
    /// Grid that evenly distributed pins snap to, if any.
    pub pin_snap: Option<f32>,
}

/// Interactive proportions: grid-aligned pins on grid-sized bodies.
pub(crate) const EDITOR: LayoutMetrics = LayoutMetrics {
    lead: GRID,
    terminal: Point { x: 80.0, y: 40.0 },
    gate: |node| {
        // An even number of grid rows also keeps the single output centered.
        let rows = (node.inputs + 1).max(4).next_multiple_of(2);
        Point::new(100.0, rows as f32 * GRID)
    },
    block_width: crate::drawing::editor_module_width,
    block_row: GRID,
    block_min_height: 80.0,
    register_width: 180.0,
    register_base_height: 120.0,
    register_row: GRID,
    register_first_data: 40.0,
    register_controls: (60.0, GRID),
    pin_snap: Some(GRID),
};

/// Body size of `node` under `metrics`; joints have zero size.
pub(crate) fn size(node: &Node, metrics: &LayoutMetrics) -> Point {
    match node.kind.layout() {
        BodyLayout::Joint => Point::default(),
        BodyLayout::Terminal => metrics.terminal,
        BodyLayout::Gate => (metrics.gate)(node),
        BodyLayout::Block => Point::new(
            (metrics.block_width)(node),
            metrics
                .block_min_height
                .max((node.inputs.max(node.outputs) + 1) as f32 * metrics.block_row),
        ),
        BodyLayout::Register => Point::new(
            metrics.register_width,
            metrics.register_base_height + node.outputs as f32 * metrics.register_row,
        ),
    }
}

/// World position of a zero-based pin under `metrics`; joint pins coincide with the node.
pub(crate) fn pin(node: &Node, output: bool, port: usize, metrics: &LayoutMetrics) -> Point {
    let layout = node.kind.layout();
    if layout == BodyLayout::Joint {
        return node.position;
    }
    let size = size(node, metrics);
    let count = if output { node.outputs } else { node.inputs };
    let y = if layout == BodyLayout::Register {
        // D inputs and Q outputs share rows; CLK and RST sit near the bottom.
        let (clock, reset) = metrics.register_controls;
        if !output && port == node.outputs {
            size.y - clock
        } else if !output && port == node.outputs + 1 {
            size.y - reset
        } else {
            metrics.register_first_data + port as f32 * metrics.register_row
        }
    } else {
        match metrics.pin_snap {
            Some(grid) => (size.y / grid * (port + 1) as f32 / (count + 1) as f32).round() * grid,
            None => size.y * (port + 1) as f32 / (count + 1) as f32,
        }
    };
    Point::new(
        node.position.x
            + if output {
                size.x + metrics.lead
            } else {
                -metrics.lead
            },
        node.position.y + y,
    )
}
