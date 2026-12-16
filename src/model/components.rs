//! Component identity and metadata shared by the model, library, and shortcuts.
//!
//! Every component, including the built-ins, is described by a
//! [`ComponentDefinition`] parsed from TOML. The default pack is embedded from
//! `components/default/` and always occupies the first registry slots, which
//! gives it the [`Kind::AND`]-style constants. Components from other packs, or
//! embedded in documents, are registered at load time with [`Kind::register`].
//!
//! A [`Kind`] is a small copyable handle into an append-only registry of
//! definitions. Registering a definition equal to one already present returns
//! the existing handle, so repeated pack reloads do not grow the registry.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Pack name of the built-in components; their IDs are not pack-qualified.
pub const DEFAULT_PACK: &str = "default";
/// Current supported version of a component definition file.
pub const COMPONENT_VERSION: u32 = 1;
/// Largest number of input or output pins a component definition may declare.
pub const MAX_COMPONENT_PINS: usize = 26;
/// Maximum number of characters in a component ID within its pack.
pub const MAX_COMPONENT_ID: usize = 64;
/// Maximum number of characters in a component caption.
pub const MAX_CAPTION: usize = 12;

/// Embedded default pack files in registry order; see the `Kind` constants.
const DEFAULT_FILES: [(&str, &str); 18] = [
    (
        "input.toml",
        include_str!("../../components/default/input.toml"),
    ),
    (
        "output.toml",
        include_str!("../../components/default/output.toml"),
    ),
    (
        "and.toml",
        include_str!("../../components/default/and.toml"),
    ),
    ("or.toml", include_str!("../../components/default/or.toml")),
    (
        "not.toml",
        include_str!("../../components/default/not.toml"),
    ),
    (
        "nand.toml",
        include_str!("../../components/default/nand.toml"),
    ),
    (
        "nor.toml",
        include_str!("../../components/default/nor.toml"),
    ),
    (
        "xor.toml",
        include_str!("../../components/default/xor.toml"),
    ),
    (
        "xnor.toml",
        include_str!("../../components/default/xnor.toml"),
    ),
    (
        "buffer.toml",
        include_str!("../../components/default/buffer.toml"),
    ),
    (
        "high.toml",
        include_str!("../../components/default/high.toml"),
    ),
    (
        "low.toml",
        include_str!("../../components/default/low.toml"),
    ),
    (
        "mux.toml",
        include_str!("../../components/default/mux.toml"),
    ),
    (
        "half_adder.toml",
        include_str!("../../components/default/half_adder.toml"),
    ),
    (
        "full_adder.toml",
        include_str!("../../components/default/full_adder.toml"),
    ),
    (
        "register.toml",
        include_str!("../../components/default/register.toml"),
    ),
    (
        "module.toml",
        include_str!("../../components/default/module.toml"),
    ),
    (
        "joint.toml",
        include_str!("../../components/default/joint.toml"),
    ),
];
/// Embedded default pack lock file listing exactly [`DEFAULT_FILES`].
const DEFAULT_LOCK: &str = include_str!("../../components/default/component.lock.toml");

/// Return the embedded default pack as `(file name, TOML text)` pairs, followed
/// by its lock file as [`LOCK_FILE`]. Hosts install these as a read-only reference copy.
pub fn default_pack_files() -> impl Iterator<Item = (&'static str, &'static str)> {
    DEFAULT_FILES
        .into_iter()
        .chain(std::iter::once((LOCK_FILE, DEFAULT_LOCK)))
}

/// File name of the optional list of components a pack provides.
pub const LOCK_FILE: &str = "component.lock.toml";

/// Persisted component identity: a copyable handle to a registered [`ComponentDefinition`].
///
/// Documents store the definition's ID (`kind = "nand"`, or `"pack/name"` for
/// pack components). Default components have associated constants.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kind(u32);

