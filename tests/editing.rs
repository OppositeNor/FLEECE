use std::collections::BTreeSet;

use fleece::{
    drawing::{self, Cmd, Primitive},
    editor_drawing::build_editor_scene,
    export::{self, ExportOptions},
    model::*,
    theme::Theme,
};

#[test]
fn gate_catalog_pairs_every_shape_with_one_plain_and_one_inverted_kind() {
    let mut symbols = BTreeSet::new();
    for kind in Kind::defaults().filter(|kind| kind.group != ComponentGroup::Internal) {
        let is_gate_group = kind.group == ComponentGroup::Gates;
        assert_eq!(kind.gate().is_some(), is_gate_group, "{kind:?}");
        let Some(gate) = kind.gate() else {
            assert_eq!(kind.with_output_inversion(true), None);
            let mut node = Node::new(1, kind, Point::default());
            if node.outputs > 0 {
                assert!(node.set_bubble(true, 0, true).is_err());
            }
            continue;
        };
        assert!(
            symbols.insert(format!("{:?}/{}", gate.shape, gate.inverted)),
            "{kind:?} duplicates a gate symbol"
        );
        assert_eq!(kind.inverted, gate.inverted);
        let partner = kind.with_output_inversion(!gate.inverted).unwrap();
        assert_eq!(partner.gate().unwrap().shape, gate.shape);
        assert_eq!(partner.with_output_inversion(gate.inverted), Some(kind));

        // Toggling the output bubble switches to the partner kind and back,
        // keeping the input count and per-input bubbles.
        let mut node = Node::new(1, kind, Point::default());
        node.set_bubble(false, 0, true).unwrap();
        node.set_bubble(true, 0, !gate.inverted).unwrap();
        assert_eq!(node.kind, partner);
        assert_eq!(node.bubble(true, 0), !gate.inverted);
        assert!(node.bubble(false, 0));
        node.set_bubble(true, 0, gate.inverted).unwrap();
        assert_eq!(node.kind, kind);
    }
    assert_eq!(symbols.len(), 8);
}

