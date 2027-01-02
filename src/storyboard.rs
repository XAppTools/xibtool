// Adapted from Paron, MIT. See LICENSE-Paron.
//! Compiling a `.storyboard` into a `.storyboardc`.
//!
//! A storyboard is XML; a compiled one is an `Info.plist` naming its entry point
//! and one nib per scene. A xib is XML too, and compiles to one nib. `crate::nib`
//! writes the nibs — this builds the object graphs they hold, mirroring what
//! `ibtool` produces for the same file.
//!
//! The subset is what a simple screen needs: a view controller with a view, and
//! views inside it — labels, buttons and other controls, text fields, image views,
//! stack views, scroll views, tables, collection views — laid out with frames or Auto Layout constraints,
//! the outlets and actions that connect them, and the segues between scenes, inside a
//! navigation, tab bar or split view controller or not.
//! Anything else is refused rather than compiled wrong.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

pub type Translations = BTreeMap<String, BTreeMap<String, String>>;

use crate::colour::{self, Colour, Components, Place};
use crate::nib::{Attribute, ClassEntry, Nib, Object, Value};
use crate::xml::{Element, escape};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use controller::stock_class;
use guides::Built;
use text::attributed_text;
use view_guides::{Kind, safe_area};

mod background;
mod bar_items;
mod beside;
mod buttons;
mod collection;
mod colours;
mod connections;
mod constraints;
mod controller;
mod controller_nib;
mod controls;
mod effect;
mod fields;
mod fonts;
mod framework;
mod gesture;
mod graph;
mod guides;
mod holders;
mod images;
mod index;
mod input;
mod labels;
mod launch;
mod layout;
mod list_content;
mod menu;
mod outlet_collections;
mod picker;
mod previewing;
mod runtime;
mod scroll;
mod segue;
mod stack;
mod tab_bar;
mod table;
mod text;
mod unused;
mod variation;
mod view_guides;
mod views;

use controller_nib::{Added, add_controller, controller_nib, navigation_title};
use graph::{Graph, Look, Node, inlined};

use buttons::{button_attributes, button_background, title_size, truth};
use colours::{
    ColourName, black, clear, colour_attributes, colour_object, colour_of, colour_parts,
    describe_colour, described_colour, is_nil, label_colour, named_colour, read_colour,
    warn_of_missing,
};
pub use constraints::ratio;
use constraints::{constraint, system_constraint};
use fields::text_field_attributes;
use fonts::{
    font, font_object, font_size, known_text_style, named_font, plain_font, system_font, text_style,
};
use images::{
    asks_for_a_symbol, content_mode, image_object, image_of, image_view_attributes, is_inside,
    symbol_configuration,
};
use labels::{label_attributes, text_alignment};
pub use launch::prepare_launch;
use runtime::{accessibility, runtime_attributes};
pub(super) use views::number_attribute;
use views::{
    build_tree, build_view, class_of, constraints, custom_class, declared_constraints, id_of,
    name_class, parts, related_by_layout, settings, subviews, tint, view_attributes, view_nib,
    view_tree, white,
};

use previewing::Previews;
use variation::SizeClasses;

/// One compiled file: a name inside the `.storyboardc` and its bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What an object says about itself, in the order `ibtool` has it.
type Attributes = Vec<(&'static str, Value)>;

/// What a compiled storyboard holds.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledStoryboard {
    pub files: Vec<CompiledFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CompilerMode {
    Toolchain,
    Simulator,
}

/// The default for versioned Xcode 26 inputs depends on the final object graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Legacy,
    Hybrid,
    Toolchain,
    Simulator,
}

impl Encoding {
    fn simulator_layout(self) -> bool {
        matches!(self, Self::Simulator | Self::Hybrid)
    }
}

impl Options<'_> {
    fn encoding(&self, document: &Element) -> Encoding {
        match self.mode {
            Some(CompilerMode::Toolchain) => Encoding::Toolchain,
            Some(CompilerMode::Simulator) => Encoding::Simulator,
            None if document.attribute("toolsVersion").is_none() => Encoding::Legacy,
            None => match layout::major_version(self.minimum_os) {
                Some(26) => Encoding::Hybrid,
                Some(..=25) => Encoding::Legacy,
                _ => Encoding::Toolchain,
            },
        }
    }
}

/// What every nib of a document depends on.
#[derive(Debug, Clone, Copy)]
struct Context<'a> {
    encoding: Encoding,
    /// The storyboard, which can have a tint for all of its scenes.
    document: Option<&'a Element>,
    /// The document's `<resources>`, which describe the colours of the asset catalogue and the images.
    resources: Option<&'a Element>,
    /// The Swift module being built, which a class of the target belongs to.
    module: Option<&'a str>,
    /// The scenes a segue can lead to.
    scenes: &'a [Scene<'a>],
    /// Whether the texts can have translations: the document is in `Base.lproj`.
    is_base: bool,
    imported: Option<&'a BTreeMap<String, String>>,
    strings: Option<&'a RefCell<Translations>>,
    /// The oldest system the app runs on. `None` is the newest one.
    minimum_os: Option<&'a str>,
    /// The version of the Interface Builder plug-in that wrote the document.
    plug_in: PlugIn,
    /// Whether the colours are the ones the document means, which they are since Xcode 8.
    is_colour_matched: bool,
    versioned: bool,
    /// The size classes whose values are where they always are, and not only in the lists of
    /// [`variation`].
    size_classes: SizeClasses,
    /// The views that are not where the document has them.
    frames: &'a layout::Frames,
    /// The errors after the first one. See [`Context::try_each`].
    others: &'a RefCell<Vec<String>>,
}

/// The version of the Interface Builder plug-in that wrote a document.
///
/// `ibtool` compiles a document the way it was in the Xcode that wrote it, so an old one
/// has other stock settings. One that names no version, such as a document that was
/// written by hand, counts as the oldest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct PlugIn(u32);

impl PlugIn {
    /// The first one whose buttons have no colours of their own.
    const PLAIN_BUTTONS: PlugIn = PlugIn(57);
    /// The first one whose grouped tables can have no separators, or etched ones.
    const GROUPED_SEPARATORS: PlugIn = PlugIn(73);
    /// The first one that keeps the size of a switch.
    const SIZED_SWITCHES: PlugIn = PlugIn(879);
    /// The first one whose text fields need `usesAttributedText` for an attributed text.
    const PLAIN_FIELDS: PlugIn = PlugIn(1908);
    /// The first one with the button fonts of iOS 7.
    const BUTTON_FONTS: PlugIn = PlugIn(3717);
    /// The first one whose xibs have a screen.
    const SCREENS_IN_XIBS: PlugIn = PlugIn(6171);

    fn of(document: &Element) -> PlugIn {
        let versions = document
            .children_named("dependencies")
            .flat_map(|dependencies| dependencies.children_named("plugIn"))
            .filter_map(|plug_in| {
                plug_in
                    .attribute("version")?
                    .split('.')
                    .next()?
                    .parse()
                    .ok()
            });
        versions.map(PlugIn).next().unwrap_or_default()
    }
}

/// How a document is compiled, apart from what it says itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    pub mode: Option<CompilerMode>,
    /// The Swift module of the target the document belongs to. A custom class that
    /// inherits its module from the target is looked up there; without one, it is looked
    /// up in the module the document names.
    pub module: Option<&'a str>,
    /// Whether the document [`is_base`]. The program looks up each text of one that is,
    /// in the `.strings` file with the name of the document.
    pub is_base: bool,
    pub imported: Option<&'a BTreeMap<String, String>>,
    pub strings: Option<&'a RefCell<Translations>>,
    /// The deployment target of the app, such as `16.4`. `None` is the newest system.
    pub minimum_os: Option<&'a str>,
}

impl<'a> Context<'a> {
    fn toolchain_layout(&self) -> bool {
        self.encoding == Encoding::Toolchain
    }

    fn simulator_layout(&self) -> bool {
        self.encoding.simulator_layout()
    }

    fn translated<'t>(
        &self,
        owner: &Element,
        property: &str,
        text: &'t str,
    ) -> Result<&'t str, String>
    where
        'a: 't,
    {
        let Some(imported) = self.imported.filter(|_| !text.is_empty()) else {
            return Ok(text);
        };
        let key = format!("{}.{property}", id_of(owner)?);
        Ok(imported.get(&key).map(String::as_str).unwrap_or(text))
    }

    /// Whether the document is a xib, which has no scenes.
    fn is_xib(&self) -> bool {
        self.scenes.is_empty()
    }

    /// Do the work for each item, also after one with an error. The first error is the result, and
    /// the others go into the context.
    fn try_each<T>(
        &self,
        items: impl IntoIterator<Item = T>,
        mut work: impl FnMut(T) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut errors = items.into_iter().filter_map(|item| work(item).err());
        let first = errors.next();
        // Not borrowed while the work goes on, which can have other errors in it.
        let others: Vec<String> = errors.collect();
        self.others.borrow_mut().extend(others);
        first.map_or(Ok(()), Err)
    }

    fn text_source(&self) -> text::Source {
        text::Source {
            plug_in: self.plug_in,
            is_xib: self.is_xib(),
        }
    }

    /// Where the colours of the document are, apart from the ones that say so themselves.
    fn colour_place(&self) -> Place {
        match self.is_xib() {
            true => Place::Xib,
            false => Place::Storyboard,
        }
    }

    /// Whether the views of the scenes have a safe area that they don't mention.
    fn uses_safe_areas(&self) -> bool {
        self.document
            .is_some_and(|document| document.attribute("useSafeAreas") == Some("YES"))
    }

    /// Whether the document says that it is for a system before iOS 17. Then its views
    /// have the old layout guides next to a safe area.
    fn is_for_old_guides(&self) -> bool {
        let dependencies = self
            .document
            .and_then(|document| document.child("dependencies"));
        let deployment = dependencies.and_then(|dependencies| dependencies.child("deployment"));
        let version = deployment.and_then(|deployment| deployment.attribute("version"));
        version
            .and_then(|version| version.parse().ok())
            .is_some_and(|version: u32| version < 0x1100)
    }

    /// Where a view is in the nib.
    fn frame_of(&self, element: &Element) -> Frame {
        if self.simulator_layout() && picker::has_wheels(element) && picker::is_timer(element) {
            return self.frames.document_frame_of(element);
        }
        self.frames.frame_of(element)
    }

    /// The scene a segue leads to.
    fn destination(&self, segue: &Element) -> Result<&'a Scene<'a>, String> {
        let id = segue.attribute("destination").unwrap_or_default();
        self.scenes
            .iter()
            .find(|scene| scene.id == id)
            .ok_or_else(|| format!("a segue leads to {id}, which is not a scene"))
    }
}

