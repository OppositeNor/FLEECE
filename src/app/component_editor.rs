//! In-app component editor and document component updates.
//!
//! The editor starts from a selected custom module or an existing pack
//! component and saves a block component into a user pack. Default components
//! are read-only. Fields the dialog does not edit (symbol, group, port rule,
//! inversion) are preserved from the component being edited.
use super::*;

/// Pack suggested for components created in the editor.
const USER_PACK: &str = "my-components";

/// Unsaved state of the component editor dialog.
pub(super) struct ComponentDraft {
    /// Definition whose unedited fields are preserved.
    base: ComponentDefinition,
    pack: String,
    id: String,
    name: String,
    shortcut: String,
    caption: String,
    inputs: usize,
    outputs: usize,
    input_names: Vec<String>,
    output_names: Vec<String>,
    renamable: bool,
    /// Full ID of the pack component being edited, if any.
    editing: Option<String>,
    /// Module node to switch to the saved component, if created from one.
    replace_node: Option<u64>,
    replace: bool,
    error: String,
}

/// Lowercase `text` into a component ID, replacing other characters with `-`.
fn slug(text: &str) -> String {
    let slug: String = text
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug
        .trim_matches('-')
        .chars()
        .take(MAX_COMPONENT_ID)
        .collect::<String>();
    if slug.is_empty() {
        "component".into()
    } else {
        slug
    }
}

impl ComponentDraft {
    /// Start a new block component from a custom module node.
    pub(super) fn from_node(node: &Node, pack: &str) -> Self {
        let mut base = Kind::MODULE.definition().clone();
        base.ports = Ports::Fixed;
        base.renamable_pins = false;
        base.shortcut.clear();
        let name = if node.label.trim().is_empty() {
            "Component".to_owned()
        } else {
            node.label.trim().chars().take(80).collect()
        };
        let names = |output: bool, count: usize| -> Vec<String> {
            (0..count)
                .map(|port| node.port_name(output, port))
                .collect()
        };
        Self {
            pack: pack.into(),
            id: slug(&name),
            caption: base.caption.clone().unwrap_or_default(),
            shortcut: String::new(),
            inputs: node.inputs,
            outputs: node.outputs,
            input_names: names(false, node.inputs),
            output_names: names(true, node.outputs),
            renamable: false,
            editing: None,
            replace_node: Some(node.id),
            replace: true,
            error: String::new(),
            name,
            base,
        }
    }

    /// Start editing an existing pack component.
    pub(super) fn from_kind(kind: Kind) -> Self {
        let base = kind.definition().clone();
        let pad = |names: &[String], count: usize| -> Vec<String> {
            let mut names = names.to_vec();
            names.resize(count.max(names.len()), String::new());
            names
        };
        Self {
            pack: base.pack().into(),
            id: base.local_id().into(),
            name: base.name.clone(),
            shortcut: base.shortcut.clone(),
            caption: base.caption.clone().unwrap_or_default(),
            inputs: base.inputs,
            outputs: base.outputs,
            input_names: pad(&base.input_names, base.inputs),
            output_names: pad(&base.output_names, base.outputs),
            renamable: base.renamable_pins,
            editing: Some(base.id.clone()),
            replace_node: None,
            replace: false,
            error: String::new(),
            base,
        }
    }

    /// Build and validate the definition described by the draft.
    pub(super) fn definition(&self) -> Result<ComponentDefinition, String> {
        let (pack, id) = (self.pack.trim(), self.id.trim());
        if pack == DEFAULT_PACK {
            return Err("Default components are read-only; choose another pack.".into());
        }
        if !valid_component_id(pack) || !valid_component_id(id) {
            return Err(format!(
                "Pack names and IDs use 1–{MAX_COMPONENT_ID} lowercase letters, digits, '_' or '-'."
            ));
        }
        let mut definition = self.base.clone();
        definition.id = format!("{pack}/{id}");
        definition.name = self.name.trim().into();
        definition.shortcut = self.shortcut.trim().into();
        definition.caption = Some(self.caption.trim().to_owned()).filter(|c| !c.is_empty());
        definition.inputs = self.inputs;
        definition.outputs = self.outputs;
        let trim = |names: &[String], count: usize| -> Vec<String> {
            let mut names: Vec<String> = names
                .iter()
                .take(count)
                .map(|name| name.trim().to_owned())
                .collect();
            while names.last().is_some_and(String::is_empty) {
                names.pop();
            }
            names
        };
        definition.input_names = trim(&self.input_names, self.inputs);
        definition.output_names = trim(&self.output_names, self.outputs);
        definition.renamable_pins = self.renamable;
        definition.validate()?;
        Ok(definition)
    }
}