#[test]
fn both_renderers_draw_input_bubbles_and_bubbled_gates_export_to_png_and_svg() {
    let mut circuit = Circuit::empty();
    let id = circuit.add(Kind::AND, Point::new(100.0, 100.0));
    circuit
        .node_mut(id)
        .unwrap()
        .set_bubble(false, 0, true)
        .unwrap();
    circuit
        .node_mut(id)
        .unwrap()
        .set_bubble(true, 0, true)
        .unwrap();
    let node = circuit.node(id).unwrap();
    let contains_circle = |scene: &drawing::Scene, center: Point| {
        scene.items.iter().any(|item| matches!(item,
            Primitive::Path {path, fill: Some(_), ..}
                if matches!(path.0.first(), Some(Cmd::Move(point)) if *point == Point::new(center.x + 6.0, center.y))
                    && path.0.iter().filter(|cmd| matches!(cmd, Cmd::Cubic(..))).count() == 4
        ))
    };
    let editor = build_editor_scene(&circuit, &Theme::load_reference("vscode").unwrap().canvas);
    let document = drawing::build_scene(&circuit);
    assert!(contains_circle(
        &editor,
        Point::new(node.position.x - 6.0, node.pin(false, 0).y)
    ));
    assert!(contains_circle(
        &document,
        Point::new(
            node.position.x - 6.0,
            drawing::diagram_pin(node, false, 0).y
        )
    ));
    let svg = export::svg(&circuit, ExportOptions::default()).unwrap();
    let png = export::png(
        &circuit,
        ExportOptions {
            scale: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!svg.is_empty() && !png.is_empty());
}

#[test]
fn paste_preserves_register_ports_and_rejects_invalid_or_out_of_bounds_fragments() {
    let mut fragment = Circuit::empty();
    let register = fragment.add(Kind::REGISTER, Point::new(100.0, 100.0));
    fragment.resize_register(register, 3).unwrap();
    let mut target = Circuit::half_adder();
    let selected = target
        .paste_fragment(&fragment, Point::new(40.0, 40.0))
        .unwrap();
    assert_eq!(selected, BTreeSet::from([7]));
    assert_eq!(
        target.node(7).unwrap().outputs,
        fragment.node(1).unwrap().outputs
    );
    let before = target.clone();
    assert!(
        target
            .paste_fragment(&fragment, Point::new(100000.0, 0.0))
            .is_err()
    );
    assert_eq!(target, before);
    fragment.wires.push(Wire {
        from: Endpoint { node: 99, port: 0 },
        to: Endpoint { node: 1, port: 0 },
        waypoints: vec![],
        horizontal_first: true,
        bus_width: None,
        bus_position: None,
    });
    assert!(target.paste_fragment(&fragment, Point::default()).is_err());
    assert_eq!(target, before);
    let mut full = Circuit::empty();
    for _ in 0..1000 {
        full.add(Kind::INPUT, Point::default());
    }
    let before = full.clone();
    assert!(
        full.paste_fragment(&Circuit::half_adder(), Point::default())
            .is_err()
    );
    assert_eq!(full, before);
}

#[test]
fn regular_wires_have_at_most_one_turn_in_either_direction_and_preserve_the_flag() {
    for destination in [
        Point::new(600.0, 400.0),
        Point::new(-200.0, -100.0),
        Point::new(600.0, 200.0),
    ] {
        let mut c = Circuit::empty();
        c.add(Kind::INPUT, Point::new(100.0, 200.0));
        c.add(Kind::OUTPUT, destination);
        c.connect(Endpoint { node: 1, port: 0 }, Endpoint { node: 2, port: 0 })
            .unwrap();
        for horizontal_first in [false, true] {
            c.wires[0].horizontal_first = horizontal_first;
            for route in [
                drawing::wire_points(&c, &c.wires[0]),
                drawing::diagram_wire_points(&c, &c.wires[0]),
            ] {
                assert!((2..=3).contains(&route.len()));
                for pair in route.windows(2) {
                    assert!(pair[0].x == pair[1].x || pair[0].y == pair[1].y);
                }
                if route.len() == 3 {
                    if horizontal_first {
                        assert_eq!(route[0].y, route[1].y);
                    } else {
                        assert_eq!(route[0].x, route[1].x);
                    }
                }
            }
            let restored =
                Document::from_toml(&Document::new(c.clone()).to_toml().unwrap()).unwrap();
            assert_eq!(restored.circuit, c);
        }
    }
}

#[test]
fn editor_and_exports_use_neutral_ink_and_explicit_wire_colors() {
    let mut c = Circuit::half_adder();
    let palette = Theme::original(true).canvas;
    let first = build_editor_scene(&c, &palette);
    let svg = export::svg(&c, ExportOptions::default()).unwrap();
    let first_ink = match &first.items[0] {
        Primitive::Path {
            stroke: Some((color, _)),
            ..
        } => *color,
        _ => panic!("First editor primitive should be a wire"),
    };
    assert_eq!(first_ink, palette.gate_outline.0);
    let scene = build_editor_scene(&c, &palette);
    assert!(!scene.items.iter().any(
        |item| matches!(item,Primitive::Text {text,..} if ["0","1","?"].contains(&text.as_str()))
    ));
    assert_eq!(export::svg(&c, ExportOptions::default()).unwrap(), svg);
    c.node_mut(1).unwrap().set_net_color(0, NetColor::Red);
    let scene = build_editor_scene(&c, &palette);
    assert!(
        matches!(&scene.items[0],Primitive::Path {stroke:Some((color,_)),..} if *color==drawing::net_color(NetColor::Red))
    );
}

#[test]
fn automatic_labels_number_inputs_and_outputs_independently_and_allow_duplicates() {
    let mut circuit = Circuit::empty();
    for (kind, label) in [
        (Kind::AND, "AND"),
        (Kind::INPUT, "Input 1"),
        (Kind::REGISTER, "D-flip-flop"),
        (Kind::OUTPUT, "Output 1"),
        (Kind::INPUT, "Input 2"),
        (Kind::AND, "AND"),
        (Kind::OUTPUT, "Output 2"),
        (Kind::MODULE, "Custom module"),
    ] {
        let id = circuit.add(kind, Point::default());
        assert_eq!(circuit.node(id).unwrap().label, label);
    }
    let mut doc = Document::new(circuit);
    for id in [2, 5, 4] {
        doc.circuit.node_mut(id).unwrap().label = "same".into();
    }
    let fragment = doc.circuit.selection(&BTreeSet::from([2, 4, 5]));
    let pasted = doc
        .circuit
        .paste_fragment(&fragment, Point::new(40.0, 40.0))
        .unwrap();
    assert!(
        pasted
            .iter()
            .all(|id| doc.circuit.node(*id).unwrap().label == "same")
    );
    doc.validate().unwrap();
    assert_eq!(Document::from_toml(&doc.to_toml().unwrap()).unwrap(), doc);
}

#[test]
fn custom_module_pin_names_render_persist_copy_and_reject_invalid_values() {
    let mut circuit = Circuit::empty();
    let id = circuit.add(Kind::MODULE, Point::new(100.0, 100.0));
    let node = circuit.node_mut(id).unwrap();
    node.resize_ports(3, 2);
    node.set_port_name(false, 1, "CLK").unwrap();
    node.set_port_name(true, 0, "Q").unwrap();
    node.set_port_name(true, 1, r"\bar{Q}").unwrap();
    assert_eq!(node.input_names, ["", "CLK"]);
    assert_eq!(
        (0..3)
            .map(|port| node.port_name(false, port))
            .collect::<Vec<_>>(),
        ["A", "CLK", "C"]
    );

    // Failed renames leave the node unchanged.
    let before = node.clone();
    assert!(node.set_port_name(false, 3, "X").is_err());
    assert!(
        node.set_port_name(false, 0, &"x".repeat(MAX_PIN_NAME + 1))
            .is_err()
    );
    assert!(node.set_port_name(false, 0, "a\nb").is_err());
    assert_eq!(*node, before);
    let mut gate = Node::new(9, Kind::AND, Point::default());
    assert!(gate.set_port_name(false, 0, "J").is_err());

    let editor = build_editor_scene(&circuit, &Theme::load_reference("vscode").unwrap().canvas);
    let document = drawing::build_scene(&circuit);
    for scene in [&editor, &document] {
        let texts: BTreeSet<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Primitive::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains("CLK") && texts.contains("Q") && texts.contains("C"));
        assert!(!texts.iter().any(|text| text.contains('\\')));
    }
    assert!(
        export::svg(&circuit, ExportOptions::default())
            .unwrap()
            .contains("CLK")
    );

    let saved = Document::new(circuit.clone());
    let text = saved.to_toml().unwrap();
    assert!(text.contains("input_names") && text.contains("output_names"));
    assert_eq!(Document::from_toml(&text).unwrap(), saved);
    // Documents without pin names keep loading and omit the fields.
    let mut plain = Circuit::empty();
    plain.add(Kind::MODULE, Point::default());
    assert!(!Document::new(plain).to_toml().unwrap().contains("_names"));

    let copy = circuit.selection(&BTreeSet::from([id]));
    assert_eq!(copy.nodes[0].output_names, ["Q", r"\bar{Q}"]);
    let duplicate = *circuit.duplicate(&BTreeSet::from([id])).first().unwrap();
    assert_eq!(circuit.node(duplicate).unwrap().input_names, ["", "CLK"]);

    // Removing ports drops names for deleted pins.
    let node = circuit.node_mut(id).unwrap();
    node.resize_ports(2, 1);
    assert_eq!(node.output_names, ["Q"]);
    assert_eq!(node.port_name(false, 1), "CLK");

    // Blank names fall back to the default name.
    circuit
        .node_mut(id)
        .unwrap()
        .set_port_name(false, 0, "  ")
        .unwrap();
    assert_eq!(circuit.node(id).unwrap().port_name(false, 0), "A");

    let invalid: [fn(&mut Node); 4] = [
        |node| node.input_names = vec!["".into(); node.inputs + 1],
        |node| node.output_names = vec!["x".repeat(MAX_PIN_NAME + 1)],
        |node| node.input_names = vec!["a\tb".into()],
        |node| {
            // An otherwise valid 2:1 multiplexer cannot carry module pin names.
            node.kind = Kind::MUX;
            node.outputs = 1;
            node.output_names.clear();
        },
    ];
    for corrupt in invalid {
        let mut document = saved.clone();
        corrupt(&mut document.circuit.nodes[0]);
        assert!(document.validate().is_err());
    }
}

