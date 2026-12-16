//! Component pack storage and loading for the editor.
//!
//! Native editors keep packs in a `components/` folder beside `config.toml`.
//! The embedded default pack is installed there as a reference copy that is
//! rewritten when it differs, but the editor always uses the embedded
//! definitions, so editing or adding files in `components/default/` has no
//! effect. Other folders are loaded with the lock-file rules of
//! [`ComponentPack::from_files`]. Browser editors keep imported pack files in
//! host storage instead; see [`Editor::import_component_pack_files`].
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// File in the native pack folder recording the load order of installed packs.
pub(super) const ORDER_FILE: &str = "load-order.toml";

/// Persisted pack load order; packs it omits load after the listed ones.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadOrder {
    order: Vec<String>,
}

/// A pack that failed to load, kept so the packs window can show it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PackFailure {
    pub(super) id: String,
    pub(super) error: String,
}

/// Result of reading installed packs from native or browser storage.
#[derive(Default)]
pub(super) struct PackLoad {
    pub(super) packs: Vec<ComponentPack>,
    pub(super) failures: Vec<PackFailure>,
    pub(super) problems: Vec<String>,
    pub(super) order: Vec<String>,
}

/// Native pack folder beside the configuration file.
pub(super) struct ComponentStore {
    dir: PathBuf,
}

impl ComponentStore {
    pub(super) fn beside_config(config: &Path) -> Self {
        Self {
            dir: config.parent().unwrap_or(Path::new(".")).join("components"),
        }
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Write the embedded default pack wherever the reference copy differs.
    fn install_default(&self) -> Result<(), String> {
        let directory = self.dir.join(DEFAULT_PACK);
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        for (name, text) in default_pack_files() {
            let path = directory.join(name);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
                atomic_write(&path, text.as_bytes())?;
            }
        }
        Ok(())
    }

    /// Load every non-default pack folder and the saved load order. Problems
    /// with one pack never prevent the others from loading.
    pub(super) fn load(&self) -> PackLoad {
        let mut load = PackLoad::default();
        if let Err(error) = self.install_default() {
            load.problems.push(format!(
                "Cannot install the default pack reference copy: {error}"
            ));
        }
        let order_path = self.dir.join(ORDER_FILE);
        if order_path.exists() {
            match std::fs::read_to_string(&order_path)
                .map_err(|e| e.to_string())
                .and_then(|text| toml::from_str::<LoadOrder>(&text).map_err(|e| e.to_string()))
            {
                Ok(order) => load.order = order.order,
                Err(error) => load.problems.push(format!(
                    "Ignoring invalid {}: {error}",
                    order_path.display()
                )),
            }
        }
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) => {
                load.problems
                    .push(format!("Cannot read {}: {error}", self.dir.display()));
                return load;
            }
        };
        let mut folders: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name != DEFAULT_PACK && !name.starts_with('.'))
            })
            .collect();
        folders.sort();
        for folder in folders {
            match ComponentPack::load_dir(&folder) {
                Ok(pack) => load.packs.push(pack),
                Err(error) => load.failures.push(PackFailure {
                    id: folder
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    error,
                }),
            }
        }
        load
    }

    /// Atomically record the pack load order.
    pub(super) fn save_order(&self, order: &[String]) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let text = toml::to_string(&LoadOrder {
            order: order.to_vec(),
        })
        .map_err(|e| e.to_string())?;
        atomic_write(&self.dir.join(ORDER_FILE), text.as_bytes())
    }

    /// Copy a validated pack folder into the store, replacing an installed pack
    /// with the same name only after the copy is complete.
    pub(super) fn import(&self, source: &Path) -> Result<ComponentPack, String> {
        let source = canonical_path(source).map_err(|e| e.to_string())?;
        let pack = ComponentPack::load_dir(&source)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let store = canonical_path(&self.dir).map_err(|e| e.to_string())?;
        let target = store.join(&pack.id);
        if source == target {
            return Ok(pack);
        }
        if source.starts_with(&target) || target.starts_with(&source) {
            return Err("Choose a pack folder outside the installed components folder.".into());
        }
        let staging = store.join(format!(".{}.import", pack.id));
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let copied = (|| -> Result<(), String> {
            for entry in std::fs::read_dir(&source).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name();
                let is_toml = name.to_str().is_some_and(|name| name.ends_with(".toml"));
                if is_toml && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    std::fs::copy(entry.path(), staging.join(&name)).map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        })();
        if let Err(error) = copied {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        let previous = store.join(format!(".{}.previous", pack.id));
        let _ = std::fs::remove_dir_all(&previous);
        let replaced = target.exists();
        if replaced {
            std::fs::rename(&target, &previous).map_err(|e| e.to_string())?;
        }
        if let Err(error) = std::fs::rename(&staging, &target) {
            if replaced {
                let _ = std::fs::rename(&previous, &target);
            }
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error.to_string());
        }
        let _ = std::fs::remove_dir_all(&previous);
        ComponentPack::load_dir(&target)
    }

    /// Save `definition` into its pack folder, creating the pack if needed and
    /// listing the file in the lock file when the pack has one. The pack is
    /// validated with the new file before anything is written.
    pub(super) fn save_component(
        &self,
        definition: &ComponentDefinition,
    ) -> Result<ComponentPack, String> {
        let directory = self.dir.join(definition.pack());
        let mut files = BTreeMap::new();
        if directory.is_dir() {
            for entry in std::fs::read_dir(&directory).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".toml") {
                    let text = std::fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
                    files.insert(name, text);
                }
            }
        }
        let (updated, pack) = files_with_component(&files, definition)?;
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        for (name, text) in &updated {
            if files.get(name) != Some(text) {
                atomic_write(&directory.join(name), text.as_bytes())?;
            }
        }
        Ok(pack)
    }
}