/// Whether `ibtool` takes the texts of a document from the language of the user: the
/// document, or what it compiles into, is in `Base.lproj`.
pub fn is_base(source: &Path, target: &Path) -> bool {
    [source, target].iter().any(|path| {
        path.parent()
            .is_some_and(|folder| folder.ends_with("Base.lproj"))
    })
}

/// Refuse a deployment target that names no version.
pub fn check_target(minimum_os: Option<&str>) -> Result<(), String> {
    match minimum_os {
        Some(version) if version.split('.').any(|part| part.parse::<u32>().is_err()) => Err(
            format!("the deployment target '{version}' is not a version"),
        ),
        _ => Ok(()),
    }
}

/// Compile a document: a storyboard has scenes, a xib has its objects at the top.
pub fn compile_for(
    document: &Element,
    name: &str,
    options: Options,
) -> Result<CompiledStoryboard, String> {
    let others = RefCell::default();
    compile_with(document, name, options, &others).map_err(|first| {
        let mut errors = vec![first];
        errors.extend(others.into_inner());
        errors.join("\n")
    })
}

fn compile_with(
    document: &Element,
    name: &str,
    options: Options,
    others: &RefCell<Vec<String>>,
) -> Result<CompiledStoryboard, String> {
    check_target(options.minimum_os)?;
    let system = document.attribute("targetRuntime");
    if let Some(system) = system.filter(|system| !system.starts_with("iOS.")) {
        return Err(format!(
            "the document is for {system}, and only documents for iOS are compiled"
        ));
    }
    let is_storyboard = document.child("scenes").is_some();
    // A xib for iOS 17 or later has what is there for any size class.
    let size_classes = match is_storyboard || layout::is_old(options.minimum_os) {
        true => layout::size_classes(document),
        false => SizeClasses::default(),
    };
    let mut document = document.clone();
    if document.attribute("toolsVersion").is_none()
        && let Some(scenes) = document.children.iter_mut().find(|c| c.name == "scenes")
    {
        for controller in scenes
            .children
            .iter_mut()
            .flat_map(|s| &mut s.children)
            .filter(|c| c.name == "objects")
            .flat_map(|o| &mut o.children)
            .filter(|c| c.attribute("customClass") == Some("FlutterViewController"))
        {
            for colour in controller
                .children
                .iter_mut()
                .filter(|v| v.name == "view")
                .flat_map(|v| &mut v.children)
                .filter(|c| {
                    c.name == "color"
                        && c.is_for("backgroundColor")
                        && c.attribute("white") == Some("1")
                        && c.attribute("alpha") == Some("1")
                })
            {
                colour.attributes.remove("white");
                for k in ["red", "green", "blue"] {
                    colour.attributes.insert(k.into(), "1".into());
                }
                colour
                    .attributes
                    .insert("colorSpace".into(), "custom".into());
                colour
                    .attributes
                    .insert("customColorSpace".into(), "sRGB".into());
            }
        }
    }
    text::settle(&mut document);
    connections::remove_lost(&mut document);
    previewing::settle(&mut document)?;
    let encoding = options.encoding(&document);
    if encoding != Encoding::Legacy && document.attribute("toolsVersion").is_some() {
        variation::normalize_attributes(&mut document, &mut |_, _| {});
    }
    holders::settle(&mut document)?;
    variation::settle(&mut document, size_classes);
    background::remove_left_out(&mut document);
    if is_storyboard {
        table::settle(&mut document, false);
        outlet_collections::settle(&mut document);
    }
    table::put_own_views_first(&mut document);
    collection::name_content_views(&mut document)?;
    list_content::settle(&mut document)?;
    picker::place_refresh_controls(&mut document)?;
    controller::add_navigation_bars(&mut document)?;
    layout::place_insets(&mut document, None);
    let context = Context {
        document: None,
        resources: document.child("resources"),
        module: options.module,
        scenes: &[],
        is_base: options.is_base,
        encoding,
        imported: options.imported,
        strings: options.strings,
        minimum_os: options.minimum_os,
        plug_in: PlugIn::of(&document),
        versioned: document.attribute("toolsVersion").is_some(),
        is_colour_matched: document
            .attribute("colorMatched")
            .map_or(document.attribute("toolsVersion").is_none(), |v| v == "YES"),
        size_classes,
        frames: &layout::Frames::default(),
        others,
    };
    let frames = &layout::Frames::of(&document, context)?;
    let context = Context { frames, ..context };
    let document = &holders::with_sorted_constraints(&document, frames);
    if !is_storyboard {
        let nib = compile_xib(document, context)?;
        return Ok(CompiledStoryboard {
            files: vec![CompiledFile {
                name: format!("{name}.nib"),
                bytes: nib.write(),
            }],
        });
    }
    let compiled = compile_storyboard(document, context)?;
    // The identifier of a scene is a part of the name.
    match compiled.files.iter().find(|file| file.name.contains('/')) {
        Some(file) => Err(format!("a scene can't have the file {}", file.name)),
        None => Ok(compiled),
    }
}

/// Compile a xib into one nib.
///
/// A xib is a view and the placeholders that load it. Its nib holds no layout guide
/// that no constraint uses: the loader takes the first view in the
/// top-level list as the owner's view, which is what `initWithNibName:` expects.
fn compile_xib(document: &Element, context: Context) -> Result<Nib, String> {
    if document.name == "archive" {
        return Err("the document has the format of Xcode 4: save it again with Xcode".to_string());
    }
    let objects = document.child("objects").ok_or("a xib has no <objects>")?;

    // The placeholders name what the loader passes in.
    let placeholders: Vec<(&str, Option<&str>)> = objects
        .children_named("placeholder")
        .map(|placeholder| {
            let identifier = placeholder.attribute("placeholderIdentifier");
            (identifier.unwrap_or_default(), placeholder.attribute("id"))
        })
        .collect();
    if placeholders.is_empty() {
        return Err("a xib declares no placeholders".to_string());
    }

    refuse_uncompiled(objects, context)?;
    let is_object = |child: &&Element| child.name != "placeholder";
    let roots: Vec<&Element> = objects.children.iter().filter(is_object).collect();
    menu::check(objects)?;

    let controllers = roots.iter().filter(|root| controller::is_controller(root));
    let controllers: Vec<Scene> = controllers
        .map(|controller| Scene::of_xib(objects, controller))
        .collect::<Result<_, String>>()?;
    let mut graph = Graph::new(context);
    let mut proxies = proxies(&mut graph, &placeholders).into_iter();
    // The objects can be anywhere between the placeholders.
    let mut top_level = Vec::new();
    let mut scenes = controllers.iter();
    for object in &objects.children {
        if object.name == "placeholder" {
            top_level.extend(proxies.next());
        } else if controller::is_controller(object) {
            let scene = scenes.next().ok_or("a controller has no scene")?;
            top_level.push(add_controller(
                &mut graph,
                scene,
                None,
                &mut Added::default(),
            )?);
            settings(&mut graph, &in_document(object))?;
        } else {
            top_level.extend(beside::add(&mut graph, object)?.1);
            settings(&mut graph, &in_document(object))?;
        }
    }
    let bars = controllers
        .iter()
        .flat_map(|scene| bar_items::order(scene.controller));
    let sources = in_document(objects).into_iter().chain(bars).collect();
    let connections = connections(&mut graph, objects, sources, None)?;
    graph.finish(&top_level, &connections, false)
}

/// A scene of a storyboard: a view controller, and how the others find it.
#[derive(Debug)]
struct Scene<'a> {
    /// Everything the scene holds, of which the controller is one object.
    element: &'a Element,
    controller: &'a Element,
    /// The views, gesture recognizers and other objects beside the controller.
    beside: Vec<&'a Element>,
    id: &'a str,
    /// The name of its nib, which is also what a segue calls it.
    name: String,
    is_initial: bool,
    /// The identifier its first responder goes by in connections.
    first_responder: Option<&'a str>,
}

impl<'a> Scene<'a> {
    fn new(scene: &'a Element, initial: Option<&str>) -> Result<Scene<'a>, String> {
        let objects = scene.child("objects").ok_or("a scene has no <objects>")?;
        let children = objects.children.iter();
        let mut controllers = children.filter(|child| controller::is_controller(child));
        let controller = controllers.next().ok_or("a scene has no view controller")?;
        let id = id_of(controller)?;
        if let Some(other) = controllers.next() {
            return Err(format!(
                "the scene of {id} has another controller, {}",
                id_of(other)?
            ));
        }
        let name = match controller.attribute("storyboardIdentifier") {
            Some(identifier) => identifier.to_string(),
            None if controller.name == "hostingController" => format!("UIHostingController-{id}"),
            None => format!("{}-{id}", stock_class(controller)),
        };
        let first_responder = objects
            .children_named("placeholder")
            .find(|child| child.attribute("placeholderIdentifier") == Some("IBFirstResponder"))
            .and_then(|child| child.attribute("id"));
        Ok(Scene {
            element: scene,
            controller,
            beside: beside::of(objects).collect(),
            id,
            name,
            is_initial: initial == Some(id),
            first_responder,
        })
    }

    /// A controller at the top of a xib. Its view is in the same nib, and no segue leads to it.
    fn of_xib(objects: &'a Element, controller: &'a Element) -> Result<Scene<'a>, String> {
        let id = id_of(controller)?;
        if controller.name == "collectionViewController" {
            return Err(format!(
                "{id} is a <collectionViewController> in a xib, which has no view with ibtool"
            ));
        }
        if view_of(controller)
            .and_then(picker::refresh_control_of)
            .is_some()
        {
            return Err(format!(
                "{id} has a <refreshControl> in a xib, which ibtool leaves out"
            ));
        }
        Ok(Scene {
            element: objects,
            controller,
            beside: Vec::new(),
            id,
            name: String::new(),
            is_initial: false,
            first_responder: None,
        })
    }

