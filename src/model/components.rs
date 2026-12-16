//! Component identity and metadata shared by the model, library, and shortcuts.
use serde::{Deserialize, Serialize};

/// Persisted component kind, also used to select default ports and symbol geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Named input terminal.
    Input,
    /// Named output terminal.
    Output,
    /// AND gate.
    And,
    /// OR gate.
    Or,
    /// Unary inverter gate.
    Not,
    /// AND gate with output inversion.
    Nand,
    /// OR gate with output inversion.
    Nor,
    /// Exclusive-OR gate.
    Xor,
    /// Exclusive-OR gate with output inversion.
    Xnor,
    /// Unary buffer gate.
    Buffer,
    /// Constant-one source symbol.
    High,
    /// Constant-zero source symbol.
    Low,
    /// Multiplexer with configurable selector width.
    Mux,
    /// Half-adder component with sum and carry outputs.
    HalfAdder,
    /// Full-adder component with carry input, sum and carry outputs.
    FullAdder,
    /// D-flip-flop or register-bank symbol with D, CLK, RST and Q ports.
    Register,
    /// Custom component with configurable input/output ports.
    Module,
    /// Persistent zero-size connection joint inserted directly on wires.
    Joint,
}
/// Component-library category; grouping is independent of catalog array positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// Body outline family shared by a gate and its output-inverted partner.
///
/// Rendering matches on the shape rather than on individual [`Kind`]s, so a
/// new gate kind only needs a catalog entry naming its shape.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
/// rule, so a new kind only states its rule in [`Kind::definition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ports {
    /// Input and output counts always equal the catalog defaults.
    Fixed,
    /// Configurable input count; the output count is the catalog default.
    Inputs(PortRange),
    /// Selector width in bits: `2^bits` data inputs followed by `bits` selector
    /// inputs (S0 least significant) and the catalog default outputs.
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
}

/// Add a component's presentation, category and default ports in one place.
#[derive(Debug, Clone, Copy)]
pub struct ComponentDefinition {
    /// Plain display name used by menus and initial component labels.
    pub name: &'static str,
    /// Keyboard placement shortcut, such as `Shift+A`, or an empty string for joints.
    pub shortcut: &'static str,
    /// Library category and broad symbol capability group.
    pub group: ComponentGroup,
    /// Default number of zero-based input ports.
    pub inputs: usize,
    /// Default number of zero-based output ports.
    pub outputs: usize,
    /// Supported input/output counts; the defaults above must satisfy this rule.
    pub ports: Ports,
    /// Body and pin arrangement; defaults from the group unless overridden.
    pub layout: BodyLayout,
    /// Short symbol caption drawn inside the body, such as `HA` or `1`.
    pub caption: Option<&'static str>,
    /// Fixed default names for the first input pins; later pins use `A`, `B`, ….
    /// Selector and register kinds derive their names from their [`Ports`] rule.
    pub input_names: &'static [&'static str],
    /// Fixed default names for the first output pins; later pins use `Y_0`, ….
    pub output_names: &'static [&'static str],
    /// Whether users may rename individual pins (stored as node pin names).
    pub renamable_pins: bool,
    /// Gate symbol description; `Some` exactly for kinds in [`ComponentGroup::Gates`].
    pub gate: Option<Gate>,
}
impl ComponentDefinition {
    const fn new(
        name: &'static str,
        shortcut: &'static str,
        group: ComponentGroup,
        inputs: usize,
        outputs: usize,
    ) -> Self {
        Self {
            name,
            shortcut,
            group,
            inputs,
            outputs,
            ports: Ports::Fixed,
            layout: match group {
                ComponentGroup::Terminals | ComponentGroup::Sources => BodyLayout::Terminal,
                ComponentGroup::Gates => BodyLayout::Gate,
                ComponentGroup::Modules => BodyLayout::Block,
                ComponentGroup::Internal => BodyLayout::Joint,
            },
            caption: None,
            input_names: &[],
            output_names: &[],
            renamable_pins: false,
            gate: None,
        }
    }
    const fn caption(mut self, caption: &'static str) -> Self {
        self.caption = Some(caption);
        self
    }
    const fn pin_names(
        mut self,
        inputs: &'static [&'static str],
        outputs: &'static [&'static str],
    ) -> Self {
        self.input_names = inputs;
        self.output_names = outputs;
        self
    }
    const fn renamable_pins(mut self) -> Self {
        self.renamable_pins = true;
        self
    }
    const fn layout(mut self, layout: BodyLayout) -> Self {
        self.layout = layout;
        self
    }
    const fn gate(
        name: &'static str,
        shortcut: &'static str,
        inputs: usize,
        shape: GateShape,
        inverted: bool,
    ) -> Self {
        let mut definition = Self::new(name, shortcut, ComponentGroup::Gates, inputs, 1);
        definition.gate = Some(Gate { shape, inverted });
        definition
    }
    const fn ports(mut self, ports: Ports) -> Self {
        self.ports = ports;
        self
    }
}