/// Return a pack's files with `definition` added or replaced, listing it in the
/// lock file when the pack has one, together with the validated resulting pack.
pub(super) fn files_with_component(
    files: &BTreeMap<String, String>,
    definition: &ComponentDefinition,
) -> Result<(BTreeMap<String, String>, ComponentPack), String> {
    let pack_id = definition.pack();
    if pack_id == DEFAULT_PACK {
        return Err("Default components are read-only.".into());
    }
    let file = format!("{}.toml", definition.local_id());
    let mut files = files.clone();
    if let Some(existing) = files.get_mut(LOCK_FILE) {
        let mut lock: PackLock = toml::from_str(existing)
            .map_err(|e| format!("Pack '{pack_id}': invalid {LOCK_FILE}: {e}"))?;
        if !lock.components.contains(&file) {
            lock.components.push(file.clone());
            *existing = toml::to_string_pretty(&lock).map_err(|e| e.to_string())?;
        }
    }
    files.insert(file, definition.to_pack_toml()?);
    let pack = ComponentPack::from_files(
        pack_id,
        files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    )?;
    Ok((files, pack))
}

impl Editor {
    /// Use a native pack folder beside `config_path` and load its packs.
    pub(super) fn initialize_component_store(&mut self, config_path: Option<&Path>) {
        let Some(config_path) = config_path else {
            return;
        };
        self.component_store = Some(ComponentStore::beside_config(config_path));
        self.reload_component_packs();
    }

    /// Native folder holding installed component packs, if this editor has one.
    pub fn component_packs_dir(&self) -> Option<&Path> {
        self.component_store.as_ref().map(ComponentStore::dir)
    }

    /// Reload installed component packs from native storage or browser storage.
    /// The default pack is always loaded; failing packs are reported in the
    /// status line and skipped. Open documents keep their definitions.
    pub fn reload_component_packs(&mut self) {
        let load = if let Some(store) = &self.component_store {
            store.load()
        } else if let Some(files) = &self.external_files {
            files.load_packs()
        } else {
            return;
        };
        self.install_packs(load);
    }

    /// Replace the catalog's non-default packs in load order and report
    /// problems and disabled shortcuts in the status line.
    pub(super) fn install_packs(&mut self, load: PackLoad) {
        let PackLoad {
            packs,
            failures,
            mut problems,
            order,
        } = load;
        let mut catalog = Catalog::default();
        for pack in packs {
            problems.extend(pack.warnings.iter().cloned());
            if let Err(error) = catalog.insert(pack) {
                problems.push(error);
            }
        }
        catalog.set_order(&order);
        problems.extend(failures.iter().map(|failure| failure.error.clone()));
        for kind in catalog.shortcut_conflicts() {
            problems.push(format!(
                "{} ({}) shortcut {} is disabled because an earlier pack uses it.",
                kind.name,
                kind.pack(),
                kind.shortcut
            ));
        }
        let count = catalog.packs().len() - 1;
        self.catalog = catalog;
        self.pack_failures = failures;
        if let Some(kind) = self.placing
            && !kind.is_default()
            && self.catalog.find(&kind.id) != Some(kind)
        {
            self.placing = None;
        }
        self.pack_problems = problems;
        self.status = match self.pack_problems.as_slice() {
            [] => format!("Component packs: default + {count} installed"),
            [only] => format!("Component packs: default + {count} installed · {only}"),
            [first, rest @ ..] => format!(
                "Component packs: default + {count} installed · {first} (+{} more, see Components → Loaded packs)",
                rest.len()
            ),
        };
    }