    /// Refuse what `ibtool` leaves out without a message: the first responder in an outlet. The
    /// system finds it only for an action.
    fn refuse_outlets_to_first_responder(&self) -> Result<(), String> {
        let Some(first_responder) = self.first_responder else {
            return Ok(());
        };
        let found = connections_in(self.element).into_iter().find(|(_, it)| {
            it.name != "action" && it.attribute("destination") == Some(first_responder)
        });
        match found {
            Some((source, _)) => Err(format!(
                "a connection of {} goes to the first responder, which `ibtool` leaves out",
                id_of(source)?
            )),
            None => Ok(()),
        }
    }

    /// Whether a program can ask for it, which keeps it in the build.
    fn is_entry_point(&self) -> bool {
        self.is_initial || self.controller.attribute("storyboardIdentifier").is_some()
    }

    fn view(&self) -> Option<&'a Element> {
        view_of(self.controller)
    }

    fn view_nib_name(&self) -> Result<Option<String>, String> {
        self.view()
            .map(|view| Ok(format!("{}-view-{}", self.id, id_of(view)?)))
            .transpose()
    }

    fn is_navigation_controller(&self) -> bool {
        self.controller.name == "navigationController"
    }

    /// Every segue that starts here, first the ones the controller performs itself.
    /// A relationship is not one: its destination is part of this scene's nib.
    fn segues(&self) -> Vec<&'a Element> {
        let beside = self.beside.iter().copied();
        let segues = connections_in(self.controller)
            .into_iter()
            .chain(beside.flat_map(connections_in))
            .filter(|(_, segue)| {
                segue.name == "segue" && segue.attribute("kind") != Some("relationship")
            });
        let (own, triggered): (Vec<_>, Vec<_>) =
            segues.partition(|(source, _)| std::ptr::eq(*source, self.controller));
        own.into_iter()
            .chain(triggered)
            .map(|(_, segue)| segue)
            .collect()
    }

    /// The scenes whose controllers this one's nib holds, each with its relationship: what a
    /// navigation controller starts with, the tabs of a tab bar controller, or the columns of a
    /// split view controller.
    fn held(&self, context: Context<'a>) -> Result<Vec<Held<'a>>, String> {
        let known = controller::relationships(self.controller);
        let mut held: Vec<Held> = Vec::new();
        for segue in declared_connections(self.controller) {
            if segue.attribute("kind") != Some("relationship") {
                continue;
            }
            let name = segue.attribute("relationship").unwrap_or_default();
            if !known.contains(&name) {
                return Err(format!(
                    "a <{}> with the relationship '{name}' is not supported yet",
                    self.controller.name
                ));
            }
            if name != "viewControllers" && held.iter().any(|it| it.relationship == name) {
                return Err(format!("{} has a second {name}", self.id));
            }
            held.push(Held {
                scene: context.destination(segue)?,
                relationship: name,
                maker: segue.attribute("destinationCreationSelector"),
            });
        }
        let holds_another = held.iter().any(|it| it.scene.is_navigation_controller());
        if self.is_navigation_controller() && holds_another {
            return Err("a navigation controller holds another one".to_string());
        }
        if held.iter().any(|it| it.maker.is_some()) && held.iter().any(|it| it.maker.is_none()) {
            return Err(format!(
                "{} has a destinationCreationSelector for only some of its controllers, which \
                 stops ibtool too",
                self.id
            ));
        }
        Ok(held)
    }

    /// Whether the nib of the controller has a connection, and not the one of its view.
    /// `own` is [`Scene::in_controller_nib`].
    fn is_in_controller_nib(
        &self,
        own: &BTreeSet<&str>,
        (source, connection): (&Element, &Element),
    ) -> bool {
        let is_own = |id: Option<&str>| id.is_some_and(|id| own.contains(id));
        let destination = connection.attribute("destination");
        let is_controller = std::ptr::eq(source, self.controller);
        is_own(source.attribute("id"))
            && (["segue", previewing::STORAGE, previewing::REGISTRANT]
                .contains(&connection.name.as_str())
                || is_own(destination)
                || (!is_controller && destination == self.first_responder))
    }

    /// The objects that are in the nib of the controller, by identifier.
    fn in_controller_nib(&self) -> BTreeSet<&'a str> {
        let beside = self.beside.iter().copied();
        let mut own: BTreeSet<&str> = bar_items::in_controller_nib(self.controller)
            .chain(beside.clone().flat_map(ids))
            .collect();
        // A cell that a program asks for has its own nib.
        let views = beside.flat_map(|it| [vec![it], menu::descendants(it)].concat());
        for id in views.flat_map(prototypes).flat_map(ids) {
            own.remove(id);
        }
        own
    }

    /// What has a connection: the controller with everything inside, and what is
    /// beside it.
    fn parts(&self) -> Vec<&'a Element> {
        let controller = std::iter::once(self.controller);
        controller.chain(self.beside.iter().copied()).collect()
    }

    /// Everything beside the controller that can have connections. The objects are first, and
    /// then what each of them holds, the last of them first. In the nib of another controller,
    /// `ibtool` does not have the views the other way round.
    fn beside_sources(&self, is_mirrored: bool) -> Result<Vec<&'a Element>, String> {
        let mut order = self.beside.clone();
        for element in self.beside.iter().rev() {
            refuse_other_sources(element)?;
            order.extend(&walk(element, false, is_mirrored)[1..]);
        }
        Ok(order)
    }

    /// What its popovers point at, in the nib of the controller or in the one of its view.
    fn anchors(
        &self,
        own: &BTreeSet<&str>,
        in_controller: bool,
    ) -> Vec<(&'static str, &'a str, &'a str)> {
        let mut anchors = segue::anchors(self);
        anchors.retain(|(_, _, to)| own.contains(to) == in_controller);
        anchors
    }

    /// What the view's nib refers to and the controller's nib holds, by
    /// identifier: the controller, what its bars show, and the segues that its views
    /// trigger. The loader passes each to the view's nib under a name that says its
    /// position here: the segues of a view come after the ones of the views around it.
    fn upstream(&self) -> Result<Vec<&'a str>, String> {
        let own = self.in_controller_nib();
        let segues = self.segues();
        let is_segue = |id: &str| segues.iter().any(|it| it.attribute("id") == Some(id));
        let previews = Previews::of(self).ids();
        let mut upstream = self.connected()?;
        upstream.retain(|id| own.contains(id) || is_segue(id) || previews.contains(id));
        Ok(upstream)
    }

    /// Everything that the connections of the view's nib and of its cells have at an end, in
    /// the order in which `ibtool` counts what is outside a nib.
    fn connected(&self) -> Result<Vec<&'a str>, String> {
        refuse_other_sources(self.controller)?;
        let mut sources = with_cells(self.controller, true);
        sources.extend(self.beside_sources(true)?);
        sources.extend(bar_items::order(self.controller));
        let anchors = self.anchors(&self.in_controller_nib(), false);
        self.ends_of(
            &self.parts(),
            sources,
            &by_depth(self.controller, false)[1..],
            &anchors,
        )
    }

    /// The same for the nib of one cell of a table or a collection view, which the nib of
    /// `holders` has inside.
    fn connected_to_cell(
        &self,
        cell: &'a Element,
        holders: &[&'a Element],
    ) -> Result<Vec<&'a str>, String> {
        let is_in_cell = self.is_in_cell(cell);
        let sources = with_cells(cell, !is_in_cell);
        self.ends_of(holders, sources, &by_depth(cell, is_in_cell), &[])
    }

    /// Whether an odd number of cells is around what a cell holds, with that cell.
    fn is_in_cell(&self, cell: &Element) -> bool {
        fn find(holder: &Element, cell: &Element, is_in_cell: bool) -> Option<bool> {
            holder.children.iter().find_map(|child| {
                let is_in_cell = is_in_cell != starts_cell(&holder.name, child);
                if std::ptr::eq(child, cell) {
                    return Some(is_in_cell);
                }
                find(child, cell, is_in_cell)
            })
        }
        find(self.element, cell, false).unwrap_or_default()
    }

    /// `holders` are what the nib itself has. Only their classes count for the order.
    fn ends_of(
        &self,
        holders: &[&'a Element],
        sources: Vec<&'a Element>,
        triggering: &[&'a Element],
        anchors: &[(&'static str, &'a str, &'a str)],
    ) -> Result<Vec<&'a str>, String> {
        let own = self.in_controller_nib();
        let points: BTreeSet<&str> = anchors.iter().map(|(_, segue, _)| *segue).collect();
        let mut triggered = Vec::new();
        let connections = triggering.iter().copied().flat_map(declared_connections);
        for segue in connections.filter(|connection| connection.name == "segue") {
            let id = id_of(segue)?;
            if !points.contains(id) {
                triggered.push(id);
            }
        }
        let is_of_cell = !sources
            .first()
            .is_some_and(|root| controller::is_controller(root));
        let mut views = sources.clone();
        views.retain(|view| !own.contains(id_of(view).unwrap_or_default()));
        let previews = previewing::numbered(self.element, &views, is_of_cell)?;
        let declared = declared_by(sources);
        let mut wires = Wires::of(declared.filter(|it| !self.is_in_controller_nib(&own, *it)))?;
        wires.outlets.extend(previews);
        wires.outlets.extend(anchors);
        let segues = self.segues();
        let is_segue = |id: &str| segues.iter().any(|it| it.attribute("id") == Some(id));
        let mut ends = Vec::new();
        for id in wires.sorted_from(self.id, holders).ends() {
            if (points.contains(id) || !is_segue(id)) && !ends.contains(&id) {
                ends.push(id);
            }
        }
        // The segues that views trigger are after everything else.
        ends.extend(triggered);
        Ok(ends)
    }
}

/// A scene whose controller is in the nib of another one.
struct Held<'a> {
    scene: &'a Scene<'a>,
    relationship: &'a str,
    /// The method of the program that makes the controller.
    maker: Option<&'a str>,
}

/// The view a controller loads. One with `nil` has no nib for its view.
fn view_of(controller: &Element) -> Option<&Element> {
    controller
        .children
        .iter()
        .find(|child| child.is_for("view") && child.name != "nil")
}

/// The identifiers of an element and of everything inside it.
fn ids(root: &Element) -> impl Iterator<Item = &str> {
    let all = std::iter::once(root).chain(menu::descendants(root));
    all.filter_map(|element| element.attribute("id"))
}

fn upstream_name(position: usize) -> String {
    format!("UpstreamPlaceholder-{}", position + 1)
}

fn scenes_of(document: &Element) -> Result<Vec<Scene<'_>>, String> {
    let initial = document.attribute("initialViewController");
    document
        .children_named("scenes")
        .flat_map(|scenes| scenes.children_named("scene"))
        .map(|scene| Scene::new(scene, initial))
        .collect()
}