/// Component-library category; grouping is independent of catalog array positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentGroup {
    /// Named input/output terminals.
    Terminals,
    /// Logic gate symbols.
    Gates,
    /// Constant source symbols.
    Sources,
    /// Multiplexers, adders, registers and custom modules.
    Modules,
    /// Internal items such as joints, omitted from component placement menus.
    Internal,
}
impl ComponentGroup {
    /// Visible library categories in display order.
    pub const LIBRARY: [Self; 4] = [Self::Terminals, Self::Gates, Self::Sources, Self::Modules];
    /// Return the heading shown above this category in the component panel.
    pub fn title(self) -> &'static str {
        match self {
            Self::Terminals => "TERMINALS",
            Self::Gates => "LOGIC GATES",
            Self::Sources => "SOURCES",
            Self::Modules => "MODULES",
            Self::Internal => "INTERNAL",
        }
    }
}

/// Built-in symbol a component is drawn with. Pack components choose from
/// these shapes; `input`, `output` and `joint` are reserved for the default pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Symbol {
    /// Named input terminal drawn as a wire stub (default pack only).
    Input,
    /// Named output terminal drawn as a wire stub (default pack only).
    Output,
    /// Zero-size wire joint (default pack only).
    Joint,
    /// Small box with a centered caption, such as a constant source.
    Terminal,
    /// AND gate outline.
    And,
    /// OR gate outline.
    Or,
    /// XOR gate outline.
    Xor,
    /// Buffer triangle.
    Buffer,
    /// Rectangular multiport block with pin names.
    Block,
    /// Multiplexer trapezoid; requires a [`Ports::Selector`] rule.
    Mux,
    /// Register block with D/Q rows, CLK and RST; requires a [`Ports::Register`] rule.
    Register,
}
impl Symbol {
    /// Whether only the default pack may use this symbol.
    pub const fn reserved(self) -> bool {
        matches!(self, Self::Input | Self::Output | Self::Joint)
    }
    /// Gate outline family, or `None` for non-gate symbols.
    pub const fn gate_shape(self) -> Option<GateShape> {
        match self {
            Self::And => Some(GateShape::And),
            Self::Or => Some(GateShape::Or),
            Self::Xor => Some(GateShape::Xor),
            Self::Buffer => Some(GateShape::Buffer),
            _ => None,
        }
    }
    /// Body and pin arrangement used by both geometry flavors.
    pub const fn layout(self) -> BodyLayout {
        match self {
            Self::Joint => BodyLayout::Joint,
            Self::Input | Self::Output | Self::Terminal => BodyLayout::Terminal,
            Self::And | Self::Or | Self::Xor | Self::Buffer => BodyLayout::Gate,
            Self::Block | Self::Mux => BodyLayout::Block,
            Self::Register => BodyLayout::Register,
        }
    }
}

/// Body outline family shared by a gate and its output-inverted partner.
///
/// Rendering matches on the shape rather than on individual [`Kind`]s, so a
/// new gate kind only needs a definition naming its symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateShape {
    /// Flat back with a semicircular front (AND, NAND).
    And,
    /// Concave back with a pointed front (OR, NOR).
    Or,
    /// OR outline with an additional back curve (XOR, XNOR).
    Xor,
    /// Triangle (buffer, NOT).
    Buffer,
}
impl GateShape {
    /// Whether input leads end on a concave back curve instead of a flat edge.
    pub const fn curved_back(self) -> bool {
        matches!(self, Self::Or | Self::Xor)
    }
}

/// Gate symbol description: its body shape and whether its output is inverted.
///
/// Output inversion is part of the persisted kind (for example NAND is the
/// inverted [`GateShape::And`]); input inversion is stored per node instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
    /// Body outline family.
    pub shape: GateShape,
    /// Whether the symbol draws an output inversion bubble.
    pub inverted: bool,
}

