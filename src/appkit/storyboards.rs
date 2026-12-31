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

fn placeholder(archive: &mut Archive) -> usize {
    let name = archive.string("NSStoryboardPlaceholder");
    let object = archive.object(
        &["NSNibExternalObjectPlaceholder", "NSObject"],
        [("NSExternalObjectPlaceholderIdentifier", name)],
    );
    archive.parents.push((object, archive.root));
    object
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
            archive.connect(connection, app_id)?;
        }
    }
    write(&mut archive, "MainMenu".into())
}

fn view_nib(view: Node<'_, '_>, name: &str, options: Options<'_>) -> Result<CompiledFile> {
    let mut archive = new_archive();
    let root = archive.root;
    archive.allocate(view, root)?;
    archive.populate(view, root, options)?;
    let view_id = archive.ids[id(view)?];
    outlet(&mut archive, root, view_id, "view");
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
    options: Options<'_>,
) -> Result<CompiledFile> {
    let mut archive = new_archive();
    let root = archive.root;
    let controller = view_controller(&mut archive, content, view_name, view_uuid, root, options)?;
    outlet(&mut archive, root, controller, "sceneController");
    let storyboard = placeholder(&mut archive);
    outlet(&mut archive, controller, storyboard, "storyboard");
    write(&mut archive, name.into())
}

fn window_nib(
    controller: Node<'_, '_>,
    content: Node<'_, '_>,
    view_name: &str,
    controller_uuid: &str,
    view_uuid: &str,
    name: &str,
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
    let view_controller = view_controller(
        &mut archive,
        content,
        view_name,
        view_uuid,
        window_id,
        options,
    )?;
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
    let view_storyboard = placeholder(&mut archive);
    outlet(&mut archive, view_controller, view_storyboard, "storyboard");
    for group in window.children().filter(|n| n.has_tag_name("connections")) {
        for connection in group.children().filter(Node::is_element) {
            archive.connect(connection, window_id)?;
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
    let property = archive.string("contentViewController");
    let property = archive.array(&[property.as_uid().unwrap().get() as usize], false);
    let value = archive.array(&[view_controller], false);
    let connector = archive.object(
        &["NSIBUserDefinedRuntimeAttributesConnector", "NSObject"],
        [
            ("NSObject", reference(window_id)),
            ("NSValues", value),
            ("NSKeyPaths", property),
        ],
    );
    archive.connections.push(connector);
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
    let initial = root
        .attribute("initialViewController")
        .context("Missing AppKit initial controller")?;
    ensure!(
        windows.contains_key(initial) || views.contains_key(initial),
        "Missing AppKit initial controller"
    );
    let mut files = Vec::new();
    let mut names = Dictionary::new();
    let mut uuids = Dictionary::new();
    let mut index = Dictionary::new();
    // Apple indexes retain this menu name even in standalone controller files.
    index.insert("NSStoryboardMainMenu".into(), "MainMenu".into());
    if let Some((group, app)) = application_scene {
        files.push(application(group, app, options)?);
        names.insert("MainMenu".into(), "MainMenu".into());
    }
    let mut used_views = BTreeSet::new();
    for (window_id, (controller, controller_uuid)) in windows {
        let group = controller
            .children()
            .find(|n| n.has_tag_name("connections"))
            .context("Missing storyboard window relationship")?;
        let mut segues = group.children().filter(Node::is_element);
        let segue = segues
            .next()
            .context("Missing storyboard window relationship")?;
        ensure!(
            segues.next().is_none()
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
            .context("Missing storyboard content view controller")?;
        ensure!(
            used_views.insert(view_id),
            "AppKit content controller is shared by multiple windows"
        );
        let view =
            views::child(*content, "view", "view").context("Missing storyboard controller view")?;
        ensure!(
            content
                .children()
                .filter(Node::is_element)
                .all(|n| n == view),
            "Unsupported AppKit view controller feature"
        );
        ensure!(
            controller
                .children()
                .filter(Node::is_element)
                .all(|n| n == group || n.has_tag_name("window")),
            "Unsupported AppKit window controller feature"
        );
        let view_name = format!("{view_id}-view-{}", id(view)?);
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
            options,
        )?);
        if window_id == initial {
            index.insert(
                "NSStoryboardDesignatedEntryPointIdentifier".into(),
                nib_name.clone().into(),
            );
        }
        names.insert(nib_name.clone(), nib_name.clone().into());
        uuids.insert(nib_name, controller_uuid.into());
    }
    for (view_id, (content, view_uuid)) in views {
        let view =
            views::child(content, "view", "view").context("Missing storyboard controller view")?;
        ensure!(
            content
                .children()
                .filter(Node::is_element)
                .all(|n| n == view),
            "Unsupported AppKit view controller feature"
        );
        let view_name = format!("{view_id}-view-{}", id(view)?);
        files.push(view_nib(view, &view_name, options)?);
        if content.attribute("storyboardIdentifier").is_some()
            || !used_views.contains(view_id)
            || view_id == initial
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
                content, &view_name, &view_uuid, &name, options,
            )?);
            if view_id == initial {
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