/// Compile a storyboard document.
fn compile_storyboard(document: &Element, context: Context) -> Result<CompiledStoryboard, String> {
    if document.name != "document" {
        return Err(format!("expected a <document>, found <{}>", document.name));
    }

    let initial = document.attribute("initialViewController");
    let scenes = scenes_of(document)?;
    if initial.is_some() && !scenes.is_empty() && !scenes.iter().any(|scene| scene.is_initial) {
        return Err("the entry point names no scene".to_string());
    }
    let context = Context {
        document: Some(document),
        scenes: &scenes,
        ..context
    };
    let Reachable {
        listed,
        loaded,
        order,
    } = reachable(context)?;

    let mut files = Vec::new();
    context.try_each(&scenes, |scene| {
        if loaded.contains(scene.id) {
            refuse_uncompiled(scene.element, context)?;
            scene.refuse_outlets_to_first_responder()?;
            menu::check(scene.element)?;
        }
        if listed.contains(scene.id) {
            files.push(CompiledFile {
                name: format!("{}.nib", scene.name),
                bytes: controller_nib(scene, context)?.write(),
            });
        }
        if let (true, Some(view), Some(name)) = (
            loaded.contains(scene.id),
            scene.view(),
            scene.view_nib_name()?,
        ) {
            files.push(CompiledFile {
                name: format!("{name}.nib"),
                bytes: view_nib(scene, view, context)?.write(),
            });
        }
        Ok(())
    })?;

    let listed: Vec<&Scene> = order
        .into_iter()
        .filter(|scene| listed.contains(scene.id))
        .collect();
    let others = scenes.iter().filter(|scene| loaded.contains(scene.id));
    let others = others.filter(|scene| scene.controller.name == controller::PLACEHOLDER);
    let others: Vec<&Scene> = others.collect();
    files.push(CompiledFile {
        name: "Info.plist".to_string(),
        bytes: index::encode(&listed, &others)?,
    });
    Ok(CompiledStoryboard { files })
}

/// The oldest system that the nibs are for. For an older one, `ibtool` writes more: other
/// nibs beside the first, and what a button without a configuration needs.
const OLDEST_SYSTEM: u32 = 15;

/// A warning if the app also runs on a system that is older than the nibs are for.
pub fn target_warning(minimum_os: Option<&str>) -> Option<String> {
    let version = layout::major_version(minimum_os)?;
    (version < OLDEST_SYSTEM).then(|| {
        format!(
            "the deployment target is {}, but storyboards and xibs are compiled for iOS \
             {OLDEST_SYSTEM} and later: on an older system, a screen can look wrong or fail to load",
            minimum_os.unwrap_or_default()
        )
    })
}

/// What a document says that its compiled form does not hold, one line for each object.
/// The screen still works without it. A scene that nothing leads to says nothing.
pub fn warnings(document: &Element, options: Options) -> Vec<String> {
    let mut document = without_unused_scenes(document);
    text::settle(&mut document);
    if document.child("scenes").is_some() {
        table::settle(&mut document, false);
    }
    let mut warnings = Vec::new();
    if options.encoding(&document) != Encoding::Legacy
        && document.attribute("toolsVersion").is_some()
    {
        variation::normalize_attributes(&mut document, &mut |id, key| {
            warnings.push(format!(
                "Interface Builder omits the {key} variation of {id}"
            ));
        });
    }
    let document = &document;
    if options.is_base {
        text::lost_in_base(document, &mut warnings);
    }
    let source = text::Source {
        plug_in: PlugIn::of(document),
        is_xib: document.child("scenes").is_none(),
    };
    text::left_out(
        document,
        source,
        options.encoding(document).simulator_layout(),
        &mut warnings,
    );
    menu::left_out(document, &mut warnings);
    bar_items::left_out(document, &mut warnings);
    gesture::left_out(document, &mut warnings);
    effect::left_out(document, &mut warnings);
    framework::left_out(document, &mut warnings);
    picker::left_out(document, &mut warnings);
    list_content::left_out(document, &mut warnings);
    segue::left_out(document, &mut warnings);
    connections::warn_of_lost(document, &mut warnings);
    warn_of_missing(document, &mut warnings);
    view_guides::left_out(document, &mut warnings);
    collection::warn_of_left_out(document, &mut warnings);
    table::warn_of_left_out(document, &mut warnings);
    background::left_out(document, &mut warnings);
    for constraint in menu::descendants(document) {
        let is_used =
            constraint.name == "constraint" && constraint.attribute("placeholder") != Some("YES");
        let mut variations = constraint.children_named("variation").filter(|_| is_used);
        if variations.any(|variation| variation.attribute("constant").is_none()) {
            warnings.push(format!(
                "a size class of the constraint {} has no constant, so it changes nothing",
                constraint.attribute("id").unwrap_or_default()
            ));
        }
        let multiplier = constraint.attribute("multiplier").filter(|_| is_used);
        if let Some(text) = multiplier.filter(|text| ratio(text).is_none()) {
            warnings.push(format!(
                "the constraint {} multiplies by '{text}', which counts as 1",
                constraint.attribute("id").unwrap_or_default()
            ));
        }
    }
    warnings
}

pub fn unused_settings(document: &Element) -> Vec<String> {
    unused::settings(&without_unused_scenes(document))
}

/// The document as far as it compiles.
fn without_unused_scenes(document: &Element) -> Element {
    let mut used = document.clone();
    let Ok(scenes) = scenes_of(document) else {
        return used;
    };
    let context = Context {
        document: None,
        resources: None,
        module: None,
        scenes: &scenes,
        is_base: false,
        encoding: Encoding::Legacy,
        imported: None,
        strings: None,
        minimum_os: None,
        plug_in: PlugIn::default(),
        is_colour_matched: true,
        versioned: true,
        size_classes: SizeClasses::default(),
        frames: &layout::Frames::default(),
        others: &RefCell::default(),
    };
    let Ok(Reachable { loaded, .. }) = reachable(context) else {
        return used;
    };
    let is_unused = |element: &Element| {
        scenes
            .iter()
            .any(|scene| scene.element == element && !loaded.contains(scene.id))
    };
    for scenes in used.children.iter_mut().filter(|it| it.name == "scenes") {
        scenes.children.retain(|scene| !is_unused(scene));
    }
    used
}

/// The scenes something leads to, by identifier. `ibtool` leaves the others out.
struct Reachable<'a> {
    /// The ones a program or a segue asks for, which have a nib of their own.
    listed: BTreeSet<&'a str>,
    /// Those, and the ones another scene's nib holds.
    loaded: BTreeSet<&'a str>,
    /// Index entries follow the first visit through segues, including those
    /// in embedded controllers. Files are still emitted in document order.
    order: Vec<&'a Scene<'a>>,
}

fn reachable(context: Context<'_>) -> Result<Reachable<'_>, String> {
    let entry_points = context.scenes.iter().filter(|scene| scene.is_entry_point());
    let mut listed: BTreeSet<&str> = entry_points.map(|scene| scene.id).collect();
    let mut loaded = BTreeSet::new();
    let mut order = Vec::new();
    let mut pending: Vec<&Scene> = context
        .scenes
        .iter()
        .rev()
        .filter(|scene| scene.is_entry_point())
        .collect();
    while let Some(scene) = pending.pop() {
        if !loaded.insert(scene.id) {
            continue;
        }
        order.push(scene);
        let start = pending.len();
        pending.extend(scene.held(context)?.iter().map(|held| held.scene));
        for segue in scene.segues() {
            if segue.attribute("kind") != Some("unwind") {
                let destination = context.destination(segue)?;
                listed.insert(destination.id);
                pending.push(destination);
            }
        }
        pending[start..].reverse();
    }
    Ok(Reachable {
        listed,
        loaded,
        order,
    })
}

/// Refuse a scene that uses something this does not compile.
///
/// A refresh control left out gives a screen that does not respond, so the build stops
/// instead.
fn refuse_uncompiled(element: &Element, context: Context) -> Result<(), String> {
    let refused = match element.name.as_str() {
        "frame" => Some(element),
        _ if variation::refused(element).is_some() => variation::refused(element),
        // `menu::object` checks what is inside.
        "menu" if element.is_for("menu") => return Ok(()),
        "menu" => Some(element),
        "gestureRecognizers" => element.children.first(),
        "objects" => element.children.iter().find(|object| {
            !beside::is_compiled(object)
                && !controller::COMPILED.contains(&object.name.as_str())
                && !["placeholder", "exit", controller::PLACEHOLDER].contains(&object.name.as_str())
        }),
        name if !menu::HOLDERS.contains(&name) && element.child("menu").is_some() => {
            element.child("menu")
        }
        name => element.children_named("attributedString").find(|text| {
            !matches!(
                (name, text.attribute("key")),
                // Comments on an object.
                (_, Some("userComments"))
                    | ("label" | "textField" | "textView", Some("attributedText"))
                    | ("state" | "refreshControl", Some("attributedTitle"))
                    | (
                        "buttonConfiguration",
                        Some("attributedTitle" | "attributedSubtitle")
                    )
            )
        }),
    };
    match refused {
        Some(refused) => Err(format!("<{}> is not supported yet", refused.name)),
        None => context.try_each(&element.children, |it| refuse_uncompiled(it, context)),
    }
}

/// The parts of a view that are compiled for all of them, or that `ibtool` leaves out.
const VIEW_PARTS: [&str; 15] = [
    "rect",
    "autoresizingMask",
    "color",
    "connections",
    "constraints",
    "accessibility",
    "directionalEdgeInsets",
    "edgeInsets",
    "gestureRecognizers",
    "inset",
    "size",
    "point",
    "viewLayoutGuide",
    "userDefinedRuntimeAttributes",
    "variation",
];

/// Whether only the canvas of Interface Builder uses a part of an element: a simulated bar,
/// the size to draw a view at, or the place of the view. Or whether it says nothing, like the
/// `<animations/>` of Xcode 6.
fn is_for_canvas(part: &Element) -> bool {
    let key = part.attribute("key").unwrap_or_default();
    part.name.starts_with("simulated")
        || key.starts_with("simulated")
        || key == "canvasLocation"
        || (part.name == "animations" && part.children.is_empty())
}

/// Refuse what an element has that is not of these kinds and not under these keys.
/// [`refuse_uncompiled`] has checked the attributed strings.
fn refuse_others(element: &Element, known: &[&str], keys: &[&str]) -> Result<(), String> {
    let refused = element.children.iter().find(|child| {
        let key = child.attribute("key").unwrap_or_default();
        child.name != "attributedString"
            && !known.contains(&child.name.as_str())
            && !keys.contains(&key)
            && !is_for_canvas(child)
    });
    match refused {
        Some(refused) => {
            let key = refused.attribute("key").map(|key| format!(" for {key}"));
            Err(format!(
                "a <{}>{} of a <{}> is not supported yet",
                refused.name,
                key.unwrap_or_default(),
                element.name
            ))
        }
        None => Ok(()),
    }
}

/// A rectangle as the nib holds it: a `07` marker and four doubles.
fn rect(x: f64, y: f64, width: f64, height: f64) -> Value {
    let mut bytes = vec![0x07];
    for value in [x, y, width, height] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Value::Bytes(bytes)
}

/// A point, the same way.
fn point(x: f64, y: f64) -> Value {
    let mut bytes = vec![0x07];
    for value in [x, y] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Value::Bytes(bytes)
}

/// A number, in the narrowest form that holds it, as `ibtool` writes one.
fn number(value: i64) -> Value {
    match value {
        0..=0x7f => Value::Small(value as u8),
        0x80..=0x7fff => Value::Short(value as i16),
        0x8000..=0x7fff_ffff => Value::Long(value as i32),
        _ => Value::Eight(value.to_le_bytes()),
    }
}

/// What a number object holds, however it is written.
fn as_double(value: &Value) -> Option<f64> {
    match value {
        Value::Small(value) => Some((*value).into()),
        Value::Short(value) => Some((*value).into()),
        Value::Long(value) => Some((*value).into()),
        Value::Eight(bytes) => i32::try_from(i64::from_le_bytes(*bytes))
            .ok()
            .map(Into::into),
        Value::Double(value) => Some(*value),
        _ => None,
    }
}

/// A referenced object, which most attributes express as an integer index.
fn at(index: usize) -> Value {
    Value::Integer(index as i32)
}

/// Where a view is and how large: x, y, width and height.
type Frame = (f64, f64, f64, f64);

/// The frame an element carries, with IB's defaults when it has none.
fn frame_of(element: &Element) -> Frame {
    let rect = keyed(element, "rect", "frame");
    let read = |key: &str| -> f64 {
        rect.and_then(|rect| rect.attribute(key))
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.0)
    };
    (read("x"), read("y"), read("width"), read("height"))
}