impl Editor {
    /// Open the component editor for the single selected custom module.
    pub(super) fn new_component_from_selection(&mut self) {
        let node = match self.selected_nodes().as_slice() {
            [node] if node.kind.renamable_pins => (*node).clone(),
            _ => {
                self.status = "Select one custom module to turn into a component.".into();
                return;
            }
        };
        let pack = self
            .catalog
            .packs()
            .iter()
            .find(|pack| !pack.read_only)
            .map_or(USER_PACK, |pack| pack.id.as_str())
            .to_owned();
        self.component_draft = Some(ComponentDraft::from_node(&node, &pack));
    }

    /// Open the component editor for an existing pack component.
    pub(super) fn edit_component(&mut self, kind: Kind) {
        if kind.is_default() {
            self.status = "Default components are read-only.".into();
            return;
        }
        self.component_draft = Some(ComponentDraft::from_kind(kind));
    }

    fn selected_nodes(&self) -> Vec<&Node> {
        self.circuit()
            .nodes
            .iter()
            .filter(|node| self.selected.contains(&node.id))
            .collect()
    }

    /// Save a draft: write it to its pack, then optionally switch the module it
    /// came from to the new component in one undo step.
    pub(super) fn save_component_draft(&mut self, draft: &ComponentDraft) -> Result<(), String> {
        let definition = draft.definition()?;
        if draft.editing.as_deref() != Some(definition.id.as_str())
            && self.catalog.find(&definition.id).is_some()
        {
            return Err(format!(
                "{} already exists; edit it from Components → Edit component.",
                definition.id
            ));
        }
        let kind = self.save_component_definition(&definition)?;
        if let Some(id) = draft.replace_node.filter(|_| draft.replace)
            && self.circuit().node(id).is_some()
        {
            self.change(|circuit| switch_kind(circuit, id, kind));
        }
        self.status = format!("Saved component {} ({})", definition.name, definition.id);
        Ok(())
    }

