use fleece::{
    export::{self, ExportOptions},
    model::*,
};

fn component(id: &str, name: &str, extra: &str) -> String {
    format!(
        "component_version = 1\nid = \"{id}\"\nname = \"{name}\"\ngroup = \"modules\"\nsymbol = \"block\"\ninputs = 2\noutputs = 1\n{extra}"
    )
}

#[test]
fn embedded_default_pack_matches_its_lock_file_and_kind_constants() {
    let files: Vec<_> = default_pack_files().collect();
    let (lock_name, lock_text) = files.last().unwrap();
    assert_eq!(*lock_name, LOCK_FILE);
    let lock: PackLock = toml::from_str(lock_text).unwrap();
    let names: Vec<_> = files[..files.len() - 1]
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(lock.components, names);
    let kinds: Vec<Kind> = Kind::defaults().collect();
    assert_eq!(kinds.len(), files.len() - 1);
    assert_eq!(kinds.last(), Some(&Kind::JOINT));
    for (kind, (name, text)) in kinds.iter().zip(&files) {
        let definition = ComponentDefinition::from_pack_toml(text, DEFAULT_PACK).unwrap();
        assert_eq!(*kind.definition(), definition, "{name}");
        assert!(kind.is_default());
        assert_eq!(Kind::default_by_id(&kind.id), Some(*kind));
    }
    // The bundled reference copy in the repository is the embedded copy.
    for (name, text) in &files {
        let on_disk = std::fs::read_to_string(format!(
            "{}/components/default/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert_eq!(&on_disk, text, "{name}");
    }
}

#[test]
fn locked_packs_load_listed_files_and_ignore_strays() {
    let alu = component("alu", "ALU", "caption = \"ALU\"\n");
    let lock = "lock_version = 1\nname = \"CPU\"\ncomponents = [\"alu.toml\"]\n";
    let pack = ComponentPack::from_files(
        "cpu",
        [
            (LOCK_FILE, lock),
            ("alu.toml", alu.as_str()),
            ("stray.toml", alu.as_str()),
            ("notes.txt", "not toml"),
        ],
    )
    .unwrap();
    assert_eq!((pack.id.as_str(), pack.name.as_str()), ("cpu", "CPU"));
    assert_eq!(pack.kinds.len(), 1);
    assert_eq!(pack.kinds[0].id, "cpu/alu");
    assert!(!pack.kinds[0].is_default());
    assert!(pack.warnings[0].contains("stray.toml"));

    // A listed file that is missing or invalid fails the whole pack.
    let missing = ComponentPack::from_files("cpu", [(LOCK_FILE, lock)]).unwrap_err();
    assert!(missing.contains("missing"), "{missing}");
    let broken = component("alu", "ALU", "caption = \"far too long a caption\"\n");
    assert!(ComponentPack::from_files("cpu", [(LOCK_FILE, lock), ("alu.toml", &broken)]).is_err());
    let bad_lock = "lock_version = 2\ncomponents = []\n";
    assert!(ComponentPack::from_files("cpu", [(LOCK_FILE, bad_lock), ("alu.toml", &alu)]).is_err());
}

#[test]
fn unlocked_packs_load_every_component_file_and_report_invalid_ones() {
    let alu = component("alu", "ALU", "");
    let shifter = component("shifter", "Shifter", "");
    let invalid = component("bad", "Bad", "caption = \"far too long a caption\"\n");
    let pack = ComponentPack::from_files(
        "cpu",
        [
            ("alu.toml", alu.as_str()),
            ("shifter.toml", shifter.as_str()),
            ("bad.toml", invalid.as_str()),
            ("readme.toml", "title = \"not a component\"\n"),
        ],
    )
    .unwrap();
    let ids: Vec<_> = pack
        .kinds
        .iter()
        .map(|kind| kind.definition().id.as_str())
        .collect();
    assert_eq!(ids, ["cpu/alu", "cpu/shifter"]);
    assert_eq!(pack.name, "cpu");
    assert_eq!(pack.warnings.len(), 1);
    assert!(pack.warnings[0].contains("bad.toml"));

    let duplicate = component("alu", "Other ALU", "");
    assert!(
        ComponentPack::from_files("cpu", [("a.toml", alu.as_str()), ("b.toml", &duplicate)])
            .unwrap_err()
            .contains("share the ID")
    );
    assert!(ComponentPack::from_files("cpu", [("readme.toml", "x = 1\n")]).is_err());
    assert!(ComponentPack::from_files("default", [("alu.toml", alu.as_str())]).is_err());
    assert!(ComponentPack::from_files("Bad Name", [("alu.toml", alu.as_str())]).is_err());
}

#[test]
fn definitions_are_validated_and_reserved_symbols_stay_in_the_default_pack() {
    let reject = |body: &str| ComponentDefinition::from_pack_toml(body, "cpu").is_err();
    let gate = "component_version = 1\nid = \"maj\"\nname = \"MAJ\"\ngroup = \"gates\"\nsymbol = \"and\"\ninputs = 3\noutputs = 1\n";
    assert!(!reject(gate));
    assert!(reject(&gate.replace("\"gates\"", "\"modules\""))); // gate symbol outside gates
    assert!(reject(&gate.replace("outputs = 1", "outputs = 2"))); // gates have one output
    assert!(reject(&gate.replace("\"and\"", "\"input\""))); // reserved symbol
    assert!(reject(&component("x", "X", "symbol = \"mux\"\n"))); // duplicate key
    assert!(reject(&component("x", "X", "shortcut = \"Ctrl+X\"\n")));
    assert!(reject(&component(
        "x",
        "X",
        "ports = { rule = \"selector\", bits = { min = 1, max = 2 } }\n"
    )));
    assert!(reject(&component(
        "x",
        "X",
        "ports = { rule = \"inputs\", min = 3, max = 4 }\n"
    )));
    assert!(reject(&component("x", "X", "unknown = true\n")));
    assert!(reject(&component("X", "X", "")));
    assert!(reject(
        &component("x", "X", "").replace("component_version = 1\n", "")
    ));
    let module = component(
        "regs",
        "Regs",
        "ports = { rule = \"module\", inputs = { min = 1, max = 8 }, outputs = { min = 1, max = 8 } }\nrenamable_pins = true\noutput_names = [\"Q\"]\n",
    );
    let definition = ComponentDefinition::from_pack_toml(&module, "cpu").unwrap();
    // Pack files round-trip with a pack-local ID.
    let text = definition.to_pack_toml().unwrap();
    assert!(text.contains("id = \"regs\""));
    assert_eq!(
        ComponentDefinition::from_pack_toml(&text, "cpu").unwrap(),
        definition
    );
}

#[test]
fn registering_equal_definitions_reuses_one_kind() {
    let text = component("dedupe", "Dedupe", "");
    let first = Kind::register(ComponentDefinition::from_pack_toml(&text, "cpu").unwrap()).unwrap();
    let again = Kind::register(ComponentDefinition::from_pack_toml(&text, "cpu").unwrap()).unwrap();
    assert_eq!(first, again);
    let changed = component("dedupe", "Dedupe", "caption = \"D\"\n");
    let other =
        Kind::register(ComponentDefinition::from_pack_toml(&changed, "cpu").unwrap()).unwrap();
    assert_ne!(first, other);
    assert_eq!(other.id, first.id);
    // Default components cannot be redefined through registration.
    let mut fake = Kind::AND.definition().clone();
    fake.name = "Fake AND".into();
    assert!(Kind::register(fake).is_err());
}

#[test]
fn pack_gates_toggle_inversion_within_their_own_pack() {
    let gate = |id: &str, inverted: bool| {
        format!(
            "component_version = 1\nid = \"{id}\"\nname = \"{id}\"\ngroup = \"gates\"\nsymbol = \"xor\"\ninverted = {inverted}\ninputs = 3\noutputs = 1\n"
        )
    };
    let (plain, inverted) = (gate("xor3", false), gate("xnor3", true));
    let pack = ComponentPack::from_files(
        "wide",
        [
            ("xor3.toml", plain.as_str()),
            ("xnor3.toml", inverted.as_str()),
        ],
    )
    .unwrap();
    let mut node = Node::new(1, pack.kinds[0], Point::default());
    node.set_bubble(true, 0, true).unwrap();
    assert_eq!(node.kind.id, "wide/xnor3");
    // A pack gate without a partner cannot toggle its output bubble.
    let lone = ComponentPack::from_files("lone", [("xor3.toml", plain.as_str())]).unwrap();
    let mut node = Node::new(1, lone.kinds[0], Point::default());
    assert!(node.set_bubble(true, 0, true).is_err());
    assert_eq!(node.kind, lone.kinds[0]);
}

fn cpu_pack(caption: &str) -> ComponentPack {
    let alu = component("alu", "ALU", &format!("caption = \"{caption}\"\n"));
    ComponentPack::from_files("cpu", [("alu.toml", alu.as_str())]).unwrap()
}

#[test]
fn documents_embed_pack_components_and_open_without_the_pack() {
    let pack = cpu_pack("ALU");
    let mut circuit = Circuit::empty();
    let a = circuit.add(Kind::INPUT, Point::new(0.0, 0.0));
    let alu = circuit.add(pack.kinds[0], Point::new(200.0, 0.0));
    let again = circuit.add(pack.kinds[0], Point::new(200.0, 200.0));
    circuit
        .connect(
            Endpoint { node: a, port: 0 },
            Endpoint { node: alu, port: 0 },
        )
        .unwrap();
    let document = Document::new(circuit);
    let text = document.to_toml().unwrap();
    assert_eq!(text.matches("[[circuit.components]]").count(), 1, "{text}");
    assert!(text.contains("kind = \"cpu/alu\""));
    assert!(text.contains("id = \"cpu/alu\""));

    // No catalog: the embedded definition is enough to load and export.
    let reopened = Document::from_toml(&text).unwrap();
    assert_eq!(reopened, document);
    assert_eq!(
        reopened
            .circuit
            .node(again)
            .unwrap()
            .kind
            .caption
            .as_deref(),
        Some("ALU")
    );
    let directory = tempfile::tempdir().unwrap();
    export::save(
        &reopened.circuit,
        &directory.path().join("cpu.svg"),
        ExportOptions::default(),
    )
    .unwrap();

    // Documents without pack components stay free of the components table.
    let plain = Document::new(Circuit::half_adder()).to_toml().unwrap();
    assert!(!plain.contains("components"));
}

#[test]
fn embedded_definitions_take_precedence_over_installed_packs() {
    let saved = cpu_pack("ALU");
    let mut circuit = Circuit::empty();
    circuit.add(saved.kinds[0], Point::default());
    let text = Document::new(circuit).to_toml().unwrap();

    let mut catalog = Catalog::default();
    catalog.insert(cpu_pack("ALU v2")).unwrap();
    let document = Document::from_toml_with(&text, &catalog).unwrap();
    assert_eq!(document.circuit.nodes[0].kind, saved.kinds[0]);
    assert_eq!(
        document.circuit.nodes[0].kind.caption.as_deref(),
        Some("ALU")
    );

    // Without an embedded definition the installed pack resolves the ID.
    let bare = text[..text.find("[[circuit.components]]").unwrap()].to_owned();
    let resolved = Document::from_toml_with(&bare, &catalog).unwrap();
    assert_eq!(
        resolved.circuit.nodes[0].kind.caption.as_deref(),
        Some("ALU v2")
    );
    let unknown = Document::from_toml(&bare).unwrap_err();
    assert!(unknown.contains("unknown component 'cpu/alu'"), "{unknown}");
}

#[test]
fn documents_reject_conflicting_or_invalid_embedded_definitions() {
    let mut circuit = Circuit::empty();
    circuit.add(cpu_pack("ALU").kinds[0], Point::default());
    circuit.add(cpu_pack("ALU v2").kinds[0], Point::new(300.0, 0.0));
    let conflict = Document::new(circuit).validate().unwrap_err();
    assert!(conflict.contains("two different definitions"), "{conflict}");

    let mut circuit = Circuit::empty();
    circuit.add(cpu_pack("ALU").kinds[0], Point::default());
    let text = Document::new(circuit).to_toml().unwrap();
    let block = &text[text.find("[[circuit.components]]").unwrap()..text.find("[editor]").unwrap()];
    let doubled = text.replacen(block, &format!("{block}{block}"), 1);
    let error = Document::from_toml(&doubled).unwrap_err();
    assert!(error.contains("more than once"), "{error}\n{doubled}");
    let default_id = text.replace("id = \"cpu/alu\"", "id = \"alu\"");
    assert!(Document::from_toml(&default_id).is_err());
}

#[test]
fn catalog_keeps_the_default_pack_first_and_cycles_shared_shortcuts_in_load_order() {
    let mut catalog = Catalog::default();
    let clash = component("adder", "Adder", "shortcut = \"A\"\n");
    let free = component("alu", "ALU", "shortcut = \"Shift+L\"\n");
    catalog
        .insert(
            ComponentPack::from_files(
                "cpu",
                [("adder.toml", clash.as_str()), ("alu.toml", free.as_str())],
            )
            .unwrap(),
        )
        .unwrap();
    catalog.insert(cpu_pack("ALU")).unwrap(); // replaces the pack with the same ID
    assert_eq!(catalog.packs().len(), 2);
    catalog
        .insert(
            ComponentPack::from_files(
                "alpha",
                [("adder.toml", clash.as_str()), ("alu.toml", free.as_str())],
            )
            .unwrap(),
        )
        .unwrap();
    let ids = |catalog: &Catalog| -> Vec<String> {
        catalog.packs().iter().map(|pack| pack.id.clone()).collect()
    };
    let cycle = |catalog: &Catalog, shortcut: &str| -> Vec<String> {
        catalog
            .shortcut_cycle(shortcut)
            .iter()
            .map(|kind| kind.id.clone())
            .collect()
    };
    // Packs load in insertion order until an explicit order is set.
    assert_eq!(ids(&catalog), ["default", "cpu", "alpha"]);
    // Shared shortcuts cycle with the default component first.
    assert_eq!(cycle(&catalog, "A"), ["and", "alpha/adder"]);
    assert!(cycle(&catalog, "").is_empty());
    // Load order decides the cycle order of a shared shortcut.
    let cpu = ComponentPack::from_files("cpu", [("alu.toml", free.as_str())]).unwrap();
    catalog.insert(cpu).unwrap();
    assert_eq!(cycle(&catalog, "Shift+L"), ["cpu/alu", "alpha/alu"]);
    catalog.set_order(&["alpha".into()]);
    assert_eq!(catalog.order(), ["alpha", "cpu"]);
    assert_eq!(ids(&catalog)[0], "default");
    assert_eq!(cycle(&catalog, "Shift+L"), ["alpha/alu", "cpu/alu"]);
    assert_eq!(cycle(&catalog, "A"), ["and", "alpha/adder"]);
    // Letter case does not split a cycle: `j` and `J` are the same key.
    let lower = component("lower", "Lower", "shortcut = \"Shift+l\"\n");
    catalog
        .insert(ComponentPack::from_files("zeta", [("lower.toml", lower.as_str())]).unwrap())
        .unwrap();
    assert_eq!(
        cycle(&catalog, "Shift+L"),
        ["alpha/alu", "cpu/alu", "zeta/lower"]
    );
    assert_eq!(cycle(&catalog, "Shift+l"), cycle(&catalog, "Shift+L"));
    assert!(!cycle(&catalog, "L").contains(&"zeta/lower".to_owned()));
    assert!(catalog.remove("zeta"));
    catalog.set_order(&["missing".into()]);
    assert_eq!(catalog.order(), ["alpha", "cpu"]); // unlisted packs sort by ID
    assert!(catalog.find("alpha/alu").is_some());
    assert!(!catalog.library().any(|kind| kind == Kind::JOINT));
    assert!(catalog.insert(ComponentPack::default_pack()).is_err());
    assert!(catalog.remove("alpha"));
    assert!(!catalog.remove("default"));
}
