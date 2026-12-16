//! Interactive editor appearance, separate from the report/export renderer.
use crate::{drawing::*, model::*, theme::CanvasPalette};

/// Build interactive symbols in world coordinates using the active UI palette.
/// Wires use explicit net colors or neutral outline ink, never simulated values.
/// The caller applies pan/zoom while painting the returned scene.
pub fn build_editor_scene(circuit: &Circuit, palette: &CanvasPalette) -> Scene {
    if let Some(fsm) = &circuit.fsm {
        return build_fsm_scene(
            fsm,
            palette.gate_outline.0,
            palette.gate_fill.0,
            palette.label.0,
        );
    }
    let mut scene = Scene::default();
    for wire in &circuit.wires {
        let color = connection_color(circuit, wire.from, palette);
        scene.path(
            PathData::polyline(&wire_points(circuit, wire)),
            None,
            Some((color, 2.0)),
        );
        if let Some(width) = wire.bus_width {
            draw_positioned_bus_annotation(
                &mut scene,
                &wire_points(circuit, wire),
                wire.bus_position,
                width,
                color,
                TextStyle::Ui,
            );
        }
        for point in wire_joints(circuit, wire) {
            scene.path(PathData::circle(point, 3.4), Some(color), None);
        }
    }
    for node in &circuit.nodes {
        draw_node(&mut scene, circuit, node, palette);
    }
    scene
}

fn draw_node(scene: &mut Scene, circuit: &Circuit, node: &Node, palette: &CanvasPalette) {
    if node.kind == Kind::JOINT {
        // Every joint stays visible and easy to find while editing.
        scene.path(
            PathData::circle(node.position, 3.4),
            Some(connection_color(
                circuit,
                Endpoint {
                    node: node.id,
                    port: 0,
                },
                palette,
            )),
            None,
        );
        return;
    }
    let size = node.size();
    let h = size.y;
    let p = Point::new;
    let fill = palette.gate_fill.0;
    let ink = palette.gate_outline.0;
    let gate = GateSymbol::new(node.kind, size, AndFront::HalfWidth);
    match gate {
        Some(gate) => gate.draw(scene, node.position, fill, (ink, 2.0)),
        None => scene.path(
            PathData::rect(Point::default(), size).translated(node.position),
            Some(fill),
            Some((ink, 2.0)),
        ),
    }

    for output in [false, true] {
        for port in 0..if output { node.outputs } else { node.inputs } {
            let endpoint = Endpoint {
                node: node.id,
                port,
            };
            let pin = node.pin(output, port);
            let mut edge = Point::new(node.position.x + if output { size.x } else { 0.0 }, pin.y);
            if let (false, Some(gate)) = (output, gate) {
                edge.x += gate.input_edge(pin.y - node.position.y);
            }
            let source = if output {
                Some(endpoint)
            } else {
                circuit
                    .wires
                    .iter()
                    .find(|wire| wire.to == endpoint)
                    .map(|wire| wire.from)
            };
            let color = source
                .map(|source| connection_color(circuit, source, palette))
                .unwrap_or(palette.gate_outline.0);
            if let (false, Some(gate)) = (output, gate)
                && node.bubble(false, port)
            {
                edge.x -= gate.input_bubble_clearance();
                scene.path(
                    PathData::circle(p(edge.x - BUBBLE_RADIUS, edge.y), BUBBLE_RADIUS),
                    Some(fill),
                    Some((ink, 2.0)),
                );
                edge.x -= 2.0 * BUBBLE_RADIUS;
            }
            scene.path(PathData::polyline(&[edge, pin]), None, Some((color, 2.0)));
            scene.path(PathData::circle(pin, 3.5), Some(fill), Some((color, 1.8)));
            if node.kind.module() {
                let name = node.port_name(output, port);
                let (flat, width) = editor_pin_label(&name, EDITOR_PIN_FONT);
                let half = width / 2.0;
                let at = Point::new(
                    edge.x + if output { -half - 8.0 } else { half + 8.0 },
                    edge.y,
                );
                match flat {
                    // Flatten scripts into compact UI text.
                    Some(flat) => scene.styled_text(at, flat, EDITOR_PIN_FONT, ink, TextStyle::Ui),
                    // Overbars carry meaning (inverted pins), so keep the math layout.
                    None => scene.text(at, name, EDITOR_PIN_FONT, ink),
                }
            }
        }
    }
    scene.styled_text(
        p(node.position.x + size.x / 2.0, node.position.y - 17.0),
        &node.label,
        16.0,
        palette.label.0,
        TextStyle::Ui,
    );
    let center = p(node.position.x + size.x / 2.0, node.position.y + h / 2.0);
    let caption = node.kind.caption.as_deref();
    if let Some(caption) = caption {
        scene.styled_text(
            center,
            caption,
            if node.kind.module() { 16.0 } else { 19.0 },
            ink,
            TextStyle::Ui,
        );
    }
}

/// Neutral theme ink is used unless the diagram explicitly assigns a net color.
fn connection_color(circuit: &Circuit, endpoint: Endpoint, palette: &CanvasPalette) -> Color {
    let source = circuit.net_source(endpoint);
    let color = circuit
        .node(source.node)
        .map(|node| node.net_color(source.port))
        .unwrap_or_default();
    if color == NetColor::Black {
        palette.gate_outline.0
    } else {
        net_color(color)
    }
}