    /// Components dialog: edit fields and save into a pack.
    pub(super) fn component_editor_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.component_draft.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let user_packs: Vec<String> = self
            .catalog
            .packs()
            .iter()
            .filter(|pack| !pack.read_only)
            .map(|pack| pack.id.clone())
            .collect();
        egui::Modal::new(egui::Id::unique("component_editor")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(if draft.editing.is_some() {
                "Edit component"
            } else {
                "New component"
            });
            egui::Grid::new("component_fields").num_columns(2).show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut draft.name).char_limit(80));
                ui.end_row();
                ui.label("Pack");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut draft.pack).desired_width(160.0));
                    egui::ComboBox::from_id_salt("component_pack_choice")
                        .selected_text("Installed")
                        .show_ui(ui, |ui| {
                            for pack in &user_packs {
                                ui.selectable_value(&mut draft.pack, pack.clone(), pack);
                            }
                        });
                });
                ui.end_row();
                ui.label("ID");
                ui.add(egui::TextEdit::singleline(&mut draft.id).char_limit(MAX_COMPONENT_ID));
                ui.end_row();
                ui.label("Shortcut");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.shortcut)
                        .hint_text("e.g. Shift+K")
                        .char_limit(7),
                );
                ui.end_row();
                ui.label("Caption");
                ui.add(egui::TextEdit::singleline(&mut draft.caption).char_limit(MAX_CAPTION));
                ui.end_row();
                if draft.base.ports == Ports::Fixed {
                    ui.label("Inputs");
                    ui.add(egui::Slider::new(&mut draft.inputs, 0..=MAX_COMPONENT_PINS));
                    ui.end_row();
                    ui.label("Outputs");
                    ui.add(egui::Slider::new(&mut draft.outputs, 0..=MAX_COMPONENT_PINS));
                    ui.end_row();
                }
                if draft.base.symbol == Symbol::Block {
                    ui.label("");
                    ui.checkbox(&mut draft.renamable, "Users may rename pins on placed blocks");
                    ui.end_row();
                }
            });
            draft.input_names.resize(draft.inputs.max(draft.input_names.len()), String::new());
            draft
                .output_names
                .resize(draft.outputs.max(draft.output_names.len()), String::new());
            ui.collapsing("Default pin names", |ui| {
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for port in 0..draft.inputs {
                        ui.horizontal(|ui| {
                            ui.label(format!("In {port}"));
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.input_names[port])
                                    .char_limit(MAX_PIN_NAME)
                                    .hint_text("A, B, …"),
                            );
                        });
                    }
                    for port in 0..draft.outputs {
                        ui.horizontal(|ui| {
                            ui.label(format!("Out {port}"));
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.output_names[port])
                                    .char_limit(MAX_PIN_NAME)
                                    .hint_text("Y_0, …"),
                            );
                        });
                    }
                });
            });
            if draft.replace_node.is_some() {
                ui.checkbox(&mut draft.replace, "Replace the selected module with this component");
            }
            if draft
                .editing
                .as_ref()
                .is_some_and(|id| *id != format!("{}/{}", draft.pack.trim(), draft.id.trim()))
            {
                ui.colored_label(
                    self.theme.ui.warning.egui(),
                    "A different pack or ID saves a new component; the original stays.",
                );
            }
            ui.label(
                RichText::new(
                    "Documents keep the definitions they were saved with. Use Components → Update components from packs to apply edits to an open document.",
                )
                .small()
                .weak(),
            );
            if !draft.error.is_empty() {
                ui.colored_label(self.theme.ui.error.egui(), &draft.error);
            }
            ui.horizontal(|ui| {
                if ui.button("Save component").clicked() {
                    save = true;
                }
                if ui.button("Cancel").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                    cancel = true;
                }
            });
        });
        if cancel {
            return;
        }
        if save {
            match self.save_component_draft(&draft) {
                Ok(()) => return,
                Err(error) => draft.error = error,
            }
        }
        self.component_draft = Some(draft);
    }

    /// Document components whose installed pack now has a different definition.
    pub fn outdated_components(&self) -> Vec<Kind> {
        let mut outdated = Vec::new();
        for kind in self.circuit().nodes.iter().map(|node| node.kind) {
            if !kind.is_default()
                && self
                    .catalog
                    .find(&kind.id)
                    .is_some_and(|installed| installed != kind)
                && !outdated.contains(&kind)
            {
                outdated.push(kind);
            }
        }
        outdated
    }

    /// Switch nodes using outdated definitions to the installed versions in one
    /// undo step. Nodes whose port counts the new rule rejects are reset to its
    /// defaults, removing wires on deleted pins. Returns the number of nodes updated.
    pub fn update_components_from_packs(&mut self) -> usize {
        let outdated = self.outdated_components();
        let updates: Vec<(u64, Kind)> = self
            .circuit()
            .nodes
            .iter()
            .filter(|node| outdated.contains(&node.kind))
            .filter_map(|node| Some((node.id, self.catalog.find(&node.kind.id)?)))
            .collect();
        if updates.is_empty() {
            self.status = "Document components match the installed packs.".into();
            return 0;
        }
        let count = updates.len();
        self.change(|circuit| {
            for (id, kind) in updates {
                switch_kind(circuit, id, kind);
            }
        });
        self.status = format!("Updated {count} components from installed packs");
        count
    }
}

