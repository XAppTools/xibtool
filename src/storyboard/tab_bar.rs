// Adapted from Paron, MIT. See LICENSE-Paron.
//! A tab bar, and the item that each tab has in it.

use super::bar_items::{self, Shows};
use super::{
    Attributes, Graph, at, choice, class_of, colour_of, id_of, image_of, inlined, name_class,
    number, number_attribute, refuse_others, runtime_attributes, text_of,
};
use crate::nib::Value;
use crate::xml::Element;

/// Add what a tab bar has after what every view has.
pub(super) fn attributes(
    graph: &mut Graph,
    element: &Element,
    shows: &Shows,
    attributes: &mut Attributes,
) -> Result<(), String> {
    attributes.extend(shows.controller.map(|owner| ("UIDelegate", at(owner))));
    // The bars of controllers without tabs share an empty list, but with no other object.
    let items = match (shows.controller, &*shows.items) {
        (Some(_), []) => match graph.no_tabs {
            Some(items) => items,
            None => {
                let items = graph.push("NSArray", inlined(&[]), false);
                *graph.no_tabs.insert(items)
            }
        },
        (_, items) => graph.collection("NSArray", items),
    };
    attributes.push(("UIItems", at(items)));
    if let Some(selected) = element.attribute("selectedItem")
        && !graph.context.simulator_layout()
    {
        let item = graph.ids.get(selected);
        let item = item.ok_or_else(|| format!("a <tabBar> has no item {selected}"))?;
        attributes.push(("UISelectedItem", at(*item)));
    }
    let tint = colour_of(graph, element, "barTintColor")?;
    attributes.extend(tint.map(|colour| ("UIBarTintColor", at(colour))));
    if !graph.context.simulator_layout() {
        let selected = colour_of(graph, element, "selectedImageTintColor")?;
        attributes.extend(selected.map(|colour| ("UISelectedImageTintColor", at(colour))));
    }
    for (key, name) in [
        ("UISelectionIndicatorImage", "selectionIndicatorImage"),
        ("UIBackgroundImage", "backgroundImage"),
    ] {
        let image = image_of(graph, element, name)?;
        attributes.extend(image.map(|image| (key, at(image))));
    }
    let positioning = choice(
        element,
        "itemPositioning",
        &["automatic", "fill", "centered"],
    )?;
    attributes.extend(positioning.map(|positioning| ("UITabBarItemPositioning", positioning)));
    for (key, name) in [
        ("UITabBarItemWidth", "itemWidth"),
        ("UITabBarItemSpacing", "itemSpacing"),
    ] {
        let size = number_attribute(element, name)?.filter(|size| *size != 0.0);
        attributes.extend(size.map(|size| {
            (
                key,
                if graph.context.simulator_layout() {
                    Value::Double(size)
                } else {
                    Value::Number(size as f32)
                },
            )
        }));
    }
    attributes.push(("UIBarTranslucence", bar_items::translucence(element)));
    attributes.extend(bar_items::style(element)?.map(|style| ("UIBarStyle", style)));
    Ok(())
}

/// The items the system draws, in the order of `UITabBarItem.SystemItem`.
const SYSTEM_ITEMS: [&str; 12] = [
    "more",
    "favorites",
    "featured",
    "topRated",
    "recents",
    "contacts",
    "history",
    "bookmarks",
    "search",
    "downloads",
    "mostRecent",
    "mostViewed",
];

/// What a tab bar shows for a controller, if its element says or if it is a tab.
pub(super) fn item(
    graph: &mut Graph,
    controller: &Element,
    is_tab: bool,
) -> Result<Option<usize>, String> {
    let Some(element) = controller.child("tabBarItem") else {
        if !is_tab {
            return Ok(None);
        }
        let mut attributes = vec![("UIEnabled", Value::Empty)];
        if let Some(title) = text_of(controller, "title")? {
            let title = graph.text(controller, "title", &title)?;
            attributes.push(("UITitle", at(title)));
        }
        if !graph.context.simulator_layout() {
            attributes.push(("UISpringLoaded", Value::Empty));
        }
        return Ok(Some(graph.add("UITabBarItem", attributes)));
    };
    declared_item(graph, element).map(Some)
}

/// An item that the document describes.
pub(super) fn declared_item(graph: &mut Graph, element: &Element) -> Result<usize, String> {
    let known = [
        "color",
        "imageReference",
        "inset",
        "offsetWrapper",
        "string",
        "userDefinedRuntimeAttributes",
    ];
    bar_items::expect(element, "tabBarItem")?;
    refuse_others(element, &known, &[])?;

    let mut attributes = Vec::new();
    let image = |graph: &mut Graph, key, name| -> Result<_, String> {
        Ok(image_of(graph, element, name)?.map(|image| (key, at(image))))
    };
    bar_items::large_image(graph, element, &mut attributes)?;
    if let Some(name) = element.attribute("systemItem") {
        let system = SYSTEM_ITEMS
            .iter()
            .position(|item| *item == name)
            .ok_or_else(|| format!("the tab bar item '{name}' is not supported yet"))?;
        attributes.push(("UISystemItem", Value::Small(system as u8)));
    }
    if element.attribute("enabled") != Some("NO") {
        attributes.push(("UIEnabled", Value::Empty));
    }
    let tag = number_attribute(element, "tag")?.filter(|tag| *tag != 0.0);
    attributes.extend(tag.map(|tag| ("UITag", number(tag as i64))));
    if let Some(title) = text_of(element, "title")? {
        attributes.push(("UITitle", at(graph.text(element, "title", &title)?)));
    }
    if let Some(badge) = text_of(element, "badgeValue")? {
        attributes.push((
            "UIBadgeValue",
            at(graph.text(element, "badgeValue", &badge)?),
        ));
    }
    let colour = colour_of(graph, element, "badgeColor")?;
    attributes.extend(colour.map(|colour| ("UIBadgeColor", at(colour))));
    attributes.extend(image(graph, "UIImage", "image")?);
    if let Some(mut selected) = image_of(graph, element, "selectedImage")? {
        if graph.context.simulator_layout() && element.attribute("selectedImage").is_some() {
            selected = graph.push(
                "UIImageNibPlaceholder",
                graph.objects[selected].attributes.clone(),
                false,
            );
        }
        attributes.push(("UISelectedTemplateImage", at(selected)));
    }
    bar_items::small_images(graph, element, &mut attributes)?;
    let offset = bar_items::title_offset(graph, element)?;
    attributes.extend(offset.map(|offset| ("UITitlePositionAdjustment", at(offset))));
    if element.attribute("springLoaded") == Some("YES") {
        attributes.push(("UISpringLoaded", Value::Empty));
    }
    name_class(graph, element, "UITabBarItem", &mut attributes);
    let item = graph.add(class_of(element, "UITabBarItem"), attributes);
    graph.ids.insert(id_of(element)?.to_string(), item);
    runtime_attributes(graph, element, item)?;
    Ok(item)
}
