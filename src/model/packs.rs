//! Component packs: named groups of component definition files.
//!
//! A pack is a folder of component TOML files with an optional
//! [`LOCK_FILE`] listing exactly the files the pack provides. With a lock file,
//! every listed file must load and unlisted files are ignored with a warning,
//! so stray files cannot change the pack. Without one, every `*.toml` file
//! containing `component_version` is loaded. The default pack is embedded,
//! read-only and always first in a [`Catalog`].
//!
//! Packs are built from `(file name, text)` pairs, so native folders and
//! browser storage share the same rules.

use super::components::{
    ComponentDefinition, ComponentGroup, DEFAULT_PACK, Kind, LOCK_FILE, valid_component_id,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Current supported version of a pack lock file.
pub const LOCK_VERSION: u32 = 1;
/// Largest accepted component or lock file.
pub const MAX_COMPONENT_FILE: usize = 256 * 1024;
/// Largest number of files read from one pack.
pub const MAX_PACK_FILES: usize = 512;

/// Parsed [`LOCK_FILE`]: the pack's display name and the files it provides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackLock {
    /// Supported lock schema version; currently [`LOCK_VERSION`].
    pub lock_version: u32,
    /// Optional display name; the pack ID is used when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Component file names, relative to the pack folder, in library order.
    pub components: Vec<String>,
}

/// A loaded component pack.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentPack {
    /// Pack identifier: the folder name, used as the component ID prefix.
    pub id: String,
    /// Display name from the lock file, or the ID.
    pub name: String,
    /// Loaded components in library order.
    pub kinds: Vec<Kind>,
    /// Whether the pack is the embedded, read-only default pack.
    pub read_only: bool,
    /// Non-fatal problems, such as files ignored because the lock omits them.
    pub warnings: Vec<String>,
}

impl ComponentPack {
    /// The embedded default pack. It is read-only and always loads.
    pub fn default_pack() -> Self {
        Self {
            id: DEFAULT_PACK.into(),
            name: "Default".into(),
            kinds: Kind::defaults().collect(),
            read_only: true,
            warnings: Vec::new(),
        }
    }

    /// Build a pack from its files, applying the lock-file rules.
    ///
    /// `files` are `(file name, text)` pairs from the pack folder. Non-TOML
    /// files are ignored.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid or reserved pack ID, an invalid lock file,
    /// a listed file that is missing or invalid, duplicate component IDs, or a
    /// pack with no components.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::ComponentPack;
    ///
    /// let alu = r#"
    /// component_version = 1
    /// id = "alu"
    /// name = "ALU"
    /// group = "modules"
    /// symbol = "block"
    /// inputs = 3
    /// outputs = 2
    /// "#;
    /// let lock = "lock_version = 1\nname = \"CPU parts\"\ncomponents = [\"alu.toml\"]\n";
    /// let pack = ComponentPack::from_files(
    ///     "cpu",
    ///     [("component.lock.toml", lock), ("alu.toml", alu), ("stray.toml", alu)],
    /// )
    /// .unwrap();
    /// assert_eq!(pack.name, "CPU parts");
    /// assert_eq!(pack.kinds[0].id, "cpu/alu");
    /// assert_eq!(pack.warnings.len(), 1); // stray.toml is not in the lock file
    /// ```
    pub fn from_files<'a>(
        id: &str,
        files: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, String> {
        if !valid_component_id(id) {
            return Err(format!(
                "Pack '{id}': pack names use lowercase letters, digits, '_' or '-'."
            ));
        }
        if id == DEFAULT_PACK {
            return Err("The default pack is built in and cannot be replaced.".into());
        }
        let files: BTreeMap<&str, &str> = files
            .into_iter()
            .filter(|(name, _)| name.ends_with(".toml"))
            .collect();
        if files.len() > MAX_PACK_FILES {
            return Err(format!(
                "Pack '{id}' has more than {MAX_PACK_FILES} TOML files."
            ));
        }
        let mut warnings = Vec::new();
        let lock = files
            .get(LOCK_FILE)
            .map(|text| {
                let lock: PackLock = toml::from_str(text)
                    .map_err(|e| format!("Pack '{id}': invalid {LOCK_FILE}: {e}"))?;
                if lock.lock_version != LOCK_VERSION {
                    return Err(format!(
                        "Pack '{id}': unsupported lock_version; expected {LOCK_VERSION}."
                    ));
                }
                Ok(lock)
            })
            .transpose()?;
        let mut definitions = Vec::new();
        match &lock {
            Some(lock) => {
                for file in &lock.components {
                    let text = files.get(file.as_str()).ok_or_else(|| {
                        format!("Pack '{id}': {file} is listed in {LOCK_FILE} but missing.")
                    })?;
                    definitions.push(
                        ComponentDefinition::from_pack_toml(text, id)
                            .map_err(|e| format!("Pack '{id}', {file}: {e}"))?,
                    );
                }
                for file in files.keys().filter(|file| {
                    **file != LOCK_FILE && !lock.components.iter().any(|listed| listed == *file)
                }) {
                    warnings.push(format!(
                        "Pack '{id}': ignored {file} because {LOCK_FILE} does not list it."
                    ));
                }
            }
            None => {
                for (file, text) in &files {
                    // Only files that declare a component version are components.
                    let declares_component = toml::from_str::<toml::Table>(text)
                        .is_ok_and(|table| table.contains_key("component_version"));
                    if !declares_component {
                        continue;
                    }
                    match ComponentDefinition::from_pack_toml(text, id) {
                        Ok(definition) => definitions.push(definition),
                        Err(error) => warnings.push(format!("Pack '{id}', {file}: {error}")),
                    }
                }
            }
        }
        let mut seen = HashMap::new();
        for definition in &definitions {
            if let Some(previous) = seen.insert(definition.id.clone(), definition.name.clone()) {
                return Err(format!(
                    "Pack '{id}': {} and {previous} share the ID '{}'.",
                    definition.name,
                    definition.local_id()
                ));
            }
        }
        if definitions.is_empty() {
            return Err(format!("Pack '{id}' contains no components."));
        }
        let kinds = definitions
            .into_iter()
            .map(Kind::register)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            id: id.into(),
            name: lock
                .and_then(|lock| lock.name)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| id.into()),
            kinds,
            read_only: false,
            warnings,
        })
    }

    /// Read a pack folder; the folder name is the pack ID.
    ///
    /// # Errors
    ///
    /// Returns filesystem errors, files over [`MAX_COMPONENT_FILE`], non-UTF-8
    /// TOML files, or any error from [`Self::from_files`].
    pub fn load_dir(path: &Path) -> Result<Self, String> {
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("Pack folders need a UTF-8 name.")?;
        let mut files = Vec::new();
        let entries = std::fs::read_dir(path).map_err(|e| format!("Pack '{id}': {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Pack '{id}': {e}"))?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| name.ends_with(".toml")) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            if files.len() >= MAX_PACK_FILES {
                return Err(format!(
                    "Pack '{id}' has more than {MAX_PACK_FILES} TOML files."
                ));
            }
            files.push((name.to_owned(), read_limited(&entry.path())?));
        }
        Self::from_files(
            id,
            files
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str())),
        )
    }
}