/// Change a node's component, keeping compatible ports and annotations.
fn switch_kind(circuit: &mut Circuit, id: u64, kind: Kind) {
    let Some(node) = circuit.node_mut(id) else {
        return;
    };
    node.kind = kind;
    if kind.validate_ports(node.inputs, node.outputs).is_err() {
        let definition = kind.definition();
        node.resize_ports(definition.inputs, definition.outputs);
    }
    if kind.gate().is_none() {
        node.input_bubbles.clear();
    }
    if !kind.renamable_pins {
        node.input_names.clear();
        node.output_names.clear();
    }
    circuit.prune_wires();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module() -> Node {
        let mut node = Node::new(7, Kind::MODULE, Point::default());
        node.label = "My ALU!".into();
        node.resize_ports(3, 2);
        node.set_port_name(false, 2, "C_{in}").unwrap();
        node
    }

    #[test]
    fn drafts_from_modules_become_fixed_block_components() {
        let draft = ComponentDraft::from_node(&module(), USER_PACK);
        assert_eq!(draft.id, "my-alu");
        let definition = draft.definition().unwrap();
        assert_eq!(definition.id, "my-components/my-alu");
        assert_eq!((definition.inputs, definition.outputs), (3, 2));
        assert_eq!(definition.ports, Ports::Fixed);
        assert_eq!(definition.input_names, ["A", "B", "C_{in}"]);
        let mut draft = draft;
        draft.pack = DEFAULT_PACK.into();
        assert!(draft.definition().is_err());
        draft.pack = "Bad Pack".into();
        assert!(draft.definition().is_err());
    }

    #[test]
    fn editing_preserves_fields_the_dialog_does_not_show() {
        let gate = "component_version = 1\nid = \"xor3\"\nname = \"XOR3\"\ngroup = \"gates\"\nsymbol = \"xor\"\ninputs = 3\noutputs = 1\nports = { rule = \"inputs\", min = 3, max = 5 }\n";
        let pack = ComponentPack::from_files("wide", [("xor3.toml", gate)]).unwrap();
        let mut draft = ComponentDraft::from_kind(pack.kinds[0]);
        draft.name = "Wide XOR".into();
        let definition = draft.definition().unwrap();
        assert_eq!(definition.symbol, Symbol::Xor);
        assert_eq!(definition.ports, Ports::Inputs(PortRange::new(3, 5)));
        assert_eq!(definition.name, "Wide XOR");
        assert!(definition.input_names.is_empty());
    }

    #[test]
    fn saving_and_updating_components_are_single_undo_steps() {
        let directory = tempfile::tempdir().unwrap();
        let mut circuit = Circuit::empty();
        circuit.nodes.push(module());
        let input = circuit.add(Kind::INPUT, Point::new(-200.0, 0.0));
        circuit
            .connect(
                Endpoint {
                    node: input,
                    port: 0,
                },
                Endpoint { node: 7, port: 2 },
            )
            .unwrap();
        let mut editor = Editor::with_storage_paths(
            Document::new(circuit),
            None,
            None,
            Some(directory.path().join("config.toml")),
        );
        editor.selected = BTreeSet::from([7]);
        editor.new_component_from_selection();
        let draft = editor.component_draft.take().unwrap();
        editor.save_component_draft(&draft).unwrap();
        let kind = editor.catalog.find("my-components/my-alu").unwrap();
        assert_eq!(editor.circuit().node(7).unwrap().kind, kind);
        assert!(editor.circuit().node(7).unwrap().input_names.is_empty());
        assert_eq!(editor.circuit().wires.len(), 1);
        assert!(
            directory
                .path()
                .join("components/my-components/my-alu.toml")
                .exists()
        );
        // A second component with the same ID must be edited, not created.
        assert!(editor.save_component_draft(&draft).is_err());
        editor.undo();
        assert_eq!(editor.circuit().node(7).unwrap().kind, Kind::MODULE);
        editor.redo();

        // Edit the component to have two inputs: the document keeps its copy
        // until updated, and the update drops the wire on the removed pin.
        let mut edit = ComponentDraft::from_kind(kind);
        edit.inputs = 2;
        edit.caption = "ALU".into();
        editor.save_component_draft(&edit).unwrap();
        assert_eq!(editor.outdated_components(), [kind]);
        assert_eq!(editor.update_components_from_packs(), 1);
        let node = editor.circuit().node(7).unwrap();
        assert_eq!(
            (node.kind.caption.as_deref(), node.inputs),
            (Some("ALU"), 2)
        );
        assert!(editor.circuit().wires.is_empty());
        editor.document.validate().unwrap();
        assert!(editor.outdated_components().is_empty());
        editor.undo();
        assert_eq!(editor.circuit().node(7).unwrap().kind, kind);
        assert_eq!(editor.circuit().wires.len(), 1);
    }
}
