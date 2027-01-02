//! AppKit storyboard scene graphs from the Apple macOS 26.5 reference capture.
//! An application menu, each window controller, and its content view use
//! separate NIBArchive files. The index names the instantiable scenes.
use super::{Archive, attributes, dictionary, modern, reference, views};
use crate::storyboard::{CompiledFile, CompiledStoryboard, Options};
use anyhow::{Context, Result, bail, ensure};
use plist::{Dictionary, Value};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

fn id<'a, 'input>(node: Node<'a, 'input>) -> Result<&'a str> {
    node.attribute("id")
        .context("AppKit storyboard object has no id")
}

fn new_archive() -> Archive {
    let mut archive = Archive::new();
    let name = archive.string("NSObject");
    archive.root = archive.object(&["NSCustomObject", "NSObject"], [("NSClassName", name)]);
    let root = archive.root;
    let name = archive.string("NSApplication");
    let application = archive.object(&["NSCustomObject", "NSObject"], [("NSClassName", name)]);
    archive.parents.push((application, root));
    archive
}

fn outlet(archive: &mut Archive, source: usize, destination: usize, label: &str) {
    let label = archive.string(label);
    let connector = archive.object(
        &["NSNibOutletConnector", "NSNibConnector", "NSObject"],
        [
            ("NSSource", reference(source)),
            ("NSDestination", reference(destination)),
            ("NSLabel", label),
            ("NSChildControllerCreationSelectorName", reference(0)),
        ],
    );
    archive.connections.push(connector);
}

pub(super) fn external_object(archive: &mut Archive, name: &str) -> usize {
    let name = archive.string(name);
    let object = archive.object(
        &["NSNibExternalObjectPlaceholder", "NSObject"],
        [("NSExternalObjectPlaceholderIdentifier", name)],
    );
    archive.parents.push((object, archive.root));
    object
}

fn placeholder(archive: &mut Archive) -> usize {
    external_object(archive, "NSStoryboardPlaceholder")
}

struct Segue<'a> {
    id: &'a str,
    class: &'static str,
    identifier: Option<&'a str>,
    destination: &'a str,
    destination_uuid: Option<&'a str>,
    custom_class: Option<&'a str>,
    upstream: Option<String>,
}

fn segues<'a, 'input>(
    controller: Node<'a, 'input>,
    destinations: &'a BTreeMap<&'a str, (String, Option<String>)>,
) -> Result<Vec<Segue<'a>>> {
    let mut result = Vec::new();
    for connection in controller.descendants().filter(|n| n.has_tag_name("segue")) {
        attributes(
            connection,
            &["destination", "kind", "identifier", "customClass"],
        )?;
        ensure!(
            !connection.children().any(|n| n.is_element()),
            "Unsupported AppKit segue children"
        );
        let kind = connection
            .attribute("kind")
            .context("Missing AppKit segue kind")?;
        let class = match kind {
            "show" => "NSStoryboardShowSegueTemplate",
            "modal" => "NSStoryboardModalSegueTemplate",
            "sheet" => "NSStoryboardSheetSegueTemplate",
            "popover" => "NSStoryboardPopoverSegueTemplate",
            "custom" => "NSStoryboardSegueTemplate",
            other => bail!("Unsupported AppKit segue kind {other}"),
        };
        let (destination, destination_uuid) = destinations
            .get(
                connection
                    .attribute("destination")
                    .context("Missing AppKit segue destination")?,
            )
            .context("Unknown AppKit segue destination")?;
        let source = connection
            .parent()
            .and_then(|n| n.parent())
            .context("Missing AppKit segue source")?;
        ensure!(
            source == controller || source.has_tag_name("button"),
            "Unsupported AppKit segue source <{}>",
            source.tag_name().name()
        );
        let custom_class = connection.attribute("customClass");
        ensure!(
            (kind == "custom") == custom_class.is_some(),
            "Invalid AppKit custom segue class"
        );
        result.push(Segue {
            id: id(connection)?,
            class,
            identifier: connection.attribute("identifier"),
            destination,
            destination_uuid: destination_uuid.as_deref(),
            custom_class,
            upstream: (source != controller)
                .then(|| format!("UpstreamPlaceholder-{}", result.len() + 1)),
        });
    }
    Ok(result)
}