/// The objects the loader passes in, each a proxy naming what it stands for.
fn proxies(graph: &mut Graph, placeholders: &[(&str, Option<&str>)]) -> Vec<usize> {
    let mut proxies = Vec::new();
    for (name, id) in placeholders {
        let string = graph.string(name);
        let proxy = graph.add(
            "UIProxyObject",
            vec![("UIProxiedObjectIdentifier", at(string))],
        );
        if let Some(id) = id {
            graph.ids.insert(id.to_string(), proxy);
        }
        proxies.push(proxy);
    }
    proxies
}

/// A connection that sets a property of one object to another.
fn outlet(graph: &mut Graph, property: &str, source: usize, destination: usize) -> usize {
    let name = graph.string(property);
    graph.add(
        "UIRuntimeOutletConnection",
        vec![
            ("UILabel", at(name)),
            ("UISource", at(source)),
            ("UIDestination", at(destination)),
        ],
    )
}

/// The connections that start at an element.
fn declared_connections(element: &Element) -> impl Iterator<Item = &Element> {
    element
        .children_named("connections")
        .flat_map(|connections| &connections.children)
}

/// Every connection an element and what it holds declare, each with the element
/// that declares it. The bars of a table and a background view come first, and what is in the
/// bars after the view.
fn connections_in(element: &Element) -> Vec<(&Element, &Element)> {
    let mut found: Vec<(&Element, &Element)> = declared_connections(element)
        .map(|connection| (element, connection))
        .collect();
    // A command of a menu has its action itself.
    let children = element.children.iter();
    let mut children: Vec<&Element> = children.filter(|child| child.name != "menu").collect();
    children.sort_by_key(|child| bar_items::segue_rank(child));
    for child in children {
        found.extend(connections_in(child));
    }
    found
}

/// The views an element holds, the sections of a table, and the objects at the top of a
/// xib. `ibtool` has the cells of a section from the last to the first.
fn held_views(element: &Element) -> Vec<&Element> {
    match element.name.as_str() {
        "objects" => element.children.iter().collect(),
        "tableView" => {
            let refresh = picker::refresh_control_of(element).into_iter();
            let views = refresh.chain(table::bars(element));
            views.chain(table::sections(element)).collect()
        }
        "tableViewSection" => table::cells(element).iter().rev().collect(),
        "tableViewCell" => element
            .child("tableViewCellContentView")
            .into_iter()
            .collect(),
        "collectionViewCell" => collection::content_view(element).into_iter().collect(),
        "visualEffectView" => effect::content_view(element).into_iter().collect(),
        "collectionView" => background::of(element).into_iter().collect(),
        _ if controller::is_controller(element) => view_of(element).into_iter().collect(),
        _ => {
            let mut held = bar_items::held(element);
            held.extend(subviews(element));
            held
        }
    }
}

/// An element and the views inside it, each after every view that is less deep. The cells
/// that programs ask for come after all the others, and the cells inside them later still.
/// `is_in_cell` is the one of [`walk`].
fn by_depth(root: &Element, is_in_cell: bool) -> Vec<&Element> {
    let mut order = Vec::new();
    let mut roots = vec![(root, is_in_cell)];
    while !roots.is_empty() {
        let mut cells = Vec::new();
        for root in roots {
            let mut views = vec![root];
            let mut next = 0;
            while let Some((element, is_in_cell)) = views.get(next).copied() {
                let mut held = held_views(element);
                let mut own: Vec<&Element> = prototypes(element).collect();
                if is_in_cell {
                    held.reverse();
                    own.reverse();
                }
                cells.extend(own.into_iter().map(|cell| (cell, !is_in_cell)));
                let is_in_cell = is_in_cell != (element.name == "tableViewSection");
                views.extend(held.into_iter().map(|view| (view, is_in_cell)));
                next += 1;
            }
            order.extend(views.into_iter().map(|(element, _)| element));
        }
        roots = cells;
    }
    order
}

/// The views a program asks a table or a collection view for, each of which has its own nib.
fn prototypes(view: &Element) -> impl Iterator<Item = &Element> {
    table::prototypes(view).chain(collection::prototypes(view))
}

/// Everything inside an element, also in the cells that have a nib of their own or would have
/// one. This is the order in which `ibtool` counts what is outside a nib: what one view holds,
/// and then what each of those holds, the last of them first.
fn with_cells(root: &Element, is_reversed: bool) -> Vec<&Element> {
    let mut order = vec![root];
    let mut pending = vec![root];
    while let Some(element) = pending.pop() {
        let mut held = held_views(element);
        held.extend(table::declared(element).chain(collection::parts(element)));
        if is_reversed && element.name != "tableViewSection" {
            held.reverse();
        }
        order.extend(&held);
        pending.extend(held);
    }
    order
}

/// The views that a program cannot ask for, because they have no reuse identifier.
fn left_out(view: &Element) -> impl Iterator<Item = &Element> {
    table::left_out(view).chain(collection::left_out(view))
}

/// An element and the views inside it, each before what it holds.
fn in_document(root: &Element) -> Vec<&Element> {
    let mut order = vec![root];
    order.extend(held_views(root).into_iter().flat_map(in_document));
    order
}

/// An element and the views inside it: what one holds together, and then what each of
/// those holds, the last of them first. `ibtool` takes connections that are otherwise equal in
/// this order, and accessibility settings. In a xib it takes them [`in_document`].
fn from_the_last(root: &Element) -> Vec<&Element> {
    walk(root, false, false)
}

/// Whether one more cell is around a view than around what holds it, by the name of the holder.
/// In a cell, `ibtool` has the views the other way round, and in a cell inside that one the
/// first way again. A cell that is an ordinary header or subview does not count, and a view
/// beside a controller counts as a cell.
fn starts_cell(holder: &str, view: &Element) -> bool {
    match holder {
        "prototypes" | "cells" => true,
        "collectionView" => view.name == "collectionReusableView",
        "objects" => !controller::is_controller(view),
        _ => false,
    }
}

/// `is_in_cell` is whether an odd number of cells is around what the root holds.
fn walk(root: &Element, is_in_cell: bool, is_mirrored: bool) -> Vec<&Element> {
    let mut order = vec![root];
    let mut pending = vec![(root, is_in_cell)];
    while let Some((element, is_in_cell)) = pending.pop() {
        let mut held = if element.name == "tableView" {
            let sections = table::sections(element).iter().rev();
            pending.extend(sections.map(|section| (section, is_in_cell)));
            let refresh = picker::refresh_control_of(element).into_iter();
            refresh.chain(table::bars(element)).collect()
        } else {
            held_views(element)
        };
        // The cells of a section are never the other way round.
        if (is_in_cell || is_mirrored) && element.name != "tableViewSection" {
            held.reverse();
        }
        order.extend(&held);
        let is_in_cell = is_in_cell != (element.name == "tableViewSection");
        pending.extend(held.into_iter().map(|view| (view, is_in_cell)));
    }
    order
}

/// The rank of what a nib only refers to.
const OUTSIDE: usize = 9;