#[test]
fn long_module_pin_names_widen_the_body_without_overlapping() {
    let mut circuit = Circuit::empty();
    let id = circuit.add(Kind::MODULE, Point::new(100.0, 100.0));
    let short = circuit.node(id).unwrap().clone();
    let node = circuit.node_mut(id).unwrap();
    let long = "W".repeat(MAX_PIN_NAME);
    node.set_port_name(false, 0, &long).unwrap();
    node.set_port_name(true, 0, &long).unwrap();
    let node = circuit.node(id).unwrap().clone();

    // Short default names keep the standard sizes.
    assert_eq!(short.size().x, 180.0);
    assert_eq!(drawing::diagram_size(&short).x, 180.0);

    // Interactive width grows in whole grid cells so pins stay on the grid.
    let width = node.size().x;
    assert!(width > 180.0);
    assert_eq!(width % GRID, 0.0);
    assert_eq!(node.pin(true, 0).x % GRID, 0.0);

    // Both scenes keep each long input name left of the matching output name.
    let theme = Theme::load_reference("vscode").unwrap();
    for (scene, size) in [
        (build_editor_scene(&circuit, &theme.canvas), 12.0),
        (drawing::build_scene(&circuit), 15.0),
    ] {
        let spans: Vec<(f32, f32)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Primitive::Text { text, position, .. } if *text == long => {
                    let half = drawing::styled_text_width(text, size, drawing::TextStyle::Ui)
                        .max(drawing::text_width(text, size))
                        / 2.0;
                    Some((position.x - half, position.x + half))
                }
                _ => None,
            })
            .collect();
        assert_eq!(spans.len(), 2);
        let (left, right) = if spans[0].0 < spans[1].0 {
            (spans[0], spans[1])
        } else {
            (spans[1], spans[0])
        };
        assert!(left.1 < right.0, "pin names overlap: {left:?} {right:?}");
    }
}