/// Body and pin arrangement shared by the editor and export geometry.
///
/// Each layout has interactive and export proportions; a new kind that fits an
/// existing layout needs no geometry code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyLayout {
    /// Zero-size connection point whose pins coincide with its position.
    Joint,
    /// Fixed-size terminal or constant source with evenly spaced pins.
    Terminal,
    /// Gate body whose height grows with its input count.
    Gate,
    /// Rectangular multiport block that widens to fit its pin names.
    Block,
    /// Register block: D/Q rows per bit with CLK and RST near the bottom.
    Register,
}

/// Inclusive range of supported pin or bit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortRange {
    /// Smallest supported count.
    pub min: usize,
    /// Largest supported count.
    pub max: usize,
}
impl PortRange {
    /// Construct a range from `min` through `max`, inclusive.
    pub const fn new(min: usize, max: usize) -> Self {
        Self { min, max }
    }
    /// Whether `count` lies within the range.
    pub const fn contains(self, count: usize) -> bool {
        self.min <= count && count <= self.max
    }
    /// Return the equivalent standard range, for sliders and iteration.
    pub const fn range(self) -> std::ops::RangeInclusive<usize> {
        self.min..=self.max
    }
}

/// Rule for the input and output counts a component kind supports.
///
/// Validation, the inspector's width controls and resize helpers all read this
/// rule, so a new kind only states its rule in its definition. In TOML the
/// variant is named by `rule`, for example `{ rule = "inputs", min = 2, max = 6 }`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Ports {
    /// Input and output counts always equal the definition defaults.
    #[default]
    Fixed,
    /// Configurable input count; the output count is the definition default.
    Inputs(PortRange),
    /// Selector width in bits: `2^bits` data inputs followed by `bits` selector
    /// inputs (S0 least significant) and the definition default outputs.
    Selector {
        /// Supported selector widths.
        bits: PortRange,
    },
    /// Data width in bits: `bits` D inputs followed by CLK and RST, and `bits` Q outputs.
    Register {
        /// Supported data widths.
        bits: PortRange,
    },
    /// Independently configurable input and output counts.
    Module {
        /// Supported input counts.
        inputs: PortRange,
        /// Supported output counts.
        outputs: PortRange,
    },
}
impl Ports {
    /// Configurable input-count range, for kinds whose inputs are set directly.
    pub const fn input_range(self) -> Option<PortRange> {
        match self {
            Self::Inputs(range) | Self::Module { inputs: range, .. } => Some(range),
            _ => None,
        }
    }
    /// Configurable output-count range, for kinds whose outputs are set directly.
    pub const fn output_range(self) -> Option<PortRange> {
        match self {
            Self::Module { outputs, .. } => Some(outputs),
            _ => None,
        }
    }
    /// Largest possible input and output counts under this rule, given the defaults.
    fn max_counts(self, inputs: usize, outputs: usize) -> (usize, usize) {
        match self {
            Self::Fixed => (inputs, outputs),
            Self::Inputs(range) => (range.max, outputs),
            Self::Selector { bits } => ((1 << bits.max) + bits.max, outputs),
            Self::Register { bits } => (bits.max + 2, bits.max),
            Self::Module { inputs, outputs } => (inputs.max, outputs.max),
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// A component's presentation, category, ports and symbol, as stored in TOML.
///
/// Pack files hold one definition each, preceded by `component_version = 1`
/// (see [`ComponentDefinition::from_pack_toml`]). Documents embed the
/// definitions of non-default components they use under `[[circuit.components]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentDefinition {
    /// Identifier stored in documents: a bare ID such as `nand` for the default
    /// pack, otherwise `pack/name`.
    pub id: String,
    /// Plain display name used by menus and initial component labels.
    pub name: String,
    /// Keyboard placement shortcut, such as `A` or `Shift+A`; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shortcut: String,
    /// Library category.
    pub group: ComponentGroup,
    /// Built-in symbol the component is drawn with.
    pub symbol: Symbol,
    /// Whether a gate symbol draws an output inversion bubble.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverted: bool,
    /// Default number of zero-based input ports.
    pub inputs: usize,
    /// Default number of zero-based output ports.
    pub outputs: usize,
    /// Supported input/output counts; the defaults above must satisfy this rule.
    #[serde(default, skip_serializing_if = "is_fixed")]
    pub ports: Ports,
    /// Short symbol caption drawn inside the body, such as `HA` or `1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Fixed default names for the first input pins; later pins use `A`, `B`, ….
    /// Selector and register kinds derive their names from their [`Ports`] rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_names: Vec<String>,
    /// Fixed default names for the first output pins; later pins use `Y_0`, ….
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_names: Vec<String>,
    /// Whether users may rename individual pins (stored as node pin names).
    #[serde(default, skip_serializing_if = "is_false")]
    pub renamable_pins: bool,
}

fn is_fixed(ports: &Ports) -> bool {
    *ports == Ports::Fixed
}

/// Whether `id` is a valid pack or pack-local component name.
pub fn valid_component_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_COMPONENT_ID
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn printable(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// Whether `shortcut` is empty or one ASCII letter/digit, optionally prefixed by `Shift+`.
pub fn valid_shortcut(shortcut: &str) -> bool {
    let key = shortcut.strip_prefix("Shift+").unwrap_or(shortcut);
    shortcut.is_empty() || (key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()))
}

impl ComponentDefinition {
    /// Pack this definition belongs to: the prefix of a qualified ID, or [`DEFAULT_PACK`].
    pub fn pack(&self) -> &str {
        self.id
            .split_once('/')
            .map_or(DEFAULT_PACK, |(pack, _)| pack)
    }
    /// ID within its pack, without the pack prefix.
    pub fn local_id(&self) -> &str {
        self.id.split_once('/').map_or(&self.id, |(_, id)| id)
    }
    /// Gate symbol description, or `None` for non-gate symbols.
    pub fn gate(&self) -> Option<Gate> {
        self.symbol.gate_shape().map(|shape| Gate {
            shape,
            inverted: self.inverted,
        })
    }

    /// Body and pin arrangement used by both geometry flavors.
    pub fn layout(&self) -> BodyLayout {
        self.symbol.layout()
    }
    /// Whether this component belongs to the multiport module category.
    pub fn module(&self) -> bool {
        self.group == ComponentGroup::Modules
    }
    /// Whether the input count can be configured directly.
    pub fn variable_inputs(&self) -> bool {
        self.ports.input_range().is_some()
    }
    /// Whether placement uses the library's gate-input preference.
    /// XOR and unary gates have fixed input counts.
    pub fn configurable_gate_inputs(&self) -> bool {
        self.gate().is_some() && self.variable_inputs()
    }
    /// Check input/output counts against this component's [`Ports`] rule.
    ///
    /// # Errors
    ///
    /// Returns a message naming the supported counts when either count is invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::Kind;
    ///
    /// assert!(Kind::AND.validate_ports(6, 1).is_ok());
    /// assert!(Kind::AND.validate_ports(7, 1).is_err());
    /// assert!(Kind::XOR.validate_ports(3, 1).is_err());
    /// assert!(Kind::MUX.validate_ports(6, 1).is_ok()); // 4 data + 2 selectors
    /// assert!(Kind::REGISTER.validate_ports(5, 3).is_ok()); // 3 D + CLK + RST
    /// ```
    pub fn validate_ports(&self, inputs: usize, outputs: usize) -> Result<(), String> {
        validate_counts(self, inputs, outputs)
    }

    /// Parse one pack component file and qualify its ID with `pack`.
    ///
    /// The file must start with `component_version = 1` and contain a pack-local
    /// `id`. Default-pack IDs stay bare; other packs produce `pack/id`.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed TOML, unknown fields, unsupported versions,
    /// a qualified ID in the file, or a definition rejected by [`Self::validate`].
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::ComponentDefinition;
    ///
    /// let text = r#"
    /// component_version = 1
    /// id = "alu"
    /// name = "ALU"
    /// group = "modules"
    /// symbol = "block"
    /// inputs = 3
    /// outputs = 2
    /// caption = "ALU"
    /// "#;
    /// let definition = ComponentDefinition::from_pack_toml(text, "cpu").unwrap();
    /// assert_eq!(definition.id, "cpu/alu");
    /// ```
    pub fn from_pack_toml(text: &str, pack: &str) -> Result<Self, String> {
        let mut table: toml::Table =
            toml::from_str(text).map_err(|e| format!("Invalid component TOML: {e}"))?;
        match table.remove("component_version") {
            Some(toml::Value::Integer(version)) if version == i64::from(COMPONENT_VERSION) => {}
            Some(_) => return Err("Unsupported component_version; expected 1.".into()),
            None => return Err("Component files require component_version = 1.".into()),
        }
        let mut definition: Self = table
            .try_into()
            .map_err(|e| format!("Invalid component definition: {e}"))?;
        if !valid_component_id(&definition.id) {
            return Err(format!(
                "Component IDs use 1–{MAX_COMPONENT_ID} lowercase letters, digits, '_' or '-'."
            ));
        }
        if pack != DEFAULT_PACK {
            definition.id = format!("{pack}/{}", definition.id);
        }
        definition.validate()?;
        Ok(definition)
    }

    /// Serialize as a pack component file with a pack-local ID.
    ///
    /// # Errors
    ///
    /// Returns validation or serialization errors.
    pub fn to_pack_toml(&self) -> Result<String, String> {
        self.validate()?;
        let mut local = self.clone();
        local.id = self.local_id().into();
        let body = toml::to_string_pretty(&local).map_err(|e| e.to_string())?;
        Ok(format!("component_version = {COMPONENT_VERSION}\n{body}"))
    }

    /// Check the definition's internal consistency.
    ///
    /// # Errors
    ///
    /// Returns an actionable message when the ID, text, shortcut, symbol, group,
    /// port rule, default counts or pin names are invalid. Reserved symbols and the
    /// internal group are accepted only for the default pack.
    pub fn validate(&self) -> Result<(), String> {
        let id_ok = match self.id.split_once('/') {
            Some((pack, id)) => {
                pack != DEFAULT_PACK && valid_component_id(pack) && valid_component_id(id)
            }
            None => valid_component_id(&self.id),
        };
        if !id_ok {
            return Err(format!("Invalid component ID '{}'.", self.id));
        }
        let name = &self.name;
        if name.trim().is_empty() || !printable(name, 80) {
            return Err("Component names need 1–80 printable characters.".into());
        }
        if !valid_shortcut(&self.shortcut) {
            return Err(format!(
                "{name}: shortcuts are one letter or digit, optionally prefixed by Shift+."
            ));
        }
        let default_pack = self.pack() == DEFAULT_PACK;
        if !default_pack && (self.symbol.reserved() || self.group == ComponentGroup::Internal) {
            return Err(format!(
                "{name}: input, output and joint symbols and the internal group are reserved for the default pack."
            ));
        }
        if (self.group == ComponentGroup::Gates) != self.symbol.gate_shape().is_some() {
            return Err(format!(
                "{name}: gate symbols (and, or, xor, buffer) belong to the gates group, and only there."
            ));
        }
        if self.inverted && self.symbol.gate_shape().is_none() {
            return Err(format!("{name}: only gate symbols can be inverted."));
        }
        let range_ok = |range: PortRange, min: usize, max: usize| {
            min <= range.min && range.min <= range.max && range.max <= max
        };
        let rule_ok = match (self.symbol, self.ports) {
            (Symbol::Mux, Ports::Selector { bits }) => range_ok(bits, 1, 4),
            (Symbol::Register, Ports::Register { bits }) => range_ok(bits, 1, 16),
            (Symbol::Mux, _) | (Symbol::Register, _) => false,
            (_, Ports::Selector { .. } | Ports::Register { .. }) => false,
            (Symbol::Block, Ports::Module { inputs, outputs }) => {
                range_ok(inputs, 0, MAX_COMPONENT_PINS) && range_ok(outputs, 0, MAX_COMPONENT_PINS)
            }
            (_, Ports::Module { .. }) => false,
            (_, Ports::Inputs(range)) => range_ok(range, 1, MAX_COMPONENT_PINS),
            (_, Ports::Fixed) => {
                self.inputs <= MAX_COMPONENT_PINS && self.outputs <= MAX_COMPONENT_PINS
            }
        };
        if !rule_ok {
            return Err(format!(
                "{name}: the port rule does not suit the {:?} symbol or exceeds its limits (mux symbols need a 1–4 bit selector rule, register symbols a 1–16 bit register rule, module rules a block symbol, and at most {MAX_COMPONENT_PINS} pins).",
                self.symbol
            ));
        }
        let joint_ok = self.symbol != Symbol::Joint || (self.inputs, self.outputs) == (1, 1);
        if !joint_ok || (self.symbol.gate_shape().is_some() && self.outputs != 1) {
            return Err(format!(
                "{name}: gates need exactly one output and joints one input and output."
            ));
        }
        validate_counts(self, self.inputs, self.outputs)
            .map_err(|error| format!("Default ports: {error}"))?;
        if let Some(caption) = &self.caption
            && !printable(caption, MAX_CAPTION)
        {
            return Err(format!(
                "{name}: captions need at most {MAX_CAPTION} printable characters."
            ));
        }
        let (max_inputs, max_outputs) = self.ports.max_counts(self.inputs, self.outputs);
        let names_ok = |names: &[String], max: usize| {
            names.len() <= max && names.iter().all(|n| printable(n, super::MAX_PIN_NAME))
        };
        if !names_ok(&self.input_names, max_inputs) || !names_ok(&self.output_names, max_outputs) {
            return Err(format!(
                "{name}: default pin names need at most {} printable characters and one name per available pin.",
                super::MAX_PIN_NAME
            ));
        }
        if self.renamable_pins && self.symbol != Symbol::Block {
            return Err(format!(
                "{name}: only block symbols support renamable pins."
            ));
        }
        Ok(())
    }
}

/// Check counts against a definition's [`Ports`] rule; see [`ComponentDefinition::validate_ports`].
fn validate_counts(
    definition: &ComponentDefinition,
    inputs: usize,
    outputs: usize,
) -> Result<(), String> {
    let name = &definition.name;
    let exactly = |count: usize, pin: &str| match count {
        0 => format!("{name} blocks have no {pin}s."),
        1 => format!("{name} blocks require exactly one {pin}."),
        n => format!("{name} blocks require exactly {n} {pin}s."),
    };
    let between = |range: PortRange, pin: &str| {
        format!("{name} blocks need {}–{} {pin}s.", range.min, range.max)
    };
    match definition.ports {
        Ports::Register { bits } => {
            if !bits.contains(outputs) || inputs != outputs + 2 {
                return Err(format!(
                    "{name} blocks require {}–{} bits, one D input per bit, followed by CLK and RST inputs.",
                    bits.min, bits.max
                ));
            }
            return Ok(());
        }
        Ports::Selector { bits } => {
            if !bits.range().any(|bits| inputs == (1 << bits) + bits) {
                let totals: Vec<_> = bits
                    .range()
                    .map(|bits| ((1 << bits) + bits).to_string())
                    .collect();
                let totals = match totals.split_last() {
                    Some((last, [])) => last.clone(),
                    Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
                    None => String::new(),
                };
                return Err(format!(
                    "{name} blocks require {}–{} selection bits ({totals} total input pins).",
                    bits.min, bits.max
                ));
            }
        }
        ports => match ports.input_range() {
            Some(range) if !range.contains(inputs) => return Err(between(range, "input")),
            None if inputs != definition.inputs => {
                return Err(exactly(definition.inputs, "input"));
            }
            _ => {}
        },
    }
    match definition.ports.output_range() {
        Some(range) if !range.contains(outputs) => Err(between(range, "output")),
        None if outputs != definition.outputs => Err(exactly(definition.outputs, "output")),
        _ => Ok(()),
    }
}

/// Default definitions, parsed once from the embedded pack in [`DEFAULT_FILES`] order.
fn defaults() -> &'static [&'static ComponentDefinition] {
    static DEFAULTS: OnceLock<Vec<&'static ComponentDefinition>> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        DEFAULT_FILES
            .iter()
            .map(|(file, text)| {
                let definition = ComponentDefinition::from_pack_toml(text, DEFAULT_PACK)
                    .unwrap_or_else(|error| panic!("embedded component {file}: {error}"));
                &*Box::leak(Box::new(definition))
            })
            .collect()
    })
}