/// Where the class of an object comes among the ones a nib connects. `ibtool` sorts by the
/// names of its own classes, which an object with a class of the app keeps.
fn class_rank(element: &Element) -> usize {
    [
        "arscnView",
        "arskView",
        "avPlayerViewController",
        "glkView",
        "glkViewController",
        "constraint",
        "lookAroundViewController",
        "mapView",
        "mtkView",
        "", // This is `OUTSIDE`.
        "sceneKitView",
        "skView",
        "activityIndicatorView",
        "barButtonItem",
        "barButtonItemGroup",
        "button",
        "collectionReusableView",
        "collectionView",
        "collectionViewCell",
        "collectionViewCellContentView",
        "collectionViewController",
        "collectionViewFlowLayout",
        "collectionViewLayout",
        "colorWell",
        "command",
        "containerView",
        "control",
        "customObject",
        "datePicker",
        "gestureRecognizer",
        "imagePickerController",
        "imageView",
        "label",
        "pongPressGestureRecognizer", // `ibtool` calls it a long press.
        "menu",
        "navigationBar",
        "navigationController",
        "navigationItem",
        "pageControl",
        "pageViewController",
        "panGestureRecognizer",
        "pasteControl",
        "pickerView",
        "pinchGestureRecognizer",
        "progressView",
        "refreshControl",
        "rotationGestureRecognizer",
        "screenEdgePanGestureRecognizer",
        "scrollView",
        "searchBar",
        "segmentedControl",
        "slider",
        "splitViewController",
        "stackView",
        "stepper",
        "swipeGestureRecognizer",
        "switch",
        "tabBar",
        "tabBarController",
        "tabBarItem",
        "tableView",
        "tableViewCell",
        "tableViewCellContentView",
        "tableViewController",
        "tapGestureRecognizer",
        "textField",
        "textView",
        "toolbar",
        "view",
        "viewController",
        "viewLayoutGuide",
        "visualEffectView",
        "webView",
        "wkWebView",
    ]
    .iter()
    .position(|name| *name == element.name)
    .unwrap_or(OUTSIDE)
}

/// The rank of each element and of what it holds, by identifier.
fn class_ranks<'a>(element: &'a Element, ranks: &mut BTreeMap<&'a str, usize>) {
    let id = element.attribute("id");
    ranks.extend(id.map(|id| (id, class_rank(element))));
    for child in &element.children {
        class_ranks(child, ranks);
    }
}

/// What stands for the file's owner of a scene, which has no identifier in the document.
const OWNER: &str = "IBFilesOwner";

/// One object in an outlet collection.
struct Collected<'a> {
    source: &'a str,
    property: &'a str,
    destination: &'a str,
    class: &'a str,
    appends: bool,
}

/// What a nib connects, each end by its identifier in the document.
#[derive(Default)]
struct Wires<'a> {
    collected: Vec<Collected<'a>>,
    /// The property, the source and the destination of each.
    outlets: Vec<(&'a str, &'a str, &'a str)>,
    /// The event, the selector, the source and the destination of each.
    actions: Vec<(i64, &'a str, &'a str, &'a str)>,
}

/// The connections of a nib as objects in it, in the order `ibtool` lists them.
struct Written {
    collections: Vec<usize>,
    outlets: Vec<usize>,
    actions: Vec<usize>,
}

/// The connections that each of these elements declares, with the element.
fn declared_by(sources: Vec<&Element>) -> impl Iterator<Item = (&Element, &Element)> {
    sources
        .into_iter()
        .flat_map(|source| declared_connections(source).map(move |connection| (source, connection)))
}

impl<'a> Wires<'a> {
    fn of(declared: impl Iterator<Item = (&'a Element, &'a Element)>) -> Result<Wires<'a>, String> {
        let mut wires = Wires::default();
        for (source, connection) in declared {
            // The outlets of previews have an order of their own.
            if [previewing::STORAGE, previewing::REGISTRANT].contains(&connection.name.as_str()) {
                continue;
            }
            // The controller performs its own segues.
            if connection.name != "segue" {
                wires.add(source, connection)?;
            } else if !controller::is_controller(source) {
                wires.add_segue(source, connection)?;
            }
        }
        Ok(wires)
    }

    /// Add the segue that a view triggers: a connection to its template.
    fn add_segue(&mut self, source: &'a Element, segue: &'a Element) -> Result<(), String> {
        let (from, template) = (id_of(source)?, id_of(segue)?);
        match source.name.as_str() {
            "containerView" => self.outlets.push(("containerView", template, from)),
            "tableViewCell" | "collectionViewCell" => {
                let property = table::segue_property(segue)?;
                let mut outlets = self.outlets.iter();
                if outlets.any(|(name, source, _)| (*name, *source) == (property, from)) {
                    return Err("a second <segue> from one cell is not supported".to_string());
                }
                self.outlets.push((property, from, template));
            }
            _ => {
                let mut actions = self.actions.iter();
                if actions
                    .any(|(_, selector, source, _)| (*selector, *source) == ("perform:", from))
                {
                    return Err("a second <segue> from one control is not supported".to_string());
                }
                self.actions
                    .push((segue::trigger(source)?, "perform:", from, template));
            }
        }
        Ok(())
    }

    fn add(&mut self, source: &'a Element, connection: &'a Element) -> Result<(), String> {
        let kind = connection.name.as_str();
        let from = id_of(source)?;
        let required = |name: &str| {
            connection
                .attribute(name)
                .ok_or_else(|| format!("an <{kind}> of {from} has no {name}"))
        };
        match kind {
            "outlet" => {
                let to = required("destination")?;
                self.outlets.push((required("property")?, from, to));
            }
            "outletCollection" => {
                let property = required("property")?;
                let to = required("destination")?;
                let is_of_a_view = property == "gestureRecognizers"
                    && !controller::is_controller(source)
                    && !gesture::is_recognizer(source);
                self.collected.push(Collected {
                    source: from,
                    property,
                    destination: to,
                    class: connection.attribute("collectionClass").unwrap_or("NSArray"),
                    appends: is_of_a_view || connection.attribute("appends") == Some("YES"),
                });
            }
            "action" => {
                let event = match source.name.as_str() {
                    "barButtonItem" => 0,
                    _ if gesture::is_recognizer(source) => 0,
                    _ => control_event(required("eventType")?)?,
                };
                let to = required("destination")?;
                self.actions.push((event, required("selector")?, from, to));
            }
            _ => return Err(format!("<{kind}> is not supported yet")),
        }
        Ok(())
    }

    fn extend(&mut self, other: Wires<'a>) {
        self.collected.extend(other.collected);
        self.outlets.extend(other.outlets);
        self.actions.extend(other.actions);
    }

    /// Bring them in the order `ibtool` lists them: collections, then outlets, each by name,
    /// then the actions by event and name. Those that are the same go by the class of the
    /// source and then of the destination. The collections of one object stay in the order of
    /// the document.
    fn sort(&mut self, ranks: &BTreeMap<&str, usize>) {
        self.sort_from(&[], ranks);
    }

    /// The same, but the outlets of the controllers `first` are before all others, and their other
    /// connections before those that have the same name.
    fn sort_from(&mut self, first: &[&str], ranks: &BTreeMap<&str, usize>) {
        let rank = |id: &str| ranks.get(id).copied().unwrap_or(OUTSIDE);
        let source = |id: &str| (!first.contains(&id), rank(id));
        self.merge_collected(source, rank);
        self.outlets.sort_by_key(|(property, from, to)| {
            (!first.contains(from), *property, rank(from), rank(to))
        });
        self.actions
            .sort_by_key(|(event, selector, from, to)| (*event, *selector, source(from), rank(to)));
    }

    /// Merge the collections of all objects by name, but keep what is in those of one object in the
    /// order of the document. When the two contradict each other, `ibtool` does not always give the
    /// same order.
    fn merge_collected(
        &mut self,
        source_rank: impl Fn(&str) -> (bool, usize),
        rank: impl Fn(&str) -> usize,
    ) {
        // Each waits for those of the same object before it, so it goes by the last of their names.
        let mut last: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
        let mut sources = BTreeMap::new();
        let collected = std::mem::take(&mut self.collected).into_iter();
        let mut keyed: Vec<_> = collected
            .map(|it| {
                let own = (it.property, rank(it.destination));
                let name = last.entry(it.source).or_insert(own);
                if it.property > name.0 {
                    *name = own;
                }
                let next = sources.len();
                let position = *sources.entry(it.source).or_insert(next);
                ((name.0, source_rank(it.source), name.1, position), it)
            })
            .collect();
        keyed.sort_by_key(|(key, _)| *key);
        self.collected = keyed.into_iter().map(|(_, it)| it).collect();
    }

    /// Bring them in the order in which a scene numbers what the nib of its view refers to.
    /// With a view that has recognizers of several classes, the order of `ibtool` follows from
    /// the identifiers of the connections too. It only decides how the nib numbers them.
    fn sorted_from(mut self, first: &str, elements: &[&Element]) -> Wires<'a> {
        let mut ranks = BTreeMap::new();
        for element in elements {
            class_ranks(element, &mut ranks);
        }
        self.sort_from(&[first], &ranks);
        self
    }

    /// Bring them in that order for a nib that has what is in `elements`, but only refers to
    /// what is `outside`. In a xib, the elements hold controllers.
    fn sorted(mut self, elements: &[&Element], outside: &BTreeSet<&str>) -> Wires<'a> {
        let mut ranks = BTreeMap::new();
        let held = elements.iter().filter(|element| element.name == "objects");
        let held = held.flat_map(|objects| &objects.children);
        let controllers = held.filter(|object| controller::is_controller(object));
        let controllers: Vec<&str> = controllers.filter_map(|it| it.attribute("id")).collect();
        for element in elements {
            class_ranks(element, &mut ranks);
        }
        ranks.retain(|id, _| !outside.contains(id));
        self.sort_from(&controllers, &ranks);
        self
    }

    /// The source and the destination of each one.
    fn ends(&self) -> Vec<&'a str> {
        let collected = self.collected.iter();
        let collected = collected.flat_map(|it| [it.source, it.destination]);
        let outlets = self.outlets.iter().flat_map(|(_, from, to)| [*from, *to]);
        let actions = self
            .actions
            .iter()
            .flat_map(|(_, _, from, to)| [*from, *to]);
        collected.chain(outlets).chain(actions).collect()
    }

    /// Make the objects for them.
    fn write(self, graph: &mut Graph) -> Result<Written, String> {
        let ends = |graph: &Graph, from: &str, to: &str| -> Result<_, String> {
            let object = |id: &str| {
                graph.ids.get(id).copied().ok_or_else(|| {
                    format!("{from} is connected to {to}, and this cannot find {id}")
                })
            };
            let (source, destination) = (object(from)?, object(to)?);
            if graph.objects[destination].class == "_UILayoutGuide" {
                return Err(format!(
                    "a connection of {from} goes to a layout guide of a controller"
                ));
            }
            Ok((source, destination))
        };
        let mut written = Written {
            collections: Vec::new(),
            outlets: Vec::new(),
            actions: Vec::new(),
        };
        // A collection has the place of the first object in it.
        let mut positions = BTreeMap::new();
        let mut collections: Vec<(&Collected, Vec<&str>)> = Vec::new();
        for it in &self.collected {
            let next = collections.len();
            let position = *positions.entry((it.source, it.property)).or_insert(next);
            if position == next {
                collections.push((it, Vec::new()));
            }
            collections[position].1.push(it.destination);
        }
        for (collection, destinations) in collections {
            let from = collection.source;
            let mut destinations = destinations
                .into_iter()
                .map(|to| Ok(ends(graph, from, to)?.1))
                .collect::<Result<Vec<_>, String>>()?;
            // What is outside the nib is the last, in the order the nib refers to it.
            destinations.sort_by_key(|object| {
                let is_outside = graph.objects[*object].class == "UIProxyObject";
                is_outside.then_some(*object)
            });
            let source = graph.ids[from];
            let name = graph.string(collection.property);
            let destinations = graph.collection("NSMutableArray", &destinations);
            let class = graph.string(collection.class);
            written.collections.push(graph.add(
                "UIRuntimeOutletCollectionConnection",
                vec![
                    ("UILabel", at(name)),
                    ("UISource", at(source)),
                    ("UIDestination", at(destinations)),
                    ("runtimeCollectionClassName", at(class)),
                    (
                        "addsContentToExistingCollection",
                        boolean(collection.appends),
                    ),
                ],
            ));
        }
        for (property, from, to) in self.outlets {
            let (source, destination) = ends(graph, from, to)?;
            let outlet = outlet(graph, property, source, destination);
            written.outlets.push(outlet);
        }
        for (event, selector, from, to) in self.actions {
            let (source, destination) = ends(graph, from, to)?;
            let selector = graph.string(selector);
            let mut attributes = vec![
                ("UILabel", at(selector)),
                ("UISource", at(source)),
                ("UIDestination", at(destination)),
            ];
            // The action of a command, a button in a bar or a recognizer has none.
            if event != 0 {
                attributes.push(("UIEventMask", number(event)));
            }
            let action = graph.add("UIRuntimeEventConnection", attributes);
            written.actions.push(action);
        }
        Ok(written)
    }
}