/// Read a UTF-8 file of at most [`MAX_COMPONENT_FILE`] bytes.
fn read_limited(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_COMPONENT_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > MAX_COMPONENT_FILE {
        return Err(format!("{} exceeds 256 KiB.", path.display()));
    }
    String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8.", path.display()))
}

/// Loaded component packs in load order; the default pack is always first.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    packs: Vec<ComponentPack>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            packs: vec![ComponentPack::default_pack()],
        }
    }
}

impl Catalog {
    /// Loaded packs, default pack first.
    pub fn packs(&self) -> &[ComponentPack] {
        &self.packs
    }

    /// Add a pack at the end of the load order, or replace a loaded pack with the
    /// same ID in place.
    ///
    /// # Errors
    ///
    /// Returns an error, leaving the catalog unchanged, when the pack replaces the
    /// default pack.
    pub fn insert(&mut self, pack: ComponentPack) -> Result<(), String> {
        if pack.id == DEFAULT_PACK {
            return Err("The default pack is built in and cannot be replaced.".into());
        }
        match self
            .packs
            .iter_mut()
            .find(|existing| existing.id == pack.id)
        {
            Some(existing) => *existing = pack,
            None => self.packs.push(pack),
        }
        Ok(())
    }

    /// Reorder non-default packs: those named in `order` first, in that order,
    /// then the rest by ID. The default pack always stays first. Load order
    /// decides library order and which pack keeps a contested shortcut.
    pub fn set_order(&mut self, order: &[String]) {
        let position = |id: &str| order.iter().position(|named| named == id);
        self.packs[1..].sort_by(|a, b| {
            (position(&a.id).unwrap_or(usize::MAX), &a.id)
                .cmp(&(position(&b.id).unwrap_or(usize::MAX), &b.id))
        });
    }

    /// IDs of the loaded non-default packs in load order.
    pub fn order(&self) -> Vec<String> {
        self.packs[1..].iter().map(|pack| pack.id.clone()).collect()
    }

    /// Remove a non-default pack, returning whether it was loaded.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.packs.len();
        self.packs
            .retain(|pack| pack.id == DEFAULT_PACK || pack.id != id);
        self.packs.len() != before
    }

    /// Placeable components of every pack, in library order.
    pub fn library(&self) -> impl Iterator<Item = Kind> + '_ {
        self.packs
            .iter()
            .flat_map(|pack| pack.kinds.iter().copied())
            .filter(|kind| kind.group != ComponentGroup::Internal)
    }

    /// Find a loaded component by its persisted ID.
    pub fn find(&self, id: &str) -> Option<Kind> {
        self.packs
            .iter()
            .flat_map(|pack| pack.kinds.iter().copied())
            .find(|kind| kind.id == id)
    }

    /// Placeable components using `shortcut`, in load order. Letters match
    /// regardless of case, as the keyboard does (`J`, `j`); `Shift+` must match.
    ///
    /// Components may share a shortcut. Pressing it places the first one, and
    /// pressing it again while placing one of them moves to the next, wrapping
    /// around (A → B → C → A). Default components come first, then packs in
    /// load order.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::{Catalog, Kind};
    ///
    /// let catalog = Catalog::default();
    /// assert_eq!(catalog.shortcut_cycle("A"), [Kind::AND]);
    /// assert_eq!(catalog.shortcut_cycle("a"), [Kind::AND]);
    /// assert_eq!(catalog.shortcut_cycle("Shift+A"), [Kind::NAND]);
    /// assert!(catalog.shortcut_cycle("").is_empty());
    /// ```
    pub fn shortcut_cycle(&self, shortcut: &str) -> Vec<Kind> {
        if shortcut.is_empty() {
            return Vec::new();
        }
        self.library()
            .filter(|kind| kind.shortcut.eq_ignore_ascii_case(shortcut))
            .collect()
    }

    /// Identifier → component map used to resolve document IDs.
    pub(crate) fn scope(&self) -> HashMap<String, Kind> {
        self.packs
            .iter()
            .flat_map(|pack| pack.kinds.iter().copied())
            .filter(|kind| !kind.is_default())
            .map(|kind| (kind.id.to_owned(), kind))
            .collect()
    }
}