#[test]
fn catalog_pin_names_and_rename_capability_drive_ports_and_validation() {
    for kind in Kind::defaults().filter(|kind| kind.group != ComponentGroup::Internal) {
        let definition = kind.definition();
        let mut node = Node::new(1, kind, Point::default());
        for (output, defaults) in [
            (false, &definition.input_names),
            (true, &definition.output_names),
        ] {
            for (port, name) in defaults.iter().enumerate() {
                assert_eq!(node.port_name(output, port), *name, "{kind:?}");
            }
        }
        let pin = if node.inputs > 0 {
            (false, 0)
        } else {
            (true, 0)
        };
        assert_eq!(
            node.set_port_name(pin.0, pin.1, "N").is_ok(),
            kind.renamable_pins,
            "{kind:?}"
        );
        // Stored pin names on a kind without renamable pins are rejected on load.
        let mut circuit = Circuit::empty();
        let id = circuit.add(kind, Point::default());
        circuit.node_mut(id).unwrap().input_names = vec!["N".into()];
        circuit.node_mut(id).unwrap().output_names = vec!["N".into()];
        let named_pins_valid = Document::new(circuit).validate().is_ok();
        assert_eq!(
            named_pins_valid,
            kind.renamable_pins && node.inputs > 0,
            "{kind:?}"
        );
    }
    let full_adder = Node::new(1, Kind::FULL_ADDER, Point::default());
    assert_eq!(full_adder.port_name(false, 2), "C_{in}");
    assert_eq!(full_adder.port_name(true, 1), "C_{out}");
    // Selector and register kinds derive names from their port rule.
    let mut mux = Node::new(1, Kind::MUX, Point::default());
    mux.resize_mux(2);
    let names: Vec<_> = (0..mux.inputs)
        .map(|port| mux.port_name(false, port))
        .collect();
    assert_eq!(names, ["D_0", "D_1", "D_2", "D_3", "S_0", "S_1"]);
    assert_eq!(mux.port_name(true, 0), "Y_0");
    let mut register = Node::new(1, Kind::REGISTER, Point::default());
    register.resize_register(1);
    let names: Vec<_> = (0..3).map(|port| register.port_name(false, port)).collect();
    assert_eq!(names, ["D", "CLK", "RST"]);
    assert_eq!(register.port_name(true, 0), "Q");
}