/// Refuse the connections of anything that cannot have them here.
fn refuse_other_sources(element: &Element) -> Result<(), String> {
    let mut known = from_the_last(element);
    for controller in std::iter::once(element).chain(&element.children) {
        if controller::is_controller(controller) {
            known.extend(bar_items::order(controller));
        }
    }
    // The nib of the controller has the connections of its bars, and the nib of a cell that a
    // program asks for has the cell's own.
    let views = known.iter();
    let apart = views.flat_map(|view| prototypes(view).chain(left_out(view)));
    let apart: Vec<&Element> = apart
        .flat_map(connections_in)
        .map(|(source, _)| source)
        .collect();
    known.extend(apart);
    known.extend(bar_items::bars(element));
    // `segue::template` has checked the ones of segues.
    let missed = connections_in(element).into_iter().find(|(source, _)| {
        source.name != "segue" && !known.iter().any(|known| std::ptr::eq(*known, *source))
    });
    match missed {
        Some((source, _)) => Err(format!(
            "the connections of a <{}> are not supported yet",
            source.name
        )),
        None => Ok(()),
    }
}

/// The connections declared inside an element, without the ones that are in the nib of the
/// controller of `scene`. That is for the nib of its view, which the controller loads.
/// `sources` are what can have some, in the order that counts for those that are otherwise
/// equal.
fn connections<'a>(
    graph: &mut Graph,
    element: &Element,
    mut sources: Vec<&'a Element>,
    scene: Option<&Scene<'a>>,
) -> Result<Vec<usize>, String> {
    refuse_other_sources(element)?;
    let mut parts = vec![element];
    if let Some(scene) = scene {
        parts = scene.parts();
        sources.extend(scene.beside_sources(true)?);
        // What is outside the nib has the order in which the nib refers to it.
        let upstream = scene.upstream()?;
        sources.sort_by_key(|source| {
            let mut outside = upstream.iter();
            let position = outside.position(|id| source.attribute("id") == Some(id));
            position.unwrap_or(usize::MAX)
        });
    }
    let mut wires = Wires::default();
    if let Some(view) = scene.and_then(Scene::view) {
        wires.outlets.push(("view", OWNER, id_of(view)?));
    }
    if graph.context.is_xib() {
        for (command, action) in sources.iter().flat_map(|source| menu::sent(source)) {
            let selector = action.attribute("selector").unwrap_or_default();
            let destination = action.attribute("destination").unwrap_or_default();
            let action = (0, selector, id_of(command)?, destination);
            wires.actions.push(action);
        }
    }
    let own = scene.map(Scene::in_controller_nib).unwrap_or_default();
    let root = scene.map_or(element, |scene| scene.element);
    let mut views = sources.clone();
    views.retain(|view| !own.contains(id_of(view).unwrap_or_default()));
    let is_cell = element.name != "objects" && scene.is_none();
    wires
        .outlets
        .extend(previewing::listed(root, &views, is_cell)?);
    let declared = declared_by(sources)
        .filter(|declared| !scene.is_some_and(|scene| scene.is_in_controller_nib(&own, *declared)));
    wires.extend(Wires::of(declared)?);
    wires.outlets.extend(
        scene
            .into_iter()
            .flat_map(|scene| scene.anchors(&own, false)),
    );
    let written = wires.sorted(&parts, &own).write(graph)?;
    Ok([written.collections, written.outlets, written.actions].concat())
}

/// The `UIControl.Event` bit an action's event has.
fn control_event(name: &str) -> Result<i64, String> {
    let bit = match name {
        "touchDown" => 0,
        "touchDownRepeat" => 1,
        "touchDragInside" => 2,
        "touchDragOutside" => 3,
        "touchDragEnter" => 4,
        "touchDragExit" => 5,
        "touchUpInside" => 6,
        "touchUpOutside" => 7,
        "touchCancel" => 8,
        "valueChanged" => 12,
        "primaryActionTriggered" => 13,
        "editingDidBegin" => 16,
        "editingChanged" => 17,
        "editingDidEnd" => 18,
        "editingDidEndOnExit" => 19,
        other => return Err(format!("the control event '{other}' is not supported yet")),
    };
    Ok(1 << bit)
}

fn boolean(value: bool) -> Value {
    if value { Value::Empty } else { Value::Flag }
}

// ---- What each kind of view carries ----

/// The element name that stands for a stock class.
fn class_for_element(name: &str) -> Result<&'static str, String> {
    Ok(match name {
        "view" | "containerView" => "UIView",
        "label" => "UILabel",
        "button" => "UIButton",
        "textField" => "UITextField",
        "imageView" => "UIImageView",
        "tableView" => "UITableView",
        "collectionView" => "UICollectionView",
        "collectionReusableView" => "UICollectionReusableView",
        "collectionViewCell" => "UICollectionViewCell",
        "collectionViewCellContentView" => "UIView",
        "tableViewCell" => "UITableViewCell",
        "tableViewCellContentView" => "UITableViewCellContentView",
        "scrollView" => "UIScrollView",
        "textView" => "UITextView",
        "searchBar" => "UISearchBar",
        "navigationBar" => "UINavigationBar",
        "tabBar" => "UITabBar",
        "toolbar" => "UIToolbar",
        "stackView" => "UIStackView",
        "control" => "UIControl",
        "switch" => "UISwitch",
        "slider" => "UISlider",
        "stepper" => "UIStepper",
        "progressView" => "UIProgressView",
        "pageControl" => "UIPageControl",
        "segmentedControl" => "UISegmentedControl",
        "datePicker" => "UIDatePicker",
        "pickerView" => "UIPickerView",
        "colorWell" => "UIColorWell",
        "pasteControl" => "UIPasteControl",
        "refreshControl" => "UIRefreshControl",
        "activityIndicatorView" => "UIActivityIndicatorView",
        "visualEffectView" => "UIVisualEffectView",
        other => match framework::class(other) {
            Some(class) => class,
            None => return Err(format!("<{other}> is not supported yet")),
        },
    })
}

/// The mask of a view that keeps its size and its distance to the top and the left.
const FIXED: u8 = 4 | 32;

/// A view's autoresizing mask. One that says nothing keeps its place from the top
/// left, which is what Interface Builder draws.
fn autoresizing(element: &Element, simulator: bool) -> u8 {
    match (element.name.as_str(), element.attribute("key")) {
        ("tabBar", Some("tabBar")) => return 2 | 8,
        ("navigationBar", Some("navigationBar")) => return 2,
        _ => {}
    }
    let Some(mask) = element.child("autoresizingMask") else {
        return FIXED;
    };
    // The bits of `UIView.AutoresizingMask`.
    let mask = [
        ("flexibleMinX", 1),
        ("widthSizable", 2),
        ("flexibleMaxX", 4),
        ("flexibleMinY", 8),
        ("heightSizable", 16),
        ("flexibleMaxY", 32),
    ]
    .into_iter()
    .filter(|(name, _)| mask.attribute(name) == Some("YES"))
    .map(|(_, bit)| bit)
    .sum();
    match (element.name.as_str(), mask) {
        ("toolbar", 0) if !simulator || element.is_for("toolbar") => 2 | 8,
        (_, mask) => mask,
    }
}