fn controller_upstream(content: Node<'_, '_>, segues: &[Segue<'_>]) -> Option<String> {
    let controller_id = content.attribute("id");
    let outgoing = content
        .children()
        .filter(|n| n.has_tag_name("connections"))
        .flat_map(|n| n.children())
        .any(|n| n.has_tag_name("outlet") || n.has_tag_name("outletCollection"));
    let incoming = content.descendants().any(|n| {
        n.has_tag_name("action") && n.attribute("target") == controller_id
            || (n.has_tag_name("outlet") || n.has_tag_name("outletCollection"))
                && n.attribute("destination") == controller_id
    });
    (outgoing || incoming).then(|| format!("UpstreamPlaceholder-{}", segues.len() + 1))
}

fn segue_templates(
    archive: &mut Archive,
    controller: usize,
    storyboard: usize,
    segues: &[Segue<'_>],
    upstream: Option<&str>,
) {
    if segues.is_empty() && upstream.is_none() {
        return;
    }
    let mut templates = Vec::new();
    let mut keys = Vec::new();
    let mut values = Vec::new();
    for segue in segues {
        let mut fields = vec![
            (
                "NSIdentifier",
                segue
                    .identifier
                    .map(|identifier| archive.string(identifier))
                    .unwrap_or_else(|| reference(0)),
            ),
            (
                "NSTrigger",
                archive.string(if segue.upstream.is_some() {
                    "IBSegueTriggerAction"
                } else {
                    "IBSegueTriggerManual"
                }),
            ),
            (
                "NSDestinationControllerIdentifier",
                archive.string(segue.destination),
            ),
        ];
        if segue.class == "NSStoryboardShowSegueTemplate" {
            fields.push((
                "NSUniqueControllerIdentifier",
                segue
                    .destination_uuid
                    .map(|uuid| archive.string(uuid))
                    .unwrap_or_else(|| reference(0)),
            ));
        }
        if let Some(class) = segue.custom_class {
            fields.push(("NSSegueClassName", archive.string(class)));
        }
        if segue.class == "NSStoryboardPopoverSegueTemplate" {
            fields.extend([
                ("NSAnchorView", reference(0)),
                ("NSPopoverBehavior", 1u64.into()),
                ("NSPreferredEdge", 3u64.into()),
                ("NSHasFullSizeContent", false.into()),
            ]);
        }
        let template = archive.object(&[segue.class, "NSObject"], fields);
        archive.parents.push((template, controller));
        templates.push(template);
        outlet(archive, template, controller, "controller");
        outlet(archive, template, storyboard, "storyboard");
        if let Some(upstream) = &segue.upstream {
            keys.push(archive.string(upstream));
            values.push(reference(template));
        }
    }
    if let Some(upstream) = upstream {
        keys.push(archive.string(upstream));
        values.push(reference(controller));
    }
    let templates = archive.array(&templates, false);
    let table = archive.object(
        &["NSDictionary", "NSObject"],
        [
            ("NS.keys", Value::Array(keys)),
            ("NS.objects", Value::Array(values)),
        ],
    );
    let fields = archive.objects[controller].as_dictionary_mut().unwrap();
    if !segues.is_empty() {
        fields.insert("NSStoryboardSegueTemplates".into(), templates);
    }
    fields.insert(
        "NSExternalObjectsTableForViewLoading".into(),
        reference(table),
    );
}

fn uuid(index: usize) -> String {
    // The index and controller object share this scene-local UUID. The
    // compiler assigns distinct stable identifiers within each storyboard.
    format!("00000000-0000-4000-8000-{:012X}", index + 1)
}

fn class_name(node: Node<'_, '_>, default: &str, options: Options<'_>) -> Result<String> {
    let class = node.attribute("customClass").unwrap_or(default);
    let module = match node.attribute("customModuleProvider") {
        Some("target") => Some(
            options
                .module
                .or(node.attribute("customModule"))
                .context("Missing AppKit storyboard module")?,
        ),
        None | Some("") => node.attribute("customModule"),
        Some(other) => bail!("Unsupported AppKit storyboard module provider {other}"),
    };
    Ok(module.map_or_else(|| class.to_owned(), |module| format!("{module}.{class}")))
}

fn write(archive: &mut Archive, name: String) -> Result<CompiledFile> {
    Ok(CompiledFile {
        name: format!("{name}.nib"),
        bytes: modern::write(archive)?,
    })
}

fn application(
    scene: Node<'_, '_>,
    app: Node<'_, '_>,
    options: Options<'_>,
) -> Result<CompiledFile> {
    attributes(app, &["sceneMemberID"])?;
    let menu =
        views::child(app, "menu", "mainMenu").context("Missing storyboard application menu")?;
    let mut archive = new_archive();
    let root = archive.root;
    let app_id = archive.parents[0].0;
    archive.ids.insert(id(app)?.into(), app_id);
    // The application scene supplies its own application object and the nib
    // also includes the conventional NSApplication placeholder.
    let name = archive.string("NSApplication");
    let application_placeholder =
        archive.object(&["NSCustomObject", "NSObject"], [("NSClassName", name)]);
    archive.parents.push((application_placeholder, root));
    for node in scene
        .children()
        .filter(Node::is_element)
        .filter(|n| *n != app)
    {
        ensure!(
            node.has_tag_name("customObject"),
            "Unsupported application storyboard object <{}>",
            node.tag_name().name()
        );
        attributes(
            node,
            &[
                "sceneMemberID",
                "customClass",
                "customModule",
                "customModuleProvider",
            ],
        )?;
        ensure!(
            !node.children().any(|node| node.is_element()),
            "Unsupported application custom-object children"
        );
        if node.attribute("sceneMemberID") == Some("firstResponder") {
            archive.ids.insert(id(node)?.into(), 0);
        } else {
            let class = archive.string(&class_name(node, "NSObject", options)?);
            let original = archive.string("NSObject");
            let object = archive.object(
                &["NSClassSwapper", "NSObject"],
                [
                    ("NSClassName", class),
                    ("NSOriginalClassName", original),
                    ("NSInitializeWithInit", true.into()),
                ],
            );
            archive.ids.insert(id(node)?.into(), object);
            archive.parents.push((object, root));
        }
    }
    archive.allocate(menu, root)?;
    archive.on_image = archive.custom_resource("NSMenuCheckmark");
    archive.mixed_image = archive.custom_resource("NSMenuMixedState");
    archive.populate(menu, root, options)?;
    let menu_id = archive.ids[id(menu)?];
    archive.objects[app_id]
        .as_dictionary_mut()
        .unwrap()
        .insert("IBMainMenu".into(), reference(menu_id));
    for child in app
        .children()
        .filter(Node::is_element)
        .filter(|n| *n != menu)
    {
        ensure!(
            child.has_tag_name("connections"),
            "Unsupported AppKit application feature <{}>",
            child.tag_name().name()
        );
        for connection in child.children().filter(Node::is_element) {
            archive.connect(connection, app_id, options)?;
        }
    }
    write(&mut archive, "MainMenu".into())
}

fn view_nib(
    content: Node<'_, '_>,
    view: Node<'_, '_>,
    name: &str,
    segues: &[Segue<'_>],
    options: Options<'_>,
) -> Result<CompiledFile> {
    let mut archive = new_archive();
    archive
        .storyboard_actions
        .extend(segues.iter().filter_map(|segue| {
            segue
                .upstream
                .as_ref()
                .map(|name| (segue.id.to_owned(), name.clone()))
        }));
    let root = archive.root;
    archive.allocate(view, root)?;
    let controller =
        controller_upstream(content, segues).map(|name| external_object(&mut archive, &name));
    if let Some(controller) = controller {
        ensure!(
            archive
                .ids
                .insert(id(content)?.into(), controller)
                .is_none(),
            "Duplicate AppKit controller id"
        );
    }
    archive.populate(view, root, options)?;
    ensure!(
        archive.storyboard_actions.is_empty(),
        "Unresolved AppKit storyboard action"
    );
    let view_id = archive.ids[id(view)?];
    outlet(&mut archive, root, view_id, "view");
    for connection in content
        .children()
        .filter(|n| n.has_tag_name("connections"))
        .flat_map(|n| n.children().filter(Node::is_element))
        .filter(|n| n.has_tag_name("outlet") || n.has_tag_name("outletCollection"))
    {
        archive.connect(
            connection,
            controller.context("Missing AppKit controller placeholder")?,
            options,
        )?;
    }
    write(&mut archive, name.into())
}

fn view_controller(
    archive: &mut Archive,
    content: Node<'_, '_>,
    view_name: &str,
    view_uuid: &str,
    parent: usize,
    options: Options<'_>,
) -> Result<usize> {
    attributes(
        content,
        &[
            "sceneMemberID",
            "customClass",
            "customModule",
            "customModuleProvider",
            "storyboardIdentifier",
        ],
    )?;
    let class_name = class_name(content, "NSViewController", options)?;
    let nib_name = archive.string(view_name);
    let table = archive.object(
        &["NSDictionary", "NSObject"],
        [
            ("NS.keys", Value::Array(Vec::new())),
            ("NS.objects", Value::Array(Vec::new())),
        ],
    );
    let scene_uuid = archive.string(view_uuid);
    let mut fields = vec![
        ("NSNibName", nib_name),
        ("NSExternalObjectsTableForViewLoading", reference(table)),
        ("showSeguePresentationStyle", 0u64.into()),
        ("uniqueIdentifierForStoryboardCompilation", scene_uuid),
    ];
    if let Some(identifier) = content.attribute("storyboardIdentifier") {
        fields.push(("NSStoryboardIdentifier", archive.string(identifier)));
        if class_name != "NSViewController" {
            fields.push((
                "connectionsRequireClassSwapperForStoryboardCompilation",
                true.into(),
            ));
        }
    }
    let object = if class_name == "NSViewController" {
        archive.object(&["NSViewController", "NSObject"], fields)
    } else {
        let class_name = archive.string(&class_name);
        let original = archive.string("NSViewController");
        fields.extend([
            ("NSClassName", class_name),
            ("NSOriginalClassName", original),
        ]);
        archive.object(&["NSClassSwapper", "NSObject"], fields)
    };
    archive.parents.push((object, parent));
    Ok(object)
}

fn standalone_nib(
    content: Node<'_, '_>,
    view_name: &str,
    view_uuid: &str,
    name: &str,
    segues: &[Segue<'_>],
    options: Options<'_>,
) -> Result<CompiledFile> {
    let mut archive = new_archive();
    let root = archive.root;
    let controller = view_controller(&mut archive, content, view_name, view_uuid, root, options)?;
    outlet(&mut archive, root, controller, "sceneController");
    let storyboard = placeholder(&mut archive);
    outlet(&mut archive, controller, storyboard, "storyboard");
    segue_templates(
        &mut archive,
        controller,
        storyboard,
        segues,
        controller_upstream(content, segues).as_deref(),
    );
    write(&mut archive, name.into())
}

fn runtime_properties(archive: &mut Archive, object: usize, properties: &[(&str, usize)]) {
    let paths = properties
        .iter()
        .map(|(key, _)| archive.add((*key).into()))
        .collect::<Vec<_>>();
    let values = properties
        .iter()
        .map(|(_, value)| *value)
        .collect::<Vec<_>>();
    let paths = archive.array(&paths, false);
    let values = archive.array(&values, false);
    let connector = archive.object(
        &["NSIBUserDefinedRuntimeAttributesConnector", "NSObject"],
        [
            ("NSObject", reference(object)),
            ("NSValues", values),
            ("NSKeyPaths", paths),
        ],
    );
    archive.connections.push(connector);
}

fn container_controller(
    archive: &mut Archive,
    node: Node<'_, '_>,
    uuid: &str,
    parent: usize,
    views: &BTreeMap<&str, (Node<'_, '_>, String)>,
    destinations: &BTreeMap<&str, (String, Option<String>)>,
    options: Options<'_>,
) -> Result<usize> {
    let tab = node.has_tag_name("tabViewController");
    let (class, view_class, view_key, items_key, item_tag, relationship) = if tab {
        (
            "NSTabViewController",
            "NSTabView",
            "tabView",
            "tabViewItems",
            "tabViewItem",
            "tabItems",
        )
    } else {
        (
            "NSSplitViewController",
            "NSSplitView",
            "splitView",
            "splitViewItems",
            "splitViewItem",
            "splitItems",
        )
    };
    attributes(
        node,
        &[
            "sceneMemberID",
            "storyboardIdentifier",
            "customClass",
            "customModule",
            "customModuleProvider",
            "selectedTabViewItemIndex",
        ],
    )?;
    let items = node
        .children()
        .find(|n| n.has_tag_name(items_key))
        .context("Missing AppKit container items")?;
    let view = views::child(node, view_key, view_key).context("Missing AppKit container view")?;
    let connections = node
        .children()
        .find(|n| n.has_tag_name("connections"))
        .context("Missing AppKit container relationships")?;
    ensure!(
        node.children()
            .filter(Node::is_element)
            .all(|n| n == items || n == view || n == connections),
        "Unsupported AppKit container controller feature"
    );
    let relationships = connections
        .children()
        .filter(|n| n.has_tag_name("segue"))
        .collect::<Vec<_>>();
    let items = items
        .children()
        .filter(Node::is_element)
        .collect::<Vec<_>>();
    ensure!(
        !items.is_empty() && items.len() == relationships.len(),
        "AppKit container requires one relationship per item"
    );
    let controller = archive.object(&["NSClassSwapper", "NSObject"], []);
    archive.parents.push((controller, parent));
    archive.ids.insert(id(node)?.into(), controller);
    let mut item_ids = Vec::new();
    for (item, segue) in items.into_iter().zip(relationships) {
        ensure!(item.has_tag_name(item_tag), "Invalid AppKit container item");
        attributes(item, if tab { &["label"] } else { &[] })?;
        ensure!(
            !item.children().any(|n| n.is_element()),
            "Unsupported AppKit container item feature"
        );
        attributes(segue, &["kind", "relationship", "destination"])?;
        ensure!(
            segue.attribute("kind") == Some("relationship")
                && segue.attribute("relationship") == Some(relationship),
            "Invalid AppKit container relationship"
        );
        let child_id = segue
            .attribute("destination")
            .context("Missing AppKit container destination")?;
        let (child, child_uuid) = views
            .get(child_id)
            .context("AppKit container relationship must target a view controller")?;
        let child_view =
            views::child(*child, "view", "view").context("Missing AppKit child controller view")?;
        let child_name = format!("{child_id}-view-{}", id(child_view)?);
        let child_controller = view_controller(
            archive,
            *child,
            &child_name,
            child_uuid,
            archive.root,
            options,
        )?;
        let placeholder = placeholder(archive);
        outlet(archive, child_controller, placeholder, "storyboard");
        let child_segues = segues(*child, destinations)?;
        segue_templates(
            archive,
            child_controller,
            placeholder,
            &child_segues,
            controller_upstream(*child, &child_segues).as_deref(),
        );
        let item_id = if tab {
            let label = archive.string(item.attribute("label").unwrap_or(""));
            let color = archive.named_color(item, "color", "controlColor")?;
            archive.object(
                &["NSTabViewItem", "NSObject"],
                [("NSLabel", label), ("NSColor", color)],
            )
        } else {
            archive.object(
                &["NSSplitViewItem", "NSObject"],
                [("NSSplitViewItemViewController", reference(0))],
            )
        };
        archive.parents.push((item_id, controller));
        outlet(archive, item_id, child_controller, "viewController");
        if !tab {
            let disabled =
                archive.object(&["NSNumber", "NSObject"], [("NS.boolval", false.into())]);
            let priority = archive.add(250.0.into());
            runtime_properties(
                archive,
                item_id,
                &[
                    ("collapsed", disabled),
                    ("canCollapse", disabled),
                    ("holdingPriority", priority),
                ],
            );
        }
        item_ids.push(item_id);
    }
    attributes(
        view,
        if tab {
            &["key", "type"]
        } else {
            &["key", "vertical", "dividerStyle"]
        },
    )?;
    ensure!(
        view.children().filter(Node::is_element).all(|n| matches!(
            n.tag_name().name(),
            "autoresizingMask" | "font" | "connections"
        )),
        "Unsupported AppKit container view feature"
    );
    if let Some(mask) = views::child(view, "autoresizingMask", "autoresizingMask") {
        attributes(mask, &["key"])?;
        ensure!(
            !mask.children().any(|n| n.is_element()),
            "Unsupported AppKit container autoresizing mask"
        );
    }
    let frame = archive.string("{0, 0}");
    let mut fields = vec![
        ("NSNextResponder", reference(0)),
        ("NSNibTouchBar", reference(0)),
        ("NSvFlags", 256u64.into()),
        ("NSFrameSize", frame),
        ("NSViewWantsBestResolutionOpenGLSurface", true.into()),
        ("IBNSSafeAreaLayoutGuide", reference(0)),
        ("IBNSLayoutMarginsGuide", reference(0)),
        ("IBNSClipsToBounds", 0u64.into()),
    ];
    if tab {
        ensure!(
            view.attribute("type")
                .is_none_or(|value| value == "noTabsNoBorder"),
            "Unsupported AppKit container tab style"
        );
        let font = archive.font_node(views::child(view, "font", "font"), 0, false)?;
        fields.extend([
            ("NSSubviews", archive.array(&[], true)),
            ("NSTabViewItems", archive.array(&[], true)),
            ("NSFont", font),
            ("NSTvFlags", 6u64.into()),
            ("NSAllowTruncatedLabels", true.into()),
            ("NSDrawsBackground", true.into()),
        ]);
    } else {
        ensure!(
            view.attribute("dividerStyle")
                .is_none_or(|value| value == "thin"),
            "Unsupported AppKit container divider style"
        );
        fields.extend([
            (
                "NSIsVertical",
                super::boolean(view, "vertical", false)?.into(),
            ),
            ("NSDividerStyle", 2u64.into()),
        ]);
    }
    let view_id = archive.object(&[view_class, "NSObject"], fields);
    archive.parents.push((view_id, controller));
    archive.ids.insert(id(view)?.into(), view_id);
    let item_array = archive.array(&item_ids, false);
    let item_array_id = item_array.as_uid().unwrap().get() as usize;
    let class_name = class_name(node, class, options)?;
    let mut fields = dictionary([
        (
            "$class",
            reference(archive.class(&["NSClassSwapper", "NSObject"])),
        ),
        ("NSClassName", archive.string(&class_name)),
        ("NSOriginalClassName", archive.string(class)),
        ("showSeguePresentationStyle", 0u64.into()),
        (
            "uniqueIdentifierForStoryboardCompilation",
            archive.string(uuid),
        ),
        (
            "connectionsRequireClassSwapperForStoryboardCompilation",
            true.into(),
        ),
        ("privateRelationshipSegueTrackingItems", item_array),
    ]);
    if let Some(name) = node.attribute("storyboardIdentifier") {
        fields.insert("NSStoryboardIdentifier".into(), archive.string(name));
    }
    if tab {
        let selected = node
            .attribute("selectedTabViewItemIndex")
            .unwrap_or("0")
            .parse::<usize>()?;
        ensure!(
            selected < item_ids.len(),
            "Invalid selected AppKit tab index"
        );
        fields.insert("NSTabView".into(), reference(view_id));
        fields.insert(
            "NSSelectedTabViewItemIndex".into(),
            (selected as u64).into(),
        );
    } else {
        fields.insert("NSSplitView".into(), reference(view_id));
        fields.insert("NSIsVertical".into(), false.into());
    }
    archive.objects[controller] = Value::Dictionary(fields);
    for connection in connections
        .children()
        .filter(|n| n.is_element() && !n.has_tag_name("segue"))
    {
        archive.connect(connection, controller, options)?;
    }
    for connection in view
        .children()
        .filter(|n| n.has_tag_name("connections"))
        .flat_map(|n| n.children().filter(Node::is_element))
    {
        archive.connect(connection, view_id, options)?;
    }
    let storyboard = placeholder(archive);
    outlet(archive, controller, storyboard, "storyboard");
    runtime_properties(archive, controller, &[(items_key, item_array_id)]);
    Ok(controller)
}

fn window_nib(
    controller: Node<'_, '_>,
    content: Node<'_, '_>,
    view_name: &str,
    controller_uuid: &str,
    view_uuid: &str,
    name: &str,
    segues: &[Segue<'_>],
    views: &BTreeMap<&str, (Node<'_, '_>, String)>,
    destinations: &BTreeMap<&str, (String, Option<String>)>,
    options: Options<'_>,
) -> Result<CompiledFile> {
    attributes(controller, &["sceneMemberID", "storyboardIdentifier"])?;
    let window =
        views::child(controller, "window", "window").context("Missing storyboard window")?;
    let frame = views::rect(
        views::child(window, "rect", "contentRect").context("Missing storyboard window frame")?,
    )?;
    let mut archive = new_archive();
    let root = archive.root;
    let controller_id = archive.object(&["NSWindowController", "NSObject"], []);
    archive.ids.insert(id(controller)?.into(), controller_id);
    archive.parents.push((controller_id, root));
    archive.allocate(window, controller_id)?;
    let window_id = archive.ids[id(window)?];
    let size = archive.string(&format!("{{{}, {}}}", frame[2], frame[3]));
    let blank = archive.object(
        &["NSView", "NSObject"],
        [
            ("NSNextResponder", reference(0)),
            ("NSNibTouchBar", reference(0)),
            ("NSvFlags", 256u64.into()),
            ("NSFrameSize", size),
            ("NSViewWantsBestResolutionOpenGLSurface", true.into()),
            ("IBNSSafeAreaLayoutGuide", reference(0)),
            ("IBNSLayoutMarginsGuide", reference(0)),
            ("IBNSClipsToBounds", 0u64.into()),
        ],
    );
    archive.parents.push((blank, window_id));
    let mut window_fields = archive.window(window, window_id, options, Some(blank))?;
    let class = archive.class(&["NSWindowTemplate", "NSObject"]);
    window_fields.insert("$class".into(), reference(class));
    archive.objects[window_id] = Value::Dictionary(window_fields);
    let container = !content.has_tag_name("viewController");
    let view_controller = if container {
        container_controller(
            &mut archive,
            content,
            view_uuid,
            window_id,
            views,
            destinations,
            options,
        )?
    } else {
        view_controller(
            &mut archive,
            content,
            view_name,
            view_uuid,
            window_id,
            options,
        )?
    };
    let uuid = archive.string(controller_uuid);
    let class = archive.class(&["NSWindowController", "NSObject"]);
    let mut controller_fields = dictionary([
        ("$class", reference(class)),
        ("IBWindowTemplate", reference(window_id)),
        (
            "IBWindowTemplateContentViewController",
            reference(view_controller),
        ),
        ("showSeguePresentationStyle", 0u64.into()),
        ("uniqueIdentifierForStoryboardCompilation", uuid),
    ]);
    if let Some(identifier) = controller.attribute("storyboardIdentifier") {
        controller_fields.insert(
            "explicitStoryboardIdentifier".into(),
            archive.string(identifier),
        );
    }
    archive.objects[controller_id] = Value::Dictionary(controller_fields);
    outlet(&mut archive, root, controller_id, "sceneController");
    if !container {
        let view_storyboard = placeholder(&mut archive);
        outlet(&mut archive, view_controller, view_storyboard, "storyboard");
        segue_templates(
            &mut archive,
            view_controller,
            view_storyboard,
            segues,
            controller_upstream(content, segues).as_deref(),
        );
    }
    for group in window.children().filter(|n| n.has_tag_name("connections")) {
        for connection in group.children().filter(Node::is_element) {
            archive.connect(connection, window_id, options)?;
        }
    }
    let controller_storyboard = placeholder(&mut archive);
    outlet(
        &mut archive,
        controller_id,
        controller_storyboard,
        "storyboard",
    );
    outlet(&mut archive, controller_id, window_id, "window");
    runtime_properties(
        &mut archive,
        window_id,
        &[("contentViewController", view_controller)],
    );
    write(&mut archive, name.into())
}

pub(super) fn compile(root: Node<'_, '_>, options: Options<'_>) -> Result<CompiledStoryboard> {
    let scenes = root
        .children()
        .find(|n| n.has_tag_name("scenes"))
        .context("Missing AppKit storyboard scenes")?;
    let mut application_scene = None;
    let mut windows = BTreeMap::new();
    let mut views = BTreeMap::new();
    let mut containers = BTreeMap::new();
    let mut external = BTreeMap::new();
    for (index, scene) in scenes.children().filter(Node::is_element).enumerate() {
        ensure!(
            scene.has_tag_name("scene"),
            "Unsupported AppKit storyboard scene element"
        );
        let group = scene
            .children()
            .find(|n| n.has_tag_name("objects"))
            .context("Missing AppKit scene objects")?;
        let mut primary = group
            .children()
            .filter(|n| n.attribute("sceneMemberID") == Some("viewController"));
        let node = primary.next().context("Missing AppKit scene controller")?;
        ensure!(
            primary.next().is_none(),
            "Multiple AppKit scene controllers"
        );
        match node.tag_name().name() {
            "application" => ensure!(
                application_scene.replace((group, node)).is_none(),
                "Multiple AppKit application scenes"
            ),
            "windowController" => {
                windows.insert(id(node)?, (node, uuid(index)));
            }
            "viewController" => {
                views.insert(id(node)?, (node, uuid(index)));
            }
            "tabViewController" | "splitViewController" => {
                containers.insert(id(node)?, (node, uuid(index)));
            }
            "controllerPlaceholder" => {
                attributes(
                    node,
                    &[
                        "sceneMemberID",
                        "storyboardName",
                        "referencedIdentifier",
                        "storyboardIdentifier",
                    ],
                )?;
                ensure!(
                    !node.children().any(|n| n.is_element()),
                    "Unsupported AppKit external controller children"
                );
                external.insert(id(node)?, node);
            }
            other => bail!("Unsupported AppKit storyboard controller <{other}>"),
        }
        if !node.has_tag_name("application") {
            for other in group
                .children()
                .filter(Node::is_element)
                .filter(|n| *n != node)
            {
                ensure!(
                    other.has_tag_name("customObject")
                        && other.attribute("sceneMemberID") == Some("firstResponder")
                        && !other.children().any(|node| node.is_element()),
                    "Unsupported AppKit controller scene object"
                );
            }
        }
    }
    let initial = root.attribute("initialViewController");
    ensure!(
        initial.is_none_or(|id| windows.contains_key(id)
            || views.contains_key(id)
            || containers.contains_key(id)
            || external.contains_key(id)),
        "Missing AppKit initial controller"
    );
    let mut files = Vec::new();
    let mut names = Dictionary::new();
    let mut uuids = Dictionary::new();
    let mut index = Dictionary::new();
    let mut destinations = BTreeMap::new();
    for (id, (node, uuid)) in &windows {
        destinations.insert(
            *id,
            (
                node.attribute("storyboardIdentifier")
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("NSWindowController-{id}")),
                Some(uuid.clone()),
            ),
        );
    }
    for (id, (node, uuid)) in &views {
        ensure!(
            destinations
                .insert(
                    *id,
                    (
                        node.attribute("storyboardIdentifier")
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("NSViewController-{id}")),
                        Some(uuid.clone())
                    )
                )
                .is_none(),
            "Duplicate AppKit controller id {id}"
        );
    }
    for (id, (node, uuid)) in &containers {
        let class = if node.has_tag_name("tabViewController") {
            "NSTabViewController"
        } else {
            "NSSplitViewController"
        };
        ensure!(
            destinations
                .insert(
                    *id,
                    (
                        node.attribute("storyboardIdentifier")
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{class}-{id}")),
                        Some(uuid.clone())
                    )
                )
                .is_none(),
            "Duplicate AppKit controller id {id}"
        );
    }
    let mut external_refs = Dictionary::new();
    for (id, node) in external {
        let name = node
            .attribute("storyboardIdentifier")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("NSViewController-{id}"));
        ensure!(
            destinations.insert(id, (name.clone(), None)).is_none(),
            "Duplicate AppKit controller id {id}"
        );
        let target = node
            .attribute("storyboardName")
            .context("Missing AppKit referenced storyboard name")?;
        let mut fields = dictionary([("NSReferencedStoryboardName", target.into())]);
        if let Some(target) = node.attribute("referencedIdentifier") {
            fields.insert("NSReferencedControllerIdentifier".into(), target.into());
        }
        ensure!(
            external_refs
                .insert(name.clone(), Value::Dictionary(fields))
                .is_none(),
            "Duplicate AppKit storyboard identifier {name}"
        );
        let mut archive = new_archive();
        let identifier = archive.string(&name);
        let object = archive.object(
            &["NSStoryboardControllerPlaceholder", "NSObject"],
            [("NSStoryboardIdentifier", identifier)],
        );
        archive.parents.push((object, archive.root));
        let root = archive.root;
        outlet(&mut archive, root, object, "sceneController");
        placeholder(&mut archive);
        files.push(write(&mut archive, name.clone())?);
        names.insert(name.clone(), name.clone().into());
        if initial == Some(id) {
            index.insert(
                "NSStoryboardDesignatedEntryPointIdentifier".into(),
                name.into(),
            );
        }
    }
    // Apple indexes retain this menu name even in standalone controller files.
    index.insert("NSStoryboardMainMenu".into(), "MainMenu".into());
    if let Some((group, app)) = application_scene {
        files.push(application(group, app, options)?);
        names.insert("MainMenu".into(), "MainMenu".into());
    }
    let targeted: BTreeSet<_> = views
        .values()
        .flat_map(|(node, _)| {
            node.descendants()
                .filter(|n| n.has_tag_name("segue"))
                .filter_map(|n| n.attribute("destination"))
        })
        .collect();
    let mut used_views = BTreeSet::new();
    for (window_id, (controller, controller_uuid)) in windows {
        let group = controller
            .children()
            .find(|n| n.has_tag_name("connections"))
            .context("Missing storyboard window relationship")?;
        let mut relationships = group.children().filter(Node::is_element);
        let segue = relationships
            .next()
            .context("Missing storyboard window relationship")?;
        ensure!(
            relationships.next().is_none()
                && segue.has_tag_name("segue")
                && segue.attribute("kind") == Some("relationship")
                && segue.attribute("relationship") == Some("window.shadowedContentViewController"),
            "Unsupported AppKit storyboard relationship"
        );
        let view_id = segue
            .attribute("destination")
            .context("Missing storyboard relationship destination")?;
        let (content, view_uuid) = views
            .get(view_id)
            .or_else(|| containers.get(view_id))
            .context("Missing storyboard content view controller")?;
        ensure!(
            used_views.insert(view_id),
            "AppKit content controller is shared by multiple windows"
        );
        let (view_name, child_segues) = if content.has_tag_name("viewController") {
            let view = views::child(*content, "view", "view")
                .context("Missing storyboard controller view")?;
            ensure!(
                content
                    .children()
                    .filter(Node::is_element)
                    .all(|n| n == view || n.has_tag_name("connections")),
                "Unsupported AppKit view controller feature"
            );
            (
                format!("{view_id}-view-{}", id(view)?),
                segues(*content, &destinations)?,
            )
        } else {
            (String::new(), Vec::new())
        };
        ensure!(
            controller
                .children()
                .filter(Node::is_element)
                .all(|n| n == group || n.has_tag_name("window")),
            "Unsupported AppKit window controller feature"
        );
        let nib_name = format!("NSWindowController-{window_id}");
        let nib_name = controller
            .attribute("storyboardIdentifier")
            .map(str::to_owned)
            .unwrap_or(nib_name);
        ensure!(
            !names.contains_key(&nib_name),
            "Duplicate AppKit storyboard identifier {nib_name}"
        );
        files.push(window_nib(
            controller,
            *content,
            &view_name,
            &controller_uuid,
            view_uuid,
            &nib_name,
            &child_segues,
            &views,
            &destinations,
            options,
        )?);
        if Some(window_id) == initial {
            index.insert(
                "NSStoryboardDesignatedEntryPointIdentifier".into(),
                nib_name.clone().into(),
            );
        }
        names.insert(nib_name.clone(), nib_name.clone().into());
        uuids.insert(nib_name, controller_uuid.into());
    }
    for (container_id, (node, uuid)) in &containers {
        if node.attribute("storyboardIdentifier").is_some()
            || !used_views.contains(container_id)
            || initial == Some(*container_id)
            || targeted.contains(container_id)
        {
            let name = &destinations[container_id].0;
            ensure!(
                !names.contains_key(name),
                "Duplicate AppKit storyboard identifier {name}"
            );
            let mut archive = new_archive();
            let root = archive.root;
            let controller = container_controller(
                &mut archive,
                *node,
                uuid,
                root,
                &views,
                &destinations,
                options,
            )?;
            outlet(&mut archive, root, controller, "sceneController");
            files.push(write(&mut archive, name.clone())?);
            names.insert(name.clone(), name.clone().into());
            uuids.insert(name.clone(), uuid.clone().into());
            if initial == Some(*container_id) {
                index.insert(
                    "NSStoryboardDesignatedEntryPointIdentifier".into(),
                    name.clone().into(),
                );
            }
        }
    }
    for (view_id, (content, view_uuid)) in views {
        let view =
            views::child(content, "view", "view").context("Missing storyboard controller view")?;
        ensure!(
            content
                .children()
                .filter(Node::is_element)
                .all(|n| n == view || n.has_tag_name("connections")),
            "Unsupported AppKit view controller feature"
        );
        let view_name = format!("{view_id}-view-{}", id(view)?);
        for connection in content
            .children()
            .filter(|n| n.has_tag_name("connections"))
            .flat_map(|n| n.children().filter(Node::is_element))
        {
            ensure!(
                connection.has_tag_name("segue")
                    || connection.has_tag_name("outlet")
                    || connection.has_tag_name("outletCollection"),
                "Unsupported AppKit controller connection <{}>",
                connection.tag_name().name()
            );
        }
        let segues = segues(content, &destinations)?;
        files.push(view_nib(content, view, &view_name, &segues, options)?);
        if content.attribute("storyboardIdentifier").is_some()
            || !used_views.contains(view_id)
            || Some(view_id) == initial
            || targeted.contains(view_id)
        {
            let name = content
                .attribute("storyboardIdentifier")
                .map(str::to_owned)
                .unwrap_or_else(|| format!("NSViewController-{view_id}"));
            ensure!(
                !names.contains_key(&name),
                "Duplicate AppKit storyboard identifier {name}"
            );
            files.push(standalone_nib(
                content, &view_name, &view_uuid, &name, &segues, options,
            )?);
            if Some(view_id) == initial {
                index.insert(
                    "NSStoryboardDesignatedEntryPointIdentifier".into(),
                    name.clone().into(),
                );
            }
            names.insert(name.clone(), name.clone().into());
            uuids.insert(name, view_uuid.into());
        }
    }
    index.insert("NSStoryboardVersion".into(), 1u64.into());
    if !external_refs.is_empty() {
        index.insert(
            "NSViewControllerIdentifiersToExternalStoryboardReferences".into(),
            Value::Dictionary(external_refs),
        );
    }
    index.insert(
        "NSViewControllerIdentifiersToNibNames".into(),
        Value::Dictionary(names),
    );
    index.insert(
        "NSViewControllerIdentifiersToUUIDs".into(),
        Value::Dictionary(uuids),
    );
    let mut bytes = Vec::new();
    Value::Dictionary(index).to_writer_binary(&mut bytes)?;
    files.push(CompiledFile {
        name: "Info.plist".into(),
        bytes,
    });
    Ok(CompiledStoryboard { files })
}