/// Registered non-default definitions; [`Kind`] indexes past the defaults.
///
/// Definitions are leaked so handles stay `Copy` and lookups return `'static`
/// references. Equal definitions are shared, so growth is bounded by the number
/// of distinct definitions a session encounters.
fn extras() -> &'static RwLock<Vec<&'static ComponentDefinition>> {
    static EXTRAS: RwLock<Vec<&'static ComponentDefinition>> = RwLock::new(Vec::new());
    &EXTRAS
}

thread_local! {
    /// Non-default IDs that may be resolved while deserializing a document.
    static SCOPE: RefCell<Option<HashMap<String, Kind>>> = const { RefCell::new(None) };
}

/// Run `f` with `scope` resolving non-default component IDs during deserialization.
pub(crate) fn with_scope<R>(scope: HashMap<String, Kind>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<HashMap<String, Kind>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPE.with(|cell| *cell.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(SCOPE.with(|cell| cell.borrow_mut().replace(scope)));
    f()
}

impl Kind {
    /// Named input terminal.
    pub const INPUT: Self = Self(0);
    /// Named output terminal.
    pub const OUTPUT: Self = Self(1);
    /// AND gate.
    pub const AND: Self = Self(2);
    /// OR gate.
    pub const OR: Self = Self(3);
    /// Unary inverter gate.
    pub const NOT: Self = Self(4);
    /// AND gate with output inversion.
    pub const NAND: Self = Self(5);
    /// OR gate with output inversion.
    pub const NOR: Self = Self(6);
    /// Exclusive-OR gate.
    pub const XOR: Self = Self(7);
    /// Exclusive-OR gate with output inversion.
    pub const XNOR: Self = Self(8);
    /// Unary buffer gate.
    pub const BUFFER: Self = Self(9);
    /// Constant-one source symbol.
    pub const HIGH: Self = Self(10);
    /// Constant-zero source symbol.
    pub const LOW: Self = Self(11);
    /// Multiplexer with configurable selector width.
    pub const MUX: Self = Self(12);
    /// Half-adder component with sum and carry outputs.
    pub const HALF_ADDER: Self = Self(13);
    /// Full-adder component with carry input, sum and carry outputs.
    pub const FULL_ADDER: Self = Self(14);
    /// D-flip-flop or register-bank symbol with D, CLK, RST and Q ports.
    pub const REGISTER: Self = Self(15);
    /// Custom component with configurable input/output ports.
    pub const MODULE: Self = Self(16);
    /// Persistent zero-size connection joint inserted directly on wires.
    pub const JOINT: Self = Self(17);

    /// Every default-pack component in pack order, including the internal joint.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::Kind;
    ///
    /// assert_eq!(Kind::defaults().next(), Some(Kind::INPUT));
    /// assert!(Kind::defaults().any(|kind| kind == Kind::JOINT));
    /// ```
    pub fn defaults() -> impl Iterator<Item = Self> {
        (0..defaults().len()).map(|index| Self(index as u32))
    }

    /// Register a non-default definition, returning the existing handle when an
    /// equal definition is already registered.
    ///
    /// # Errors
    ///
    /// Returns an error when the definition is invalid, uses a default-pack ID,
    /// or the registry is full.
    pub fn register(definition: ComponentDefinition) -> Result<Self, String> {
        definition.validate()?;
        if definition.pack() == DEFAULT_PACK {
            return Err(format!(
                "'{}' is a default-pack ID; default components cannot be redefined.",
                definition.id
            ));
        }
        let offset = defaults().len();
        if let Some(index) = extras()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .position(|known| **known == definition)
        {
            return Ok(Self((offset + index) as u32));
        }
        let mut extras = extras()
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Another thread may have registered the same definition meanwhile.
        if let Some(index) = extras.iter().position(|known| **known == definition) {
            return Ok(Self((offset + index) as u32));
        }
        if extras.len() >= u16::MAX as usize {
            return Err("Too many distinct component definitions in this session.".into());
        }
        extras.push(Box::leak(Box::new(definition)));
        Ok(Self((offset + extras.len() - 1) as u32))
    }

    /// Find a default-pack component by its bare ID, such as `nand`.
    pub fn default_by_id(id: &str) -> Option<Self> {
        defaults()
            .iter()
            .position(|definition| definition.id == id)
            .map(|index| Self(index as u32))
    }

    /// Whether this kind comes from the always-loaded default pack.
    pub fn is_default(self) -> bool {
        (self.0 as usize) < defaults().len()
    }

    /// Return the shared metadata used by constructors, library groups and shortcuts.
    pub fn definition(self) -> &'static ComponentDefinition {
        let index = self.0 as usize;
        let defaults = defaults();
        if let Some(definition) = defaults.get(index) {
            return definition;
        }
        extras()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(index - defaults.len())
            .copied()
            .expect("kinds are only created by registration")
    }
    /// Return the gate kind from the same pack with the same body shape and the
    /// requested output inversion, such as AND → NAND. Returns `None` for
    /// non-gate kinds or when the pack has no such partner.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::Kind;
    ///
    /// assert_eq!(Kind::AND.with_output_inversion(true), Some(Kind::NAND));
    /// assert_eq!(Kind::NOT.with_output_inversion(false), Some(Kind::BUFFER));
    /// assert_eq!(Kind::XOR.with_output_inversion(false), Some(Kind::XOR));
    /// assert_eq!(Kind::MUX.with_output_inversion(true), None);
    /// ```
    pub fn with_output_inversion(self, inverted: bool) -> Option<Self> {
        let shape = self.gate()?.shape;
        let wanted = Some(Gate { shape, inverted });
        if self.gate() == wanted {
            return Some(self);
        }
        let pack = self.pack();
        let defaults = defaults();
        if pack == DEFAULT_PACK {
            return defaults
                .iter()
                .position(|definition| definition.gate() == wanted)
                .map(|index| Self(index as u32));
        }
        // Prefer the most recently registered partner from the same pack.
        let extras = extras()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        extras
            .iter()
            .rposition(|definition| definition.pack() == pack && definition.gate() == wanted)
            .map(|index| Self((defaults.len() + index) as u32))
    }
}

impl std::ops::Deref for Kind {
    type Target = ComponentDefinition;

    fn deref(&self) -> &ComponentDefinition {
        self.definition()
    }
}

impl std::fmt::Debug for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Kind({:?})", self.id)
    }
}

impl Serialize for Kind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.id)
    }
}

impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        if let Some(kind) = Self::default_by_id(&id) {
            return Ok(kind);
        }
        SCOPE
            .with(|scope| scope.borrow().as_ref().and_then(|scope| scope.get(&id).copied()))
            .ok_or_else(|| {
                serde::de::Error::custom(format!(
                    "unknown component '{id}': the document does not embed its definition and no loaded pack provides it"
                ))
            })
    }
}
