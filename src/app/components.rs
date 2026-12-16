//! Component library and repeated placement use the model's component catalog.
use super::*;

/// Apply the library's gate-input preference when the kind's input rule allows it.
pub(super) fn configure_placement(node: &mut Node, inputs: usize) {
    if node.kind.configurable_gate_inputs()
        && node
            .kind
            .ports
            .input_range()
            .is_some_and(|range| range.contains(inputs))
    {
        node.resize_ports(inputs, 1);
    }
}

impl Editor {
    /// Buttons for one pack's placeable components, grouped by library category.
    fn pack_library(&mut self, ui: &mut egui::Ui, pack: &ComponentPack) {
        for group in ComponentGroup::LIBRARY {
            let kinds: Vec<Kind> = pack
                .kinds
                .iter()
                .copied()
                .filter(|kind| kind.group == group)
                .collect();
            if kinds.is_empty() {
                continue;
            }
            ui.label(RichText::new(group.title()).small().weak());
            if group == ComponentGroup::Gates
                && kinds.iter().any(|kind| kind.configurable_gate_inputs())
            {
                ui.horizontal(|ui| {
                    ui.label("Inputs");
                    ui.selectable_value(&mut self.gate_inputs, 2, "2");
                    ui.selectable_value(&mut self.gate_inputs, 3, "3");
                });
                if pack.read_only {
                    ui.label(RichText::new("XOR stays at 2 inputs").small().weak());
                }
            }
            for kind in kinds {
                let selected = self.placing == Some(kind);
                let shared = self.catalog.shortcut_cycle(&kind.shortcut).len();
                let mut response = ui
                    .add_sized(
                        [ui.available_width(), 30.0],
                        egui::Button::new(format!("{:<17}  {}", kind.name, kind.shortcut))
                            .selected(selected),
                    )
                    .on_hover_text(&kind.id);
                if shared > 1 {
                    response = response.on_hover_text(format!(
                        "{} components use {}; press it again to cycle through them.",
                        shared, kind.shortcut
                    ));
                }
                if response.clicked() {
                    self.start_placing(kind);
                }
            }
            ui.add_space(8.0);
        }
    }

    pub(super) fn start_placing(&mut self, kind: Kind) {
        self.set_mode(CanvasMode::Select);
        self.placing = Some(kind);
        self.pending_pin = None;
        self.pending_joint = None;
        self.status = format!(
            "Place {} · click repeatedly or Enter · arrows move · Esc exits",
            kind.name
        );
    }
    pub(super) fn place(&mut self, advance: bool) {
        if let Some(kind) = self.placing {
            if self.circuit().nodes.len() >= 1000 {
                self.status = "Maximum 1,000 blocks per document".into();
                return;
            }
            let p = if self.document.editor.snap {
                self.cursor.snapped()
            } else {
                self.cursor
            };
            let mut id = 0;
            let inputs = self.gate_inputs;
            let mut attached = Ok(0);
            self.change(|c| {
                id = c.add(kind, p);
                configure_placement(c.node_mut(id).unwrap(), inputs);
                attached = c.connect_overlapping_pins(&BTreeSet::from([id]));
            });
            self.selected = BTreeSet::from([id]);
            self.selected_bends.clear();
            self.selected_wire = None;
            if advance {
                self.cursor.x += 160.0;
            }
            self.status = match attached {
                Ok(_) => format!(
                    "Place more {} · click or Enter · Esc exits placement",
                    kind.name
                ),
                Err(error) => format!(
                    "Placed {} · automatic connection failed: {error}",
                    kind.name
                ),
            };
        }
    }
    pub(super) fn library(&mut self, ui: &mut egui::Ui) {
        if self.circuit().fsm.is_some() {
            self.fsm_library(ui);
            return;
        }
        ui.add_space(12.0);
        ui.label(
            RichText::new("COMPONENTS")
                .small()
                .color(self.accent())
                .strong(),
        );
        ui.label(
            RichText::new("Choose a block, then place it")
                .small()
                .weak(),
        );
        ui.add_space(10.0);
        if ui
            .add_sized(
                [ui.available_width(), 30.0],
                egui::Button::new("Wire (W)").selected(self.mode == CanvasMode::Wire),
            )
            .clicked()
        {
            self.set_mode(CanvasMode::Wire);
        }
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let packs: Vec<ComponentPack> = self.catalog.packs().to_vec();
            for pack in &packs {
                // Collapsing a pack only hides its buttons; shortcuts still work.
                let header = if pack.read_only {
                    format!("{} (built-in)", pack.name)
                } else {
                    pack.name.clone()
                };
                let response = egui::CollapsingHeader::new(RichText::new(header).strong())
                    .id_salt(("component_pack", &pack.id))
                    .default_open(true)
                    .show(ui, |ui| self.pack_library(ui, pack));
                if !pack.warnings.is_empty() {
                    response
                        .header_response
                        .on_hover_text(pack.warnings.join("\n"));
                }
            }
            ui.separator();
            ui.label(
                RichText::new(
                    "Ctrl+K to search\nW for Wire mode · V to select\nF to fit the circuit",
                )
                .small()
                .weak(),
            );
        });
    }
}