/// What every control has: its state, where its content sits, and what it shows.
fn control_attributes(
    graph: &mut Graph,
    element: &Element,
    attributes: &mut Attributes,
) -> Result<(), String> {
    for (name, value, key) in [
        ("highlighted", "YES", "UIHighlighted"),
        ("selected", "YES", "UISelected"),
        ("enabled", "NO", "UIDisabled"),
    ] {
        if element.attribute(name) == Some(value)
            && !(name == "highlighted"
                && graph.context.simulator_layout()
                && element.attribute("enabled") == Some("NO"))
        {
            attributes.push((key, Value::Empty));
        }
    }
    let vertical = choice(
        element,
        "contentVerticalAlignment",
        &["center", "top", "bottom", "fill"],
    )?;
    if let Some(alignment) = vertical {
        attributes.push(("UIContentVerticalAlignment", alignment.clone()));
        attributes.push(("UIContentVerticalAlignment2", alignment));
    }
    let horizontal = choice(
        element,
        "contentHorizontalAlignment",
        &["center", "left", "right", "fill", "leading", "trailing"],
    )?;
    // Only the toolchain encoder gives compact pickers a trailing default.
    let trailing = picker::is_compact(element) && !graph.context.simulator_layout();
    let horizontal = horizontal.or(trailing.then_some(Value::Small(5)));
    attributes.extend(horizontal.map(|alignment| ("UIContentHorizontalAlignment", alignment)));
    let is = |name: &str| element.attribute(name) == Some("YES");
    let has_pointer = match element.name.as_str() {
        "button" => is("pointerInteraction"),
        name => name == "segmentedControl",
    };
    if has_pointer {
        attributes.push(("UIPointerInteractionEnabled", Value::Empty));
    }
    if graph.context.simulator_layout() && menu::of(element).is_some() {
        attributes.push(("UIContextMenuIsEnabled", Value::Empty));
    }
    if is("showsMenuAsPrimaryAction")
        && !(graph.context.simulator_layout() && element.name == "switch")
    {
        attributes.push(("UIContextMenuIsPrimary", Value::Empty));
    }
    if let Some(tip) = text_of(element, "toolTip")?
        && !graph.context.simulator_layout()
    {
        attributes.push(("UIToolTip", at(graph.string(&tip))));
    }
    Ok(())
}

/// What a view tree shares while its views are being built.
#[derive(Default)]
struct Scope<'a> {
    /// Every item a constraint relates. A view that none does keeps its frame.
    constrained: BTreeSet<&'a str>,
    /// The size classes that have or do not have a view.
    presence: variation::Presence<'a>,
    /// The labels that UIKit fills in, in a cell of one of its styles.
    cell_labels: BTreeSet<&'a str>,
    /// The content views of the cells of a collection view.
    collection_content: BTreeSet<&'a str>,
    /// The content view of each effect view, with that view.
    effect_content: BTreeMap<&'a str, &'a Element>,
    /// What the constraints of ordinary views relate, with the constraint.
    related_outside: BTreeMap<&'a str, &'a Element>,
    /// The view that each text view is in, which can have its tint. The bars of a table are
    /// not in here.
    text_view_holders: BTreeMap<&'a str, &'a Element>,
    /// The empty identifier the placeholder guides share.
    unnamed: usize,
    /// The scene whose controller loads the view.
    scene: Option<&'a Scene<'a>>,
    /// The scene that has the cell whose nib this is.
    around: Option<&'a Scene<'a>>,
    /// The view that all the others are in.
    root: Option<&'a Element>,
    /// Whether that view is in a bar.
    is_in_bar: bool,
}

impl Scope<'_> {
    fn is_root(&self, view: &Element) -> bool {
        self.root.is_some_and(|root| std::ptr::eq(root, view))
    }
}

/// An inset, which the document gives as the edges of a rectangle: top, left,
/// bottom, right.
fn inset(element: &Element, key: &str) -> Result<Option<Value>, String> {
    let Some(inset) = keyed(element, "inset", key) else {
        return Ok(None);
    };
    let edge = |name| number_attribute(inset, name).map(|edge| edge.unwrap_or(0.0));
    Ok(Some(rect(
        edge("minY")?,
        edge("minX")?,
        edge("maxY")?,
        edge("maxX")?,
    )))
}

fn size_of(element: &Element, key: &str) -> Result<Option<Value>, String> {
    let Some(size) = keyed(element, "size", key) else {
        return Ok(None);
    };
    let side = |name| number_attribute(size, name).map(|side| side.unwrap_or(0.0));
    Ok(Some(point(side("width")?, side("height")?)))
}

/// A property that is text. One with a line break or a space at its end is in a
/// child of its own.
fn text_of(element: &Element, key: &str) -> Result<Option<String>, String> {
    if let Some(text) = element.attribute(key) {
        return Ok(Some(text.to_string()));
    }
    let Some(child) = keyed(element, "string", key).or(keyed(element, "mutableString", key)) else {
        return Ok(None);
    };
    decoded(child)
        .map(Some)
        .map_err(|error| format!("the {key} of a <{}> {error}", element.name))
}

/// The text of an element. One that starts or ends with a space is in base64, without the
/// `=` at its end. `ibtool` finds no text in one that has them.
fn decoded(element: &Element) -> Result<String, &'static str> {
    if element.attribute("base64-UTF8") != Some("YES") {
        return Ok(element.text.clone());
    }
    let encoded: String = element.text.split_whitespace().collect();
    STANDARD
        .decode(&encoded)
        .or_else(|_| STANDARD_NO_PAD.decode(&encoded))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|text| text::as_written(&text))
        .ok_or("is not valid base64")
}

/// The child of a kind that gives the property `key`.
fn keyed<'a>(element: &'a Element, kind: &'a str, key: &str) -> Option<&'a Element> {
    element.children_named(kind).find(|child| child.is_for(key))
}

/// The space between the edges of a view and its margins.
#[derive(Clone, Copy)]
struct Margins {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

impl Margins {
    /// What the plain form of a margin constraint assumes of a view that says nothing.
    const STANDARD: Margins = Margins::equal(8.0);

    const fn equal(size: f64) -> Margins {
        Margins {
            top: size,
            left: size,
            bottom: size,
            right: size,
        }
    }

    /// The margins of a view that has some of its own.
    fn of(element: &Element) -> Result<Option<Margins>, String> {
        // This one has none, whatever the document says.
        if element.name == "navigationBar" {
            return Ok(Some(Margins::equal(0.0)));
        }
        let directional = directional_margins(element);
        let Some(margins) = directional.or(keyed(element, "edgeInsets", "layoutMargins")) else {
            let has_none = ["stackView", "mapView"].contains(&element.name.as_str());
            return Ok(has_none.then_some(Margins::equal(0.0)));
        };
        Margins::read(margins, directional.is_some()).map(Some)
    }

    /// What an element that says the four of them has.
    fn read(margins: &Element, is_directional: bool) -> Result<Margins, String> {
        let (left, right) = match is_directional {
            true => ("leading", "trailing"),
            false => ("left", "right"),
        };
        let edge = |name| number_attribute(margins, name).map(|edge| edge.unwrap_or(0.0));
        Ok(Margins {
            top: edge("top")?,
            left: edge(left)?,
            bottom: edge("bottom")?,
            right: edge(right)?,
        })
    }
}

/// The margins that start and end where the text does. Plain ones win, if a view that changes
/// with the size class has both.
fn directional_margins(element: &Element) -> Option<&Element> {
    keyed(element, "directionalEdgeInsets", "directionalLayoutMargins")
        .filter(|_| keyed(element, "edgeInsets", "layoutMargins").is_none())
}

/// Whether the document says how much space a view keeps around what it holds.
fn has_margins(element: &Element) -> bool {
    directional_margins(element).is_some()
        || keyed(element, "edgeInsets", "layoutMargins").is_some()
}

/// The space a view keeps around what it holds.
fn margins(element: &Element, attributes: &mut Attributes, simulator: bool) -> Result<(), String> {
    if let Some(mut margins) = Margins::of(element)? {
        if simulator && list_content::of(element).is_some() {
            margins.left += table::indentation(element)?;
        }
        if simulator
            && directional_margins(element).is_some()
            && element.attribute("semanticContentAttribute") == Some("forceRightToLeft")
        {
            std::mem::swap(&mut margins.left, &mut margins.right);
        }
        let margins = rect(margins.top, margins.left, margins.bottom, margins.right);
        attributes.push(("UIViewLayoutMargins", margins));
    }
    if element.attribute("layoutMarginsFollowReadableWidth") == Some("YES") {
        attributes.push(("UIViewLayoutMarginsFollowReadableWidth", Value::Empty));
    }
    if element.attribute("preservesSuperviewLayoutMargins") == Some("YES") {
        attributes.push(("UIViewPreservesSuperviewMargins", Value::Empty));
        // One bit for each edge.
        attributes.push(("UIViewPreservesSpecificSuperviewMargins", Value::Small(15)));
    }
    if element.name == "navigationBar" || directional_margins(element).is_some() {
        attributes.push(("UIViewLayoutMarginsAreDirectional", Value::Empty));
    }
    if element.attribute("insetsLayoutMarginsFromSafeArea") == Some("NO") {
        attributes.push(("UIViewInsetsLayoutMarginsFromSafeArea", Value::Small(0)));
    }
    Ok(())
}

/// The position of an attribute's value among its choices, where `|` separates two
/// names of one, unless it is the first,
/// which is what an object has already.
fn choice(element: &Element, name: &str, choices: &[&str]) -> Result<Option<Value>, String> {
    let Some(value) = element.attribute(name) else {
        return Ok(None);
    };
    match choices
        .iter()
        .position(|choice| choice.split('|').any(|name| name == value))
    {
        Some(0) => Ok(None),
        Some(position) => Ok(Some(Value::Small(position as u8))),
        None => Err(format!("{name}=\"{value}\" is not supported yet")),
    }
}

/// Whether two numbers are the same one. A margin of error would be wrong here:
/// `ibtool` leaves a value out only when nothing is lost by it.
#[expect(clippy::float_cmp, reason = "the values must be exactly equal")]
pub(super) fn same(a: f64, b: f64) -> bool {
    a == b
}

/// A point or a size as text, as the loader reads it.
fn pair_text(first: f64, second: f64) -> String {
    format!("{{{}, {}}}", all_digits(first), all_digits(second))
}

fn rect_text((x, y, width, height): Frame) -> String {
    format!("{{{}, {}}}", pair_text(x, y), pair_text(width, height))
}

/// A number as text with seventeen significant digits, as `%.17g` writes it.
fn all_digits(value: f64) -> String {
    let scientific = format!("{value:.16e}");
    let (digits, exponent) = scientific.split_once('e').expect("an exponent");
    let exponent: i32 = exponent.parse().expect("a number");
    let trim = |text: &str| match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text.to_string(),
    };
    if (-4..17).contains(&exponent) {
        return trim(&format!("{value:.*}", (16 - exponent) as usize));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", trim(digits), exponent.abs())
}

/// A number as text with three significant digits, as `%.3g` writes it.
fn three_digits(value: f64) -> String {
    let value = colour::significant(value, 3);
    if value == 0.0 || value.abs() >= 1e-4 {
        return value.to_string();
    }
    let text = format!("{value:e}");
    let (digits, exponent) = text.split_once("e-").expect("a small number");
    format!("{digits}e-{exponent:0>2}")
}