    /// IDs of the loaded non-default packs in load order.
    pub fn component_pack_order(&self) -> Vec<String> {
        self.catalog.order()
    }

    /// Set the load order of non-default packs and persist it. Packs the order
    /// omits load after the listed ones, by ID. Earlier packs keep contested
    /// shortcuts and appear first in the library.
    ///
    /// # Errors
    ///
    /// Returns an error when the order cannot be saved; the active order is then
    /// unchanged.
    pub fn set_component_pack_order(&mut self, order: Vec<String>) -> Result<(), String> {
        if let Some(store) = &self.component_store {
            store.save_order(&order)?;
        } else if let Some(files) = &mut self.external_files {
            files.pack_order = order;
        } else {
            self.catalog.set_order(&order);
            return Ok(());
        }
        self.reload_component_packs();
        Ok(())
    }

    /// Move a loaded pack one step earlier (`earlier`) or later in the load order.
    fn move_component_pack(&mut self, id: &str, earlier: bool) {
        let mut order = self.catalog.order();
        let Some(index) = order.iter().position(|pack| pack == id) else {
            return;
        };
        let target = if earlier {
            index.checked_sub(1)
        } else {
            (index + 1 < order.len()).then_some(index + 1)
        };
        if let Some(target) = target {
            order.swap(index, target);
            if let Err(error) = self.set_component_pack_order(order) {
                self.status = format!("Cannot save pack order: {error}");
            }
        }
    }

    /// Validate and install a component pack folder from disk, replacing an
    /// installed pack of the same name.
    ///
    /// # Errors
    ///
    /// Returns an error when this editor has no native pack storage, the folder
    /// is not a valid pack, or copying fails. Installed packs are unchanged on failure.
    pub fn import_component_pack(&mut self, folder: &Path) -> Result<(), String> {
        let store = self
            .component_store
            .as_ref()
            .ok_or("This editor has no component pack folder.")?;
        let pack = store.import(folder)?;
        let name = pack.name.clone();
        self.reload_component_packs();
        self.status = format!("Installed component pack {name} · {}", self.status);
        Ok(())
    }

    /// Save a non-default component definition into its pack and reload packs.
    ///
    /// # Errors
    ///
    /// Returns an error for default-pack definitions, invalid definitions or
    /// packs, or failed writes. Installed packs are unchanged on failure.
    pub fn save_component_definition(
        &mut self,
        definition: &ComponentDefinition,
    ) -> Result<Kind, String> {
        if let Some(store) = &self.component_store {
            store.save_component(definition)?;
        } else if let Some(files) = &mut self.external_files {
            files.save_component(definition)?;
        } else {
            return Err("This editor has no component pack storage.".into());
        }
        self.reload_component_packs();
        self.catalog
            .find(&definition.id)
            .ok_or_else(|| format!("Saved {} but its pack did not reload.", definition.name))
    }
}

