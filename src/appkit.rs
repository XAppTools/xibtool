//! AppKit keyed archives. Field names and object relationships follow the
//! compiled MainMenu.nib archives in LibreOffice and Angband.
use crate::storyboard::{CompiledFile, CompiledStoryboard, Options};
use anyhow::{Context, Result, bail, ensure};
use plist::{Dictionary, Uid, Value};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

mod modern;
mod storyboards;
mod views;

fn reference(index: usize) -> Value {
    Value::Uid(Uid::new(index as u64))
}

fn dictionary(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Dictionary {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

struct Archive {
    objects: Vec<Value>,
    classes: BTreeMap<&'static str, usize>,
    ids: BTreeMap<String, usize>,
    parents: Vec<(usize, usize)>,
    connections: Vec<usize>,
    accessibility: Vec<usize>,
    binding_ids: BTreeMap<String, (usize, usize)>,
    outlet_collections: BTreeMap<(usize, String), (usize, String, bool)>,
    ordinary_outlets: BTreeSet<(usize, String)>,
    storyboard_actions: BTreeMap<String, String>,
    views: BTreeSet<usize>,
    layout_guides: BTreeSet<usize>,
    visible_windows: Vec<usize>,
    root: usize,
    on_image: usize,
    mixed_image: usize,
}

impl Archive {
    fn new() -> Self {
        Self {
            objects: vec!["$null".into()],
            classes: BTreeMap::new(),
            ids: BTreeMap::new(),
            parents: Vec::new(),
            connections: Vec::new(),
            accessibility: Vec::new(),
            binding_ids: BTreeMap::new(),
            outlet_collections: BTreeMap::new(),
            ordinary_outlets: BTreeSet::new(),
            storyboard_actions: BTreeMap::new(),
            views: BTreeSet::new(),
            layout_guides: BTreeSet::new(),
            visible_windows: Vec::new(),
            root: 0,
            on_image: 0,
            mixed_image: 0,
        }
    }

    fn object_data(&mut self) -> usize {
        let (keys, parents): (Vec<_>, Vec<_>) = self.parents.clone().into_iter().unzip();
        let key_array = self.array(&keys, false);
        let parent_array = self.array(&parents, false);
        let mut oids = vec![self.root];
        oids.extend(keys);
        oids.extend(self.connections.iter().copied());
        let oid_values: Vec<_> = (1..=oids.len())
            .map(|i| self.add((i as u64).into()))
            .collect();
        let oid_keys = self.array(&oids, false);
        let oid_values = self.array(&oid_values, false);
        let connections = self.connections.clone();
        let connections = self.array(&connections, true);
        let accessibility = self.accessibility.clone();
        let accessibility_connectors = self.array(&accessibility, true);
        let accessibility_keys = self.array(&accessibility, false);
        let accessibility_values: Vec<_> = (1..=accessibility.len())
            .map(|index| self.add(((oids.len() + index) as u64).into()))
            .collect();
        let accessibility_values = self.array(&accessibility_values, false);
        let visible_windows = self
            .visible_windows
            .iter()
            .copied()
            .map(reference)
            .collect();
        let window_set = reference(self.object(
            &["NSMutableSet", "NSSet", "NSObject"],
            [("NS.objects", Value::Array(visible_windows))],
        ));
        self.object(
            &["NSIBObjectData", "NSObject"],
            [
                ("NSRoot", reference(self.root)),
                ("NSObjectsKeys", key_array),
                ("NSObjectsValues", parent_array),
                ("NSOidsKeys", oid_keys),
                ("NSOidsValues", oid_values),
                ("NSConnections", connections),
                ("NSVisibleWindows", window_set),
                ("NSAccessibilityConnectors", accessibility_connectors),
                ("NSAccessibilityOidsKeys", accessibility_keys),
                ("NSAccessibilityOidsValues", accessibility_values),
            ],
        )
    }

    fn add(&mut self, value: Value) -> usize {
        let index = self.objects.len();
        self.objects.push(value);
        index
    }

    fn class(&mut self, classes: &[&'static str]) -> usize {
        if let Some(&index) = self.classes.get(classes[0]) {
            return index;
        }
        let index = self.add(Value::Dictionary(dictionary([
            ("$classname", classes[0].into()),
            (
                "$classes",
                Value::Array(classes.iter().map(|class| (*class).into()).collect()),
            ),
        ])));
        self.classes.insert(classes[0], index);
        index
    }

    fn object(
        &mut self,
        classes: &[&'static str],
        fields: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> usize {
        let class = self.class(classes);
        let mut fields = dictionary(fields);
        fields.insert("$class".into(), reference(class));
        self.add(Value::Dictionary(fields))
    }

    fn string(&mut self, string: &str) -> Value {
        reference(self.add(string.into()))
    }

    fn array(&mut self, entries: &[usize], mutable: bool) -> Value {
        let classes: &[&str] = if mutable {
            &["NSMutableArray", "NSArray", "NSObject"]
        } else {
            &["NSArray", "NSObject"]
        };
        reference(self.object(
            classes,
            [(
                "NS.objects",
                Value::Array(entries.iter().copied().map(reference).collect()),
            )],
        ))
    }

    fn mutable_string(&mut self, value: &str) -> Value {
        reference(self.object(
            &["NSMutableString", "NSString", "NSObject"],
            [("NS.string", value.into())],
        ))
    }
    fn custom_resource(&mut self, name: &str) -> usize {
        let class = self.string("NSImage");
        let resource = self.string(name);
        self.object(
            &["NSCustomResource", "%NSCustomResource", "NSObject"],
            [("NSClassName", class), ("NSResourceName", resource)],
        )
    }

    fn title(&mut self, node: Node<'_, '_>, options: Options<'_>) -> Value {
        self.localizable(
            node,
            "title",
            node.attribute("title").unwrap_or(""),
            options,
        )
    }

    fn localizable(
        &mut self,
        node: Node<'_, '_>,
        property: &str,
        title: &str,
        options: Options<'_>,
    ) -> Value {
        let id = node.attribute("id").unwrap_or("");
        let key = format!("{id}.{property}");
        if let Some(strings) = options.strings
            && !title.is_empty()
        {
            strings
                .borrow_mut()
                .entry(id.into())
                .or_default()
                .insert(property.into(), title.into());
        }
        let translated = options
            .imported
            .and_then(|m| m.get(&key))
            .map_or(title, String::as_str);
        if options.is_base && !title.is_empty() {
            let key = self.string(&key);
            let development = self.string(title);
            reference(self.object(
                &["NSLocalizableString", "NSString", "NSObject"],
                [
                    ("NS.string", translated.into()),
                    ("NSKey", key),
                    ("NSDev", development),
                ],
            ))
        } else {
            self.string(translated)
        }
    }

    fn allocate(&mut self, node: Node<'_, '_>, parent: usize) -> Result<()> {
        let id = node.attribute("id").context("AppKit object without id")?;
        let kind = node.tag_name().name();
        ensure!(
            matches!(kind, "customObject" | "menu" | "menuItem") || views::is_layout_object(kind),
            "Unsupported AppKit object <{kind}> id={id}"
        );
        let first =
            kind == "customObject" && node.attribute("customClass") == Some("FirstResponder");
        let index = if first {
            0
        } else {
            self.add(Value::Dictionary(Dictionary::new()))
        };
        self.ids.insert(id.into(), index);
        if index != 0 && node.attribute("userLabel") != Some("File's Owner") {
            self.parents.push((index, parent));
        }
        if views::is_view(kind) {
            self.views.insert(index);
        }
        if views::is_layout_object(kind) {
            return self
                .allocate_layout_children(node, index)
                .with_context(|| format!("AppKit <{kind}> id={id}"));
        }
        let mut groups = std::collections::BTreeSet::new();
        for child in node.children().filter(Node::is_element) {
            ensure!(
                groups.insert((
                    child.tag_name().name(),
                    if child.has_tag_name("string") {
                        child.attribute("key")
                    } else {
                        None
                    }
                )),
                "Duplicate AppKit feature <{}> in <{kind}> id={id}",
                child.tag_name().name()
            );
            match (kind, child.tag_name().name()) {
                ("menu", "items") => {
                    attributes(child, &[])?;
                    for item in child.children().filter(Node::is_element) {
                        ensure!(
                            item.has_tag_name("menuItem"),
                            "Unsupported menu child <{}> in {id}",
                            item.tag_name().name()
                        );
                        self.allocate(item, index)?;
                    }
                }
                ("menuItem", "menu") if child.attribute("key") == Some("submenu") => {
                    self.allocate(child, index)?
                }
                ("menuItem", "string")
                    if matches!(child.attribute("key"), Some("title" | "keyEquivalent")) =>
                {
                    ()
                }
                (_, "connections") | ("menuItem", "modifierMask") => (),
                _ => bail!(
                    "Unsupported AppKit feature <{}> in <{kind}> id={id}",
                    child.tag_name().name()
                ),
            }
        }
        Ok(())
    }

    fn populate(&mut self, node: Node<'_, '_>, parent: usize, options: Options<'_>) -> Result<()> {
        let id = node.attribute("id").unwrap();
        let index = self.ids[id];
        let kind = node.tag_name().name();
        let children: Vec<_> = node.children().filter(Node::is_element).collect();
        if index == 0 {
            attributes(node, &["customClass"])?;
            ensure!(
                children.is_empty(),
                "Unsupported connections on First Responder id={id}"
            );
            return Ok(());
        }
        let mut fields = Dictionary::new();
        let classes: &[&'static str] = match kind {
            "customObject" => {
                attributes(
                    node,
                    &["customClass", "customModule", "customModuleProvider"],
                )?;
                let application = node.attribute("userLabel") == Some("Application");
                let class = node.attribute("customClass").unwrap_or("NSObject");
                let module = match node.attribute("customModuleProvider") {
                    Some("target") => Some(
                        options
                            .module
                            .or(node.attribute("customModule"))
                            .context("AppKit custom class requires a module")?,
                    ),
                    None | Some("") => node.attribute("customModule"),
                    Some(provider) => {
                        bail!("Unsupported AppKit class module provider {provider} in {id}")
                    }
                };
                // NSClassName is the runtime name. IBClassReference retains the source class.
                let runtime_name = if let Some(module) = module {
                    format!("{module}.{class}")
                } else {
                    class.to_owned()
                };
                let class_name = self.string(class);
                let module = module.map_or(reference(0), |module| self.string(module));
                let class_ref = self.object(
                    &["IBClassReference", "NSObject"],
                    [
                        ("IBClassName", class_name.clone()),
                        ("IBModuleName", module),
                        ("IBModuleProvider", reference(0)),
                    ],
                );
                fields.insert("IBClassReference".into(), reference(class_ref));
                fields.insert(
                    "NSClassName".into(),
                    if application {
                        self.string("NSApplication")
                    } else {
                        self.string(&runtime_name)
                    },
                );
                &["NSCustomObject", "NSObject"]
            }
            "menu" => {
                attributes(node, &["key", "title", "systemMenu"])?;
                fields.insert("NSTitle".into(), self.title(node, options));
                let mut items = Vec::new();
                for child in children.iter().filter(|n| n.has_tag_name("items")) {
                    for item in child.children().filter(Node::is_element) {
                        self.populate(item, index, options)?;
                        items.push(self.ids[item.attribute("id").unwrap()]);
                    }
                }
                fields.insert("NSMenuItems".into(), self.array(&items, true));
                if let Some(system) = node.attribute("systemMenu") {
                    let name = match system {
                        "main" => "_NSMainMenu",
                        "apple" => "_NSAppleMenu",
                        "services" => "_NSServicesMenu",
                        "window" => "_NSWindowsMenu",
                        "help" => "_NSHelpMenu",
                        "font" => "_NSFontMenu",
                        "recentDocuments" => "_NSRecentDocumentsMenu",
                        _ => bail!("Unsupported AppKit system menu {system} in {id}"),
                    };
                    fields.insert("NSName".into(), self.string(name));
                }
                &["NSMenu", "NSObject"]
            }
            "menuItem" => {
                let popup = node
                    .parent()
                    .and_then(|items| items.parent())
                    .and_then(|menu| menu.parent())
                    .filter(|cell| cell.has_tag_name("popUpButtonCell"));
                attributes(
                    node,
                    &[
                        "title",
                        "keyEquivalent",
                        "isSeparatorItem",
                        "tag",
                        "enabled",
                        "allowsKeyEquivalentLocalization",
                        "allowsKeyEquivalentMirroring",
                        "state",
                    ],
                )?;
                if let Some(cell) = popup {
                    ensure!(
                        node.attribute("state").is_none_or(|value| value == "off")
                            || (node.attribute("state") == Some("on")
                                && cell.attribute("selectedItem").map_or_else(
                                    || node.parent().unwrap().children().find(Node::is_element)
                                        == Some(node),
                                    |selected| node.attribute("id") == Some(selected)
                                )),
                        "Unsupported selection in AppKit popup menu item {id}"
                    );
                    ensure!(
                        !children
                            .iter()
                            .any(|child| child.has_tag_name("menu")
                                || child.has_tag_name("connections")),
                        "Unsupported nested menu or explicit connections in AppKit popup menu item {id}"
                    );
                    fields.insert("NSAction".into(), self.string("_popUpItemAction:"));
                    fields.insert(
                        "NSTarget".into(),
                        reference(self.ids[cell.attribute("id").unwrap()]),
                    );
                    fields.insert("NSHiddenInRepresentation".into(), false.into());
                    if cell.attribute("selectedItem") == node.attribute("id") {
                        fields.insert("NSState".into(), 1u64.into());
                    }
                } else {
                    ensure!(
                        node.attribute("state").is_none(),
                        "Unsupported AppKit menu item state in {id}"
                    );
                }
                fields.insert("NSMenu".into(), reference(parent));
                let title = views::keyed_string(node, "title")?;
                fields.insert(
                    "NSTitle".into(),
                    self.localizable(node, "title", &title, options),
                );
                fields.insert(
                    "NSKeyEquiv".into(),
                    self.string(&views::keyed_string(node, "keyEquivalent")?),
                );
                fields.insert("NSMnemonicLoc".into(), (i32::MAX as i64).into());
                fields.insert("NSOnImage".into(), reference(self.on_image));
                fields.insert("NSMixedImage".into(), reference(self.mixed_image));
                let mut mask = 1u64 << 20;
                if let Some(modifiers) = children.iter().find(|n| n.has_tag_name("modifierMask")) {
                    attributes(
                        *modifiers,
                        &[
                            "key",
                            "command",
                            "shift",
                            "option",
                            "control",
                            "capsLock",
                            "numericPad",
                            "function",
                        ],
                    )?;
                    ensure!(
                        modifiers.attribute("key") == Some("keyEquivalentModifierMask")
                            && !modifiers.children().any(|n| n.is_element()),
                        "Unsupported modifier mask in {id}"
                    );
                    mask = 0;
                    for (flag, bit) in [
                        ("capsLock", 16),
                        ("shift", 17),
                        ("control", 18),
                        ("option", 19),
                        ("command", 20),
                        ("numericPad", 21),
                        ("function", 23),
                    ] {
                        if boolean(*modifiers, flag, false)? {
                            mask |= 1 << bit;
                        }
                    }
                }
                fields.insert("NSKeyEquivModMask".into(), mask.into());
                if boolean(node, "isSeparatorItem", false)? {
                    fields.insert("NSIsSeparator".into(), true.into());
                    fields.insert("NSIsDisabled".into(), true.into());
                } else if !boolean(node, "enabled", true)? {
                    fields.insert("NSIsDisabled".into(), true.into());
                }
                if let Some(tag) = node.attribute("tag") {
                    fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
                }
                for (attr, key) in [
                    (
                        "allowsKeyEquivalentLocalization",
                        "NSAllowsKeyEquivalentLocalization",
                    ),
                    (
                        "allowsKeyEquivalentMirroring",
                        "NSAllowsKeyEquivalentMirroring",
                    ),
                ] {
                    fields.insert(key.into(), boolean(node, attr, true)?.into());
                }
                if let Some(submenu) = children.iter().find(|n| n.has_tag_name("menu")) {
                    self.populate(*submenu, index, options)?;
                    let submenu_id = self.ids[submenu.attribute("id").unwrap()];
                    fields.insert("NSSubmenu".into(), reference(submenu_id));
                    fields.insert("NSTarget".into(), reference(submenu_id));
                    fields.insert("NSAction".into(), self.string("submenuAction:"));
                }
                &["NSMenuItem", "NSObject"]
            }
            _ => {
                let (classes, layout) = self
                    .layout_object(node, parent, index, options)
                    .with_context(|| format!("AppKit <{kind}> id={id}"))?;
                fields = layout;
                classes
            }
        };
        fields.insert("$class".into(), reference(self.class(classes)));
        self.objects[index] = Value::Dictionary(fields);
        for container in children.iter().filter(|n| n.has_tag_name("connections")) {
            attributes(*container, &[])?;
            for connection in container.children().filter(Node::is_element) {
                self.connect(connection, index, options)?;
            }
        }
        Ok(())
    }

    fn connect(&mut self, node: Node<'_, '_>, source: usize, options: Options<'_>) -> Result<()> {
        let kind = node.tag_name().name();
        if kind == "segue" {
            let id = node.attribute("id").context("Missing AppKit segue id")?;
            let name = self
                .storyboard_actions
                .remove(id)
                .context("Unsupported AppKit segue connection")?;
            let destination = storyboards::external_object(self, &name);
            let label = self.string("perform:");
            let connector = self.object(
                &["NSNibControlConnector", "NSNibConnector", "NSObject"],
                [
                    ("NSSource", reference(source)),
                    ("NSDestination", reference(destination)),
                    ("NSLabel", label),
                ],
            );
            self.connections.push(connector);
            return Ok(());
        }
        if kind == "outletCollection" {
            return self.connect_outlet_collection(node, source);
        }
        if kind == "binding" {
            return self.connect_binding(node, source, options);
        }
        let (class, target, label) = match kind {
            "outlet" => ("NSNibOutletConnector", "destination", "property"),
            "action" => ("NSNibControlConnector", "target", "selector"),
            _ => bail!(
                "Unsupported AppKit connection <{kind}> id={}",
                node.attribute("id").unwrap_or("?")
            ),
        };
        attributes(node, &[target, label])?;
        ensure!(
            !node.children().any(|n| n.is_element()),
            "Unsupported nested connection"
        );
        let target_id = node
            .attribute(target)
            .context("Missing AppKit connection target")?;
        let destination = *self
            .ids
            .get(target_id)
            .with_context(|| format!("Unknown AppKit connection target {target_id}"))?;
        let label = self.string(
            node.attribute(label)
                .filter(|s| !s.is_empty())
                .context("Missing AppKit connection label")?,
        );
        let mut fields = vec![("NSSource", reference(source)), ("NSLabel", label)];
        if destination != 0 {
            fields.push(("NSDestination", reference(destination)));
        }
        if kind == "outlet" {
            ensure!(
                destination != 0,
                "An AppKit outlet cannot target First Responder"
            );
            let property = node.attribute("property").unwrap();
            let key = (source, property.to_owned());
            ensure!(
                !self.outlet_collections.contains_key(&key),
                "AppKit outlet and outlet collection conflict for property {property}"
            );
            self.ordinary_outlets.insert(key);
            fields.push(("NSChildControllerCreationSelectorName", reference(0)));
        }
        let connection = self.object(&[class, "NSNibConnector", "NSObject"], fields);
        self.connections.push(connection);
        Ok(())
    }

    fn connect_outlet_collection(&mut self, node: Node<'_, '_>, source: usize) -> Result<()> {
        attributes(
            node,
            &[
                "destination",
                "property",
                "collectionClass",
                "addsContentToExistingCollection",
            ],
        )?;
        ensure!(
            !node.children().any(|child| child.is_element()),
            "Unsupported nested AppKit outlet collection connection"
        );
        let property = node
            .attribute("property")
            .filter(|value| !value.is_empty())
            .context("Missing AppKit outlet collection property")?;
        let destination_id = node
            .attribute("destination")
            .context("Missing AppKit outlet collection destination")?;
        let destination = *self
            .ids
            .get(destination_id)
            .filter(|&&id| id != 0)
            .with_context(|| {
                format!("Invalid AppKit outlet collection destination {destination_id}")
            })?;
        let class = node.attribute("collectionClass").unwrap_or("NSArray");
        ensure!(
            matches!(class, "NSArray" | "NSMutableArray"),
            "Unsupported AppKit outlet collection class {class}; expected NSArray or NSMutableArray"
        );
        let append = boolean(node, "addsContentToExistingCollection", false)?;
        ensure!(
            !append || class == "NSMutableArray",
            "AppKit outlet collection append requires NSMutableArray"
        );
        let key = (source, property.to_owned());
        ensure!(
            !self.ordinary_outlets.contains(&key),
            "AppKit outlet and outlet collection conflict for property {property}"
        );
        if let Some((array, existing_class, existing_append)) = self.outlet_collections.get(&key) {
            ensure!(
                existing_class == class && *existing_append == append,
                "Conflicting AppKit outlet collection settings for property {property}"
            );
            self.objects[*array]
                .as_dictionary_mut()
                .unwrap()
                .get_mut("NS.objects")
                .unwrap()
                .as_array_mut()
                .unwrap()
                .push(reference(destination));
            return Ok(());
        }
        let array = self.array(&[destination], false);
        let array_id = array.as_uid().unwrap().get() as usize;
        let label = self.string(property);
        let class_name = self.string(class);
        let connector = self.object(
            &[
                "NSNibOutletCollectionConnector",
                "NSNibConnector",
                "NSObject",
            ],
            [
                ("NSSource", reference(source)),
                ("NSDestination", array),
                ("NSLabel", label),
                ("NSRuntimeCollectionClassName", class_name),
                ("NSAddsContentToExistingCollection", append.into()),
            ],
        );
        self.connections.push(connector);
        self.outlet_collections
            .insert(key, (array_id, class.to_owned(), append));
        Ok(())
    }
    fn connect_binding(
        &mut self,
        node: Node<'_, '_>,
        source: usize,
        localization: Options<'_>,
    ) -> Result<()> {
        attributes(node, &["destination", "name", "keyPath", "previousBinding"])?;
        let destination_id = node
            .attribute("destination")
            .context("Missing AppKit binding destination")?;
        let destination = *self
            .ids
            .get(destination_id)
            .filter(|&&id| id != 0)
            .with_context(|| format!("Invalid AppKit binding destination {destination_id}"))?;
        let name = node
            .attribute("name")
            .filter(|s| !s.is_empty())
            .context("Missing AppKit binding name")?;
        let key_path = node
            .attribute("keyPath")
            .filter(|s| !s.is_empty())
            .context("Missing AppKit binding key path")?;
        let label = self.string(&format!("{name}: {key_path}"));
        let name = self.string(name);
        let path = self.string(key_path);
        let mut fields = vec![
            ("NSSource", reference(source)),
            ("NSDestination", reference(destination)),
            ("NSLabel", label),
            ("NSBinding", name),
            ("NSKeyPath", path),
            ("NSNibBindingConnectorVersion", 2u64.into()),
        ];
        let mut dictionaries = node.children().filter(Node::is_element);
        if let Some(options) = dictionaries.next() {
            ensure!(
                options.has_tag_name("dictionary")
                    && options.attribute("key") == Some("options")
                    && dictionaries.next().is_none(),
                "Unsupported AppKit binding options"
            );
            let options = self.binding_dictionary(options, node, localization)?;
            fields.push(("NSOptions", options));
        }
        if let Some(previous) = node.attribute("previousBinding") {
            let (id, owner) = *self
                .binding_ids
                .get(previous)
                .with_context(|| format!("Missing previous AppKit binding {previous}"))?;
            ensure!(
                owner == source,
                "AppKit previous binding must belong to the same object"
            );
            fields.push(("NSPreviousConnector", reference(id)));
        }
        let connection = self.object(
            &["NSNibBindingConnector", "NSNibConnector", "NSObject"],
            fields,
        );
        if let Some(id) = node.attribute("id") {
            self.binding_ids.insert(id.into(), (connection, source));
        }
        self.connections.push(connection);
        Ok(())
    }

    fn binding_dictionary(
        &mut self,
        node: Node<'_, '_>,
        binding: Node<'_, '_>,
        options: Options<'_>,
    ) -> Result<Value> {
        attributes(node, &["key"])?;
        let mut keys = Vec::new();
        let mut values = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in node.children().filter(Node::is_element) {
            let key = entry
                .attribute("key")
                .filter(|s| !s.is_empty())
                .context("AppKit binding option without key")?;
            ensure!(seen.insert(key), "Duplicate AppKit binding option {key}");
            let kind = entry.tag_name().name();
            ensure!(
                kind == "dictionary" || !entry.children().any(|child| child.is_element()),
                "Unexpected nested AppKit binding option {key}"
            );
            let value = match kind {
                "dictionary" => self.binding_dictionary(entry, binding, options)?,
                "string" => {
                    attributes(entry, &["key"])?;
                    let text = entry.text().unwrap_or("");
                    if node.parent() == Some(binding)
                        && key == "NSNullPlaceholder"
                        && binding.attribute("id").is_some()
                    {
                        self.localizable(binding, "ibShadowedIsNilPlaceholder", text, options)
                    } else {
                        self.string(text)
                    }
                }
                "bool" => {
                    attributes(entry, &["key", "value"])?;
                    ensure!(
                        entry.attribute("value").is_some(),
                        "Missing Boolean binding option value"
                    );
                    reference(self.add(boolean(entry, "value", false)?.into()))
                }
                "integer" => {
                    attributes(entry, &["key", "value"])?;
                    let number = entry
                        .attribute("value")
                        .context("Missing integer binding option value")?
                        .parse::<i64>()?;
                    reference(self.add(number.into()))
                }
                "real" => {
                    attributes(entry, &["key", "value"])?;
                    let number = entry
                        .attribute("value")
                        .context("Missing real binding option value")?
                        .parse::<f64>()?;
                    ensure!(
                        number.is_finite(),
                        "Invalid real binding option value {key}"
                    );
                    reference(self.add(Value::Real(number)))
                }
                other => bail!("Unsupported AppKit binding option type {other}"),
            };
            keys.push(self.string(key));
            values.push(value);
        }
        Ok(reference(self.object(
            &["NSDictionary", "NSObject"],
            [
                ("NS.keys", Value::Array(keys)),
                ("NS.objects", Value::Array(values)),
            ],
        )))
    }
}

fn attributes(node: Node<'_, '_>, supported: &[&str]) -> Result<()> {
    for attr in node.attributes() {
        ensure!(
            matches!(attr.name(), "id" | "userLabel")
                || supported.contains(&attr.name())
                || (views::is_view(node.tag_name().name())
                    && matches!(attr.name(), "identifier" | "toolTip"))
                || (matches!(
                    node.tag_name().name(),
                    "button" | "textField" | "viewController" | "windowController"
                ) && matches!(
                    attr.name(),
                    "customClass" | "customModule" | "customModuleProvider"
                )),
            "Unsupported AppKit attribute {} in <{}> id={}",
            attr.name(),
            node.tag_name().name(),
            node.attribute("id").unwrap_or("?")
        );
    }
    Ok(())
}

fn boolean(node: Node<'_, '_>, key: &str, default: bool) -> Result<bool> {
    match node.attribute(key) {
        None => Ok(default),
        Some("YES") => Ok(true),
        Some("NO") => Ok(false),
        Some(value) => bail!("Invalid AppKit Boolean {key}={value}"),
    }
}

pub fn compile(root: Node<'_, '_>, name: &str, options: Options<'_>) -> Result<CompiledStoryboard> {
    if root.children().any(|n| n.has_tag_name("scenes")) {
        return storyboards::compile(root, options);
    }
    let mut groups = root.children().filter(|n| n.has_tag_name("objects"));
    let group = groups.next().context("AppKit XIB has no objects")?;
    ensure!(groups.next().is_none(), "Duplicate AppKit object group");
    for child in root.children().filter(Node::is_element) {
        ensure!(
            matches!(
                child.tag_name().name(),
                "dependencies" | "objects" | "resources"
            ),
            "Unsupported AppKit document feature <{}>",
            child.tag_name().name()
        );
    }
    views::validate_resources(root)?;
    let mut archive = Archive::new();
    let owners: Vec<_> = group
        .children()
        .filter(|n| {
            n.has_tag_name("customObject") && n.attribute("userLabel") == Some("File's Owner")
        })
        .collect();
    let [owner] = owners.as_slice() else {
        bail!("AppKit XIB requires exactly one File's Owner")
    };
    archive.allocate(*owner, 0)?;
    archive.root = archive.ids[owner.attribute("id").unwrap()];
    ensure!(archive.root != 0, "Invalid AppKit File's Owner");
    for node in group
        .children()
        .filter(Node::is_element)
        .filter(|n| n != owner)
    {
        ensure!(
            !matches!(node.tag_name().name(), "menuItem" | "constraint")
                && !views::is_cell(node.tag_name().name()),
            "Invalid top-level AppKit object <{}>",
            node.tag_name().name()
        );
        archive.allocate(node, archive.root)?;
    }
    archive.on_image = archive.custom_resource("NSMenuCheckmark");
    archive.mixed_image = archive.custom_resource("NSMenuMixedState");
    for node in group.children().filter(Node::is_element) {
        archive.populate(node, archive.root, options)?;
    }
    let object_data = archive.object_data();
    let archive = Value::Dictionary(dictionary([
        ("$archiver", "NSKeyedArchiver".into()),
        ("$version", 100000u64.into()),
        (
            "$top",
            Value::Dictionary(dictionary([
                ("IB.objectdata", reference(object_data)),
                ("IB.systemFontUpdateVersion", 1u64.into()),
            ])),
        ),
        ("$objects", Value::Array(archive.objects)),
    ]));
    let mut bytes = Vec::new();
    archive.to_writer_binary(&mut bytes)?;
    Ok(CompiledStoryboard {
        files: vec![CompiledFile {
            name: format!("{name}.nib"),
            bytes,
        }],
    })
}