impl Kind {
    /// Components offered in the library; joints are inserted directly on wires.
    pub const ALL: [Self; 17] = [
        Self::Input,
        Self::Output,
        Self::And,
        Self::Or,
        Self::Not,
        Self::Nand,
        Self::Nor,
        Self::Xor,
        Self::Xnor,
        Self::Buffer,
        Self::High,
        Self::Low,
        Self::Mux,
        Self::HalfAdder,
        Self::FullAdder,
        Self::Register,
        Self::Module,
    ];
    /// Return the shared metadata used by constructors, library groups and shortcuts.
    pub const fn definition(self) -> ComponentDefinition {
        use ComponentGroup::*;
        const GATE_INPUTS: Ports = Ports::Inputs(PortRange::new(2, 6));
        match self {
            Self::Input => ComponentDefinition::new("Input", "I", Terminals, 0, 1),
            Self::Output => ComponentDefinition::new("Output", "O", Terminals, 1, 0),
            Self::And => {
                ComponentDefinition::gate("AND", "A", 2, GateShape::And, false).ports(GATE_INPUTS)
            }
            Self::Or => {
                ComponentDefinition::gate("OR", "R", 2, GateShape::Or, false).ports(GATE_INPUTS)
            }
            Self::Not => ComponentDefinition::gate("NOT", "N", 1, GateShape::Buffer, true),
            Self::Nand => ComponentDefinition::gate("NAND", "Shift+A", 2, GateShape::And, true)
                .ports(GATE_INPUTS),
            Self::Nor => ComponentDefinition::gate("NOR", "Shift+R", 2, GateShape::Or, true)
                .ports(GATE_INPUTS),
            Self::Xor => ComponentDefinition::gate("XOR", "X", 2, GateShape::Xor, false),
            Self::Xnor => ComponentDefinition::gate("XNOR", "Shift+E", 2, GateShape::Xor, true)
                .ports(GATE_INPUTS),
            Self::Buffer => ComponentDefinition::gate("Buffer", "B", 1, GateShape::Buffer, false),
            Self::High => ComponentDefinition::new("Constant 1", "1", Sources, 0, 1).caption("1"),
            Self::Low => ComponentDefinition::new("Constant 0", "0", Sources, 0, 1).caption("0"),
            Self::Mux => ComponentDefinition::new("Multiplexer", "M", Modules, 3, 1)
                .ports(Ports::Selector {
                    bits: PortRange::new(1, 3),
                })
                .caption("MUX"),
            Self::HalfAdder => ComponentDefinition::new("Half adder", "H", Modules, 2, 2)
                .caption("HA")
                .pin_names(&[], &["Sum", "C_{out}"]),
            Self::FullAdder => ComponentDefinition::new("Full adder", "Shift+H", Modules, 3, 2)
                .caption("FA")
                .pin_names(&["A", "B", "C_{in}"], &["Sum", "C_{out}"]),
            Self::Register => ComponentDefinition::new("D-flip-flop", "Shift+D", Modules, 4, 2)
                .ports(Ports::Register {
                    bits: PortRange::new(1, 8),
                })
                .layout(BodyLayout::Register)
                .caption("DFF"),
            Self::Module => ComponentDefinition::new("Custom module", "U", Modules, 2, 1)
                .ports(Ports::Module {
                    inputs: PortRange::new(2, 6),
                    outputs: PortRange::new(1, 4),
                })
                .caption("f")
                .renamable_pins(),
            Self::Joint => ComponentDefinition::new("Joint", "", Internal, 1, 1),
        }
    }
    /// Return the plain catalog name without instance numbering.
    pub const fn name(self) -> &'static str {
        self.definition().name
    }
    /// Return the placement shortcut shown by the library and used by keyboard dispatch.
    pub const fn shortcut(self) -> &'static str {
        self.definition().shortcut
    }
    /// Whether this kind belongs to the multiport module-symbol category.
    pub fn module(self) -> bool {
        self.definition().group == ComponentGroup::Modules
    }
    /// Whether this kind is a logic gate supporting gate-style inversion annotations.
    pub const fn gate(self) -> bool {
        self.definition().gate.is_some()
    }
    /// Return the gate symbol description, or `None` for non-gate components.
    pub const fn gate_symbol(self) -> Option<Gate> {
        self.definition().gate
    }
    /// Whether this kind draws an output inversion bubble (NOT, NAND, NOR, XNOR).
    pub const fn inverted_output(self) -> bool {
        matches!(self.definition().gate, Some(Gate { inverted: true, .. }))
    }
    /// Return the gate kind with the same body shape and the requested output
    /// inversion, such as AND → NAND. Returns `None` for non-gate kinds.
    ///
    /// # Examples
    ///
    /// ```
    /// use fleece::model::Kind;
    ///
    /// assert_eq!(Kind::And.with_output_inversion(true), Some(Kind::Nand));
    /// assert_eq!(Kind::Not.with_output_inversion(false), Some(Kind::Buffer));
    /// assert_eq!(Kind::Xor.with_output_inversion(false), Some(Kind::Xor));
    /// assert_eq!(Kind::Mux.with_output_inversion(true), None);
    /// ```
    pub fn with_output_inversion(self, inverted: bool) -> Option<Self> {
        let shape = self.gate_symbol()?.shape;
        Self::ALL
            .into_iter()
            .find(|kind| kind.gate_symbol() == Some(Gate { shape, inverted }))
    }
    /// Return the rule for this kind's supported input and output counts.
    pub const fn ports(self) -> Ports {
        self.definition().ports
    }
    /// Return the body and pin arrangement used by both geometry flavors.
    pub const fn layout(self) -> BodyLayout {
        self.definition().layout
    }
    /// Return the short caption drawn inside the symbol body, if any.
    pub const fn caption(self) -> Option<&'static str> {
        self.definition().caption
    }
    /// Whether users may rename this kind's pins with [`crate::model::Node::set_port_name`].
    pub const fn renamable_pins(self) -> bool {
        self.definition().renamable_pins
    }
    /// Whether the component input count can be configured directly.
    pub const fn variable_inputs(self) -> bool {
        self.ports().input_range().is_some()
    }
    /// Check input/output counts against this kind's [`Ports`] rule.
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
    /// assert!(Kind::And.validate_ports(6, 1).is_ok());
    /// assert!(Kind::And.validate_ports(7, 1).is_err());
    /// assert!(Kind::Xor.validate_ports(3, 1).is_err());
    /// assert!(Kind::Mux.validate_ports(6, 1).is_ok()); // 4 data + 2 selectors
    /// assert!(Kind::Register.validate_ports(5, 3).is_ok()); // 3 D + CLK + RST
    /// ```
    pub fn validate_ports(self, inputs: usize, outputs: usize) -> Result<(), String> {
        let definition = self.definition();
        let name = definition.name;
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
                    let (last, rest) = totals.split_last().expect("selector ranges are nonempty");
                    let totals = if rest.is_empty() {
                        last.clone()
                    } else {
                        format!("{} or {last}", rest.join(", "))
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
    /// Whether placement uses the library's gate-input preference.
    /// XOR and unary gates have fixed input counts.
    pub fn configurable_gate_inputs(self) -> bool {
        self.gate() && self.variable_inputs()
    }
}