impl Editor {
    /// Components menu: pack import/reload, problems and component editing.
    pub(super) fn components_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Import component pack…").clicked() {
            self.file_dialog = Some(FileDialog::new(FileMode::Pack, None));
            ui.close();
        }
        if ui.button("Loaded packs…").clicked() {
            self.packs_window = true;
            ui.close();
        }
        if ui.button("Reload component packs").clicked() {
            self.reload_component_packs();
            ui.close();
        }
        ui.separator();
        let module_selected = matches!(
            self.circuit()
                .nodes
                .iter()
                .filter(|node| self.selected.contains(&node.id))
                .collect::<Vec<_>>()
                .as_slice(),
            [node] if node.kind.renamable_pins
        );
        if ui
            .add_enabled(
                module_selected,
                egui::Button::new("New component from selected module…"),
            )
            .on_disabled_hover_text("Select one custom module first.")
            .clicked()
        {
            self.new_component_from_selection();
            ui.close();
        }
        let editable: Vec<(String, Vec<Kind>)> = self
            .catalog
            .packs()
            .iter()
            .filter(|pack| !pack.read_only)
            .map(|pack| (pack.name.clone(), pack.kinds.clone()))
            .collect();
        ui.add_enabled_ui(!editable.is_empty(), |ui| {
            ui.menu_button("Edit component", |ui| {
                ui.label(
                    RichText::new("Default components are read-only.")
                        .small()
                        .weak(),
                );
                for (name, kinds) in editable {
                    ui.menu_button(name, |ui| {
                        for kind in kinds {
                            if ui.button(&kind.name).clicked() {
                                self.edit_component(kind);
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        let outdated = self.outdated_components().len();
        if ui
            .add_enabled(
                outdated > 0,
                egui::Button::new(format!("Update components from packs ({outdated})")),
            )
            .on_hover_text("Switch this document's components to the installed pack definitions.")
            .clicked()
        {
            self.update_components_from_packs();
            ui.close();
        }
        ui.separator();
        if self.external_files.is_some() {
            let removable: Vec<(String, String)> = self
                .catalog
                .packs()
                .iter()
                .filter(|pack| !pack.read_only)
                .map(|pack| (pack.id.clone(), pack.name.clone()))
                .collect();
            ui.add_enabled_ui(!removable.is_empty(), |ui| {
                ui.menu_button("Remove imported pack", |ui| {
                    for (id, name) in removable {
                        if ui.button(name).clicked() {
                            self.remove_component_pack(&id);
                            ui.close();
                        }
                    }
                });
            });
        }
        if let Some(dir) = self.component_packs_dir() {
            ui.separator();
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Packs folder: {}", dir.display()))
                        .small()
                        .weak(),
                )
                .selectable(true),
            );
        }
    }
}

impl Editor {
    /// Window listing loaded and failed packs in load order, with reordering.
    pub(super) fn packs_window(&mut self, ctx: &egui::Context) {
        if !self.packs_window {
            return;
        }
        let mut open = true;
        let packs: Vec<ComponentPack> = self.catalog.packs().to_vec();
        let failures = self.pack_failures.clone();
        let last = packs.len().saturating_sub(1);
        let mut moved = None;
        egui::Window::new("Component packs")
            .id(egui::Id::unique("component_packs_window"))
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Packs load top to bottom. Earlier packs appear first in the library and keep shortcuts that later packs also use.",
                    )
                    .small()
                    .weak(),
                );
                ui.separator();
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (index, pack) in packs.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}.", index + 1)).weak());
                            ui.label(RichText::new(&pack.name).strong());
                            ui.label(RichText::new(format!("({})", pack.id)).small().weak());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pack.read_only {
                                    ui.label(RichText::new("built-in · always first").small().weak());
                                    return;
                                }
                                if ui.add_enabled(index < last, egui::Button::new("↓")).on_hover_text("Load later").clicked() {
                                    moved = Some((pack.id.clone(), false));
                                }
                                if ui.add_enabled(index > 1, egui::Button::new("↑")).on_hover_text("Load earlier").clicked() {
                                    moved = Some((pack.id.clone(), true));
                                }
                            });
                        });
                        let placeable = pack
                            .kinds
                            .iter()
                            .filter(|kind| kind.group != ComponentGroup::Internal)
                            .count();
                        let source = if pack.read_only {
                            "embedded in FLEECE".to_owned()
                        } else if let Some(dir) = self.component_packs_dir() {
                            dir.join(&pack.id).display().to_string()
                        } else {
                            "browser storage".to_owned()
                        };
                        ui.label(RichText::new(format!("{placeable} components · {source}")).small());
                        for warning in &pack.warnings {
                            ui.colored_label(self.theme.ui.warning.egui(), RichText::new(warning).small());
                        }
                        ui.add_space(6.0);
                    }
                    if !failures.is_empty() {
                        ui.separator();
                        ui.label(RichText::new("NOT LOADED").small().weak());
                        for failure in &failures {
                            ui.label(RichText::new(&failure.id).strong());
                            ui.colored_label(self.theme.ui.error.egui(), RichText::new(&failure.error).small());
                            ui.add_space(6.0);
                        }
                    }
                });
                ui.separator();
                if ui.button("Reload packs").clicked() {
                    self.reload_component_packs();
                }
            });
        if let Some((id, earlier)) = moved {
            self.move_component_pack(&id, earlier);
        }
        self.packs_window = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALU: &str = "component_version = 1\nid = \"alu\"\nname = \"ALU\"\ngroup = \"modules\"\nsymbol = \"block\"\ninputs = 2\noutputs = 1\nshortcut = \"Shift+U\"\n";

    #[test]
    fn default_reference_copy_is_restored_and_ignored_when_edited() {
        let directory = tempfile::tempdir().unwrap();
        let store = ComponentStore::beside_config(&directory.path().join("config.toml"));
        let load = store.load();
        assert!(
            load.packs.is_empty() && load.problems.is_empty(),
            "{:?}",
            load.problems
        );
        let and = store.dir().join("default/and.toml");
        std::fs::write(&and, "tampered").unwrap();
        std::fs::write(store.dir().join("default/extra.toml"), ALU).unwrap();
        let load = store.load();
        assert!(
            load.packs.is_empty() && load.problems.is_empty(),
            "{:?}",
            load.problems
        );
        assert!(
            std::fs::read_to_string(&and)
                .unwrap()
                .contains("name = \"AND\"")
        );
    }

    #[test]
    fn imports_copy_valid_packs_and_replace_installed_versions() {
        let directory = tempfile::tempdir().unwrap();
        let store = ComponentStore::beside_config(&directory.path().join("config.toml"));
        let source = directory.path().join("downloads/cpu");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("alu.toml"), ALU).unwrap();
        std::fs::write(source.join("notes.txt"), "skip").unwrap();
        assert_eq!(store.import(&source).unwrap().kinds[0].id, "cpu/alu");
        assert!(store.dir().join("cpu/alu.toml").exists());
        assert!(!store.dir().join("cpu/notes.txt").exists());

        std::fs::write(source.join("alu.toml"), ALU.replace("\"ALU\"", "\"ALU 2\"")).unwrap();
        store.import(&source).unwrap();
        let load = store.load();
        assert!(load.problems.is_empty() && load.failures.is_empty());
        assert_eq!(load.packs[0].kinds[0].name, "ALU 2");

        // An invalid source leaves the installed pack untouched.
        std::fs::write(source.join("alu.toml"), "component_version = 1\n").unwrap();
        assert!(store.import(&source).is_err());
        assert_eq!(store.load().packs[0].kinds[0].name, "ALU 2");
    }

    #[test]
    fn saved_components_join_their_pack_and_its_lock_file() {
        let directory = tempfile::tempdir().unwrap();
        let store = ComponentStore::beside_config(&directory.path().join("config.toml"));
        let pack = directory.path().join("components/cpu");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("alu.toml"), ALU).unwrap();
        std::fs::write(
            pack.join(LOCK_FILE),
            "lock_version = 1\ncomponents = [\"alu.toml\"]\n",
        )
        .unwrap();
        let mut shifter = ComponentDefinition::from_pack_toml(ALU, "cpu").unwrap();
        shifter.id = "cpu/shifter".into();
        shifter.name = "Shifter".into();
        shifter.shortcut.clear();
        let saved = store.save_component(&shifter).unwrap();
        assert_eq!(saved.kinds.len(), 2);
        let lock = std::fs::read_to_string(pack.join(LOCK_FILE)).unwrap();
        assert!(lock.contains("shifter.toml"), "{lock}");
        let mut default = Kind::AND.definition().clone();
        default.name = "Changed".into();
        assert!(store.save_component(&default).is_err());
        // A definition that would break the pack is rejected before writing.
        let mut clash = shifter.clone();
        clash.id = "cpu/other".into();
        clash.name = String::new();
        assert!(store.save_component(&clash).is_err());
        assert!(!pack.join("other.toml").exists());
    }

    #[test]
    fn load_order_is_saved_and_failed_packs_are_reported_by_name() {
        let directory = tempfile::tempdir().unwrap();
        let store = ComponentStore::beside_config(&directory.path().join("config.toml"));
        for pack in ["alpha", "beta", "broken"] {
            let folder = store.dir().join(pack);
            std::fs::create_dir_all(&folder).unwrap();
            let text = if pack == "broken" {
                "component_version = 1\n"
            } else {
                ALU
            };
            std::fs::write(folder.join("alu.toml"), text).unwrap();
            // An unlocked folder whose only file is invalid has no components.
        }
        store.save_order(&["beta".into()]).unwrap();
        let load = store.load();
        assert_eq!(load.order, ["beta"]);
        assert_eq!(load.packs.len(), 2);
        assert_eq!(load.failures.len(), 1);
        assert_eq!(load.failures[0].id, "broken");

        let mut editor = Editor::new(Document::new(Circuit::empty()), None);
        editor.component_store = Some(ComponentStore::beside_config(
            &directory.path().join("config.toml"),
        ));
        editor.reload_component_packs();
        assert_eq!(editor.component_pack_order(), ["beta", "alpha"]);
        // beta loads first, so it keeps the shared Shift+U shortcut.
        assert_eq!(
            editor.catalog.shortcut_owners().last().unwrap().id,
            "beta/alu"
        );
        editor.move_component_pack("alpha", true);
        assert_eq!(editor.component_pack_order(), ["alpha", "beta"]);
        assert_eq!(store.load().order, ["alpha", "beta"]);
        assert_eq!(
            editor.catalog.shortcut_owners().last().unwrap().id,
            "alpha/alu"
        );
        assert_eq!(editor.pack_failures.len(), 1);
    }
}
