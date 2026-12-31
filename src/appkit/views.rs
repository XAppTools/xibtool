//! AppKit window templates and control graphs. The source/compiled NIB pairs
//! in TextMate's git.tmbundle establish the modern keyed field names.
use super::{Archive, attributes, boolean, dictionary, reference};
use crate::storyboard::{Options, ratio};
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use plist::{Dictionary, Value};
pub(super) use resources::validate_resources;
use roxmltree::Node;
use std::collections::BTreeSet;

mod collection;
mod combo;
mod containers;
mod controls;
mod custom;
mod extras;
mod guides;
mod resources;
mod stack;
mod standard;
mod table;
mod text_view;
mod toolbar;

pub(super) fn is_view(kind: &str) -> bool {
    matches!(
        kind,
        "view"
            | "button"
            | "textField"
            | "progressIndicator"
            | "splitView"
            | "visualEffectView"
            | "switch"
            | "slider"
            | "stepper"
            | "secureTextField"
            | "searchField"
            | "imageView"
            | "box"
            | "customView"
            | "pathControl"
            | "segmentedControl"
            | "datePicker"
            | "popUpButton"
            | "tabView"
            | "scrollView"
            | "clipView"
            | "scroller"
            | "colorWell"
            | "comboBox"
            | "collectionView"
            | "tableCellView"
            | "stackView"
            | "tableView"
            | "outlineView"
            | "textView"
    )
}

pub(super) fn is_cell(kind: &str) -> bool {
    matches!(
        kind,
        "buttonCell"
            | "textFieldCell"
            | "sliderCell"
            | "stepperCell"
            | "secureTextFieldCell"
            | "searchFieldCell"
            | "imageCell"
            | "pathCell"
            | "segmentedCell"
            | "datePickerCell"
            | "popUpButtonCell"
            | "comboBoxCell"
    )
}

pub(super) fn is_layout_object(kind: &str) -> bool {
    is_view(kind)
        || is_cell(kind)
        || matches!(
            kind,
            "window"
                | "windowController"
                | "viewController"
                | "constraint"
                | "tabViewItem"
                | "collectionViewItem"
                | "collectionViewFlowLayout"
                | "tableColumn"
                | "toolbar"
                | "toolbarItem"
        )
}

fn children<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(move |n| n.has_tag_name(name))
}

pub(super) fn child<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
    key: &str,
) -> Option<Node<'a, 'input>> {
    children(node, name).find(|n| n.attribute("key") == Some(key))
}

fn numeric(node: Node<'_, '_>, key: &str, default: f64) -> Result<f64> {
    let value = node
        .attribute(key)
        .map(str::parse::<f64>)
        .transpose()?
        .unwrap_or(default);
    ensure!(
        value.is_finite(),
        "Invalid AppKit number {key} in {}",
        node.attribute("id").unwrap_or("?")
    );
    Ok(value)
}

pub(super) fn rect(node: Node<'_, '_>) -> Result<[f64; 4]> {
    attributes(node, &["key", "x", "y", "width", "height"])?;
    ensure!(
        !node.children().any(|n| n.is_element()),
        "Unexpected nested AppKit geometry"
    );
    let values = [
        numeric(node, "x", 0.)?,
        numeric(node, "y", 0.)?,
        numeric(node, "width", 0.)?,
        numeric(node, "height", 0.)?,
    ];
    ensure!(
        values[2] >= 0. && values[3] >= 0.,
        "Negative AppKit rectangle size"
    );
    Ok(values)
}

fn rect_value(rect: [f64; 4]) -> String {
    format!(
        "{{{{{}, {}}}, {{{}, {}}}}}",
        rect[0], rect[1], rect[2], rect[3]
    )
}

fn size_value(width: f64, height: f64) -> String {
    format!("{{{width}, {height}}}")
}

fn keyed_string(node: Node<'_, '_>, key: &str) -> Result<String> {
    if let Some(string) = child(node, "string", key) {
        attributes(string, &["key", "base64-UTF8"])?;
        ensure!(
            !string.children().any(|n| n.is_element()),
            "Unexpected nested AppKit string"
        );
        ensure!(
            node.attribute(key).is_none(),
            "Duplicate AppKit string {key}"
        );
        let text = string.text().unwrap_or("");
        if boolean(string, "base64-UTF8", false)? {
            let text: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
            let bytes = STANDARD
                .decode(&text)
                .or_else(|_| STANDARD_NO_PAD.decode(&text))?;
            return Ok(String::from_utf8(bytes)?);
        }
        Ok(text.to_owned())
    } else {
        Ok(node.attribute(key).unwrap_or("").to_owned())
    }
}

impl Archive {
    pub(super) fn allocate_layout_children(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
    ) -> Result<()> {
        let kind = node.tag_name().name();
        let id = node.attribute("id").unwrap();
        let mut keys = BTreeSet::new();
        for element in node.children().filter(Node::is_element) {
            let name = element.tag_name().name();
            let key = element.attribute("key").unwrap_or("");
            ensure!(
                keys.insert((name, key)),
                "Duplicate AppKit feature <{name}> key={key} in id={id}"
            );
            match (kind, name, key) {
                ("window" | "box", "view" | "customView", "contentView")
                | ("viewController" | "collectionViewItem", "view" | "customView", "view")
                | ("windowController", "window", "window")
                | ("window", "toolbar", "toolbar") => self.allocate(element, index)?,
                ("window", "rect", "contentRect" | "screenRect")
                | ("window", "windowStyleMask", "styleMask")
                | ("window", "windowPositionMask", "initialPositionMask")
                | ("window", "value", "minSize" | "maxSize") => (),
                (kind, "rect", "frame") | (kind, "autoresizingMask", "autoresizingMask")
                    if is_view(kind) =>
                {
                    ()
                }
                (
                    "view" | "customView" | "splitView" | "visualEffectView" | "clipView"
                    | "tableCellView" | "stackView",
                    "subviews",
                    "",
                ) => {
                    attributes(element, &[])?;
                    for child in element.children().filter(Node::is_element) {
                        let child_kind = child.tag_name().name();
                        ensure!(
                            is_view(child_kind),
                            "Unsupported AppKit object <{child_kind}> id={}",
                            child.attribute("id").unwrap_or("?")
                        );
                        self.allocate(child, index)?;
                    }
                }
                (kind, "constraints", "") if is_view(kind) => {
                    attributes(element, &[])?;
                    for child in element.children().filter(Node::is_element) {
                        ensure!(
                            child.has_tag_name("constraint"),
                            "Unsupported AppKit constraint object <{}> id={}",
                            child.tag_name().name(),
                            child.attribute("id").unwrap_or("?")
                        );
                        self.allocate(child, index)?;
                    }
                }
                ("button", "buttonCell", "cell")
                | ("textField", "textFieldCell", "cell")
                | ("slider", "sliderCell", "cell")
                | ("stepper", "stepperCell", "cell")
                | ("secureTextField", "secureTextFieldCell", "cell")
                | ("searchField", "searchFieldCell", "cell")
                | ("imageView", "imageCell", "cell")
                | ("pathControl", "pathCell", "cell")
                | ("segmentedControl", "segmentedCell", "cell")
                | ("datePicker", "datePickerCell", "cell")
                | ("popUpButton", "popUpButtonCell", "cell")
                | ("comboBox", "comboBoxCell", "cell") => self.allocate(element, index)?,
                (
                    "buttonCell"
                    | "textFieldCell"
                    | "secureTextFieldCell"
                    | "searchFieldCell"
                    | "pathCell"
                    | "segmentedCell"
                    | "datePickerCell"
                    | "popUpButtonCell"
                    | "comboBoxCell",
                    "font",
                    "font",
                )
                | ("buttonCell" | "popUpButtonCell", "behavior", "behavior")
                | ("buttonCell", "string", "keyEquivalent" | "title")
                | (
                    "textFieldCell" | "secureTextFieldCell" | "searchFieldCell" | "comboBoxCell",
                    "string",
                    "title" | "placeholderString",
                )
                | (
                    "textFieldCell" | "secureTextFieldCell" | "searchFieldCell" | "comboBoxCell",
                    "color",
                    "textColor" | "backgroundColor",
                ) => (),
                ("scrollView", "clipView", "contentView")
                | ("scrollView", "scroller", "verticalScroller" | "horizontalScroller")
                | ("tabViewItem", "view" | "customView", "view") => {
                    self.allocate(element, index)?
                }
                ("tabView", "tabViewItems", "") => {
                    attributes(element, &[])?;
                    for item in element.children().filter(Node::is_element) {
                        ensure!(
                            item.has_tag_name("tabViewItem"),
                            "Unsupported AppKit tab item <{}> id={}",
                            item.tag_name().name(),
                            item.attribute("id").unwrap_or("?")
                        );
                        self.allocate(item, index)?;
                    }
                }
                ("collectionView", "collectionViewFlowLayout", "collectionViewLayout") => {
                    self.allocate(element, index)?
                }
                ("collectionView", "color", "primaryBackgroundColor")
                | ("collectionViewFlowLayout", "size", "itemSize") => (),
                (kind, "viewLayoutGuide", "safeArea" | "layoutMargins") if is_view(kind) => {
                    self.allocate_system_guide(element)?
                }
                ("tableView" | "outlineView", "tableColumns", "") => {
                    attributes(element, &[])?;
                    for column in element.children().filter(Node::is_element) {
                        ensure!(
                            column.has_tag_name("tableColumn"),
                            "Unsupported AppKit table column object <{}>",
                            column.tag_name().name()
                        );
                        self.allocate(column, index)?;
                    }
                }
                ("tableView" | "outlineView", "size", "intercellSpacing")
                | ("tableView" | "outlineView", "color", "backgroundColor" | "gridColor")
                | ("tableColumn", "tableColumnResizingMask", "resizingMask")
                | ("tableColumn", "tableHeaderCell", "headerCell") => (),
                ("tableColumn", "textFieldCell", "dataCell") => self.allocate(element, index)?,
                ("toolbar", "allowedToolbarItems", "") => {
                    attributes(element, &[])?;
                    for item in element.children().filter(Node::is_element) {
                        ensure!(
                            item.has_tag_name("toolbarItem"),
                            "Unsupported AppKit toolbar item <{}>",
                            item.tag_name().name()
                        );
                        self.allocate(item, index)?;
                    }
                }
                ("toolbar", "defaultToolbarItems", "") => (),
                ("textView", "color", "textColor" | "backgroundColor")
                | ("textView", "size", "minSize" | "maxSize")
                | ("textView", "attributedString", "textStorage") => (),
                ("popUpButtonCell", "menu", "menu") => self.allocate(element, index)?,
                ("colorWell", "color", "color") => (),
                ("comboBoxCell", "objectValues", "") => (),
                ("splitView", "holdingPriorities", "") => (),
                ("stackView", "visibilityPriorities" | "customSpacing", "") => (),
                ("segmentedCell", "segments", "")
                | ("datePickerCell", "date", "date")
                | ("datePickerCell", "datePickerElements", "datePickerElements")
                | ("datePickerCell", "color", "backgroundColor" | "textColor") => (),
                (kind, "userDefinedRuntimeAttributes" | "accessibility", "") if is_view(kind) => (),
                (kind, "connections", "")
                    if is_view(kind)
                        || is_cell(kind)
                        || matches!(
                            kind,
                            "window"
                                | "viewController"
                                | "windowController"
                                | "tabViewItem"
                                | "collectionViewItem"
                                | "collectionViewFlowLayout"
                                | "tableColumn"
                                | "toolbar"
                                | "toolbarItem"
                        ) =>
                {
                    ()
                }
                _ => bail!("Unsupported AppKit feature <{name}> key={key} in <{kind}> id={id}"),
            }
        }
        Ok(())
    }

    pub(super) fn layout_object(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<(&'static [&'static str], Dictionary)> {
        let (classes, fields): (&[&str], Dictionary) = match node.tag_name().name() {
            "window" => (
                &["NSWindowTemplate", "NSObject"],
                self.window(node, index, options, None)?,
            ),
            "view" | "customView" => self.custom_or_plain_view(node, parent, index, options)?,
            "windowController" => (
                &["NSWindowController", "NSResponder", "NSObject"],
                self.window_controller(node, index, options)?,
            ),
            "viewController" => (
                &["NSViewController", "NSResponder", "NSObject"],
                self.view_controller(node, index, options)?,
            ),
            "progressIndicator" => (
                &["NSProgressIndicator", "NSView", "NSResponder", "NSObject"],
                self.progress_indicator(node, parent, index, options)?,
            ),
            "button" => (
                &["NSButton", "NSControl", "NSView", "NSResponder", "NSObject"],
                self.control(node, parent, index, options, "buttonCell")?,
            ),
            "textField" => (
                &[
                    "NSTextField",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.control(node, parent, index, options, "textFieldCell")?,
            ),
            "buttonCell" => (
                &["NSButtonCell", "NSActionCell", "NSCell", "NSObject"],
                self.button_cell(node, parent, options)?,
            ),
            "textFieldCell" => (
                &["NSTextFieldCell", "NSActionCell", "NSCell", "NSObject"],
                self.text_cell(node, parent, options)?,
            ),
            "splitView" => (
                &["NSSplitView", "NSView", "NSResponder", "NSObject"],
                self.split_view(node, parent, index, options)?,
            ),
            "visualEffectView" => (
                &["NSVisualEffectView", "NSView", "NSResponder", "NSObject"],
                self.visual_effect_view(node, parent, index, options)?,
            ),
            "switch" => (
                &["NSSwitch", "NSControl", "NSView", "NSResponder", "NSObject"],
                self.switch_view(node, parent, index, options)?,
            ),
            "slider" => (
                &["NSSlider", "NSControl", "NSView", "NSResponder", "NSObject"],
                self.numeric_control(node, parent, index, options, "sliderCell")?,
            ),
            "sliderCell" => (
                &["NSSliderCell", "NSActionCell", "NSCell", "NSObject"],
                self.slider_cell(node, parent)?,
            ),
            "stepper" => (
                &[
                    "NSStepper",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.numeric_control(node, parent, index, options, "stepperCell")?,
            ),
            "stepperCell" => (
                &["NSStepperCell", "NSActionCell", "NSCell", "NSObject"],
                self.stepper_cell(node, parent)?,
            ),
            "secureTextField" => (
                &[
                    "NSSecureTextField",
                    "NSTextField",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.special_text_field(node, parent, index, options, "secureTextFieldCell")?,
            ),
            "secureTextFieldCell" => (
                &[
                    "NSSecureTextFieldCell",
                    "NSTextFieldCell",
                    "NSActionCell",
                    "NSCell",
                    "NSObject",
                ],
                self.secure_text_cell(node, parent, options)?,
            ),
            "searchField" => (
                &[
                    "NSSearchField",
                    "NSTextField",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.special_text_field(node, parent, index, options, "searchFieldCell")?,
            ),
            "searchFieldCell" => (
                &[
                    "NSSearchFieldCell",
                    "NSTextFieldCell",
                    "NSActionCell",
                    "NSCell",
                    "NSObject",
                ],
                self.search_text_cell(node, parent, index, options)?,
            ),
            "popUpButton" => (
                &[
                    "NSPopUpButton",
                    "NSButton",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.popup_control(node, parent, index, options)?,
            ),
            "popUpButtonCell" => (
                &[
                    "NSPopUpButtonCell",
                    "NSMenuItemCell",
                    "NSButtonCell",
                    "NSActionCell",
                    "NSCell",
                    "NSObject",
                ],
                self.popup_cell(node, parent, index, options)?,
            ),
            "pathControl" => (
                &[
                    "NSPathControl",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.path_control(node, parent, index, options)?,
            ),
            "pathCell" => (
                &["NSPathCell", "NSActionCell", "NSCell", "NSObject"],
                self.path_cell(node, parent)?,
            ),
            "segmentedControl" => (
                &[
                    "NSSegmentedControl",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.segmented_control(node, parent, index, options)?,
            ),
            "segmentedCell" => (
                &["NSSegmentedCell", "NSActionCell", "NSCell", "NSObject"],
                self.segmented_cell(node, parent, options)?,
            ),
            "datePicker" => (
                &[
                    "NSDatePicker",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.date_picker(node, parent, index, options)?,
            ),
            "datePickerCell" => (
                &["NSDatePickerCell", "NSActionCell", "NSCell", "NSObject"],
                self.date_picker_cell(node, parent)?,
            ),
            "tabView" => (
                &["NSTabView", "NSView", "NSResponder", "NSObject"],
                self.tab_view(node, parent, index, options)?,
            ),
            "tabViewItem" => (
                &["NSTabViewItem", "NSObject"],
                self.tab_view_item(node, parent, index, options)?,
            ),
            "scrollView" => (
                &["NSScrollView", "NSView", "NSResponder", "NSObject"],
                self.scroll_view(node, parent, index, options)?,
            ),
            "clipView" => (
                &["NSClipView", "NSView", "NSResponder", "NSObject"],
                self.clip_view(node, parent, index, options)?,
            ),
            "scroller" => (
                &[
                    "NSScroller",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.scroller(node, parent, index, options)?,
            ),
            "colorWell" => (
                &[
                    "NSColorWell",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.color_well(node, parent, index, options)?,
            ),
            "comboBox" => (
                &[
                    "NSComboBox",
                    "NSTextField",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.special_text_field(node, parent, index, options, "comboBoxCell")?,
            ),
            "comboBoxCell" => (
                &[
                    "NSComboBoxCell",
                    "NSTextFieldCell",
                    "NSActionCell",
                    "NSCell",
                    "NSObject",
                ],
                self.combo_box_cell(node, parent, index, options)?,
            ),
            "tableCellView" => (
                &["NSTableCellView", "NSView", "NSResponder", "NSObject"],
                self.view(node, parent, index, options)?,
            ),
            "collectionView" => (
                &["NSCollectionView", "NSView", "NSResponder", "NSObject"],
                self.collection_view(node, parent, index, options)?,
            ),
            "collectionViewFlowLayout" => (
                &[
                    "NSCollectionViewFlowLayout",
                    "NSCollectionViewLayout",
                    "NSObject",
                ],
                self.collection_flow_layout(node)?,
            ),
            "collectionViewItem" => (
                &[
                    "NSCollectionViewItem",
                    "NSViewController",
                    "NSResponder",
                    "NSObject",
                ],
                self.view_controller(node, index, options)?,
            ),
            "stackView" => (
                &["NSStackView", "NSView", "NSResponder", "NSObject"],
                self.stack_view(node, parent, index, options)?,
            ),
            "tableView" => (
                &[
                    "NSTableView",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.table_view(node, parent, index, options)?,
            ),
            "outlineView" => (
                &[
                    "NSOutlineView",
                    "NSTableView",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.table_view(node, parent, index, options)?,
            ),
            "tableColumn" => (
                &["NSTableColumn", "NSObject"],
                self.table_column(node, parent, index, options)?,
            ),
            "toolbar" => (
                &["NSToolbar", "NSObject"],
                self.toolbar(node, index, options)?,
            ),
            "toolbarItem" => self.toolbar_item(node, options)?,
            "textView" => (
                &["NSTextView", "NSText", "NSView", "NSResponder", "NSObject"],
                self.text_view(node, parent, index, options)?,
            ),
            "box" => (
                &["NSBox", "NSView", "NSResponder", "NSObject"],
                self.box_view(node, parent, index, options)?,
            ),
            "imageView" => (
                &[
                    "NSImageView",
                    "NSControl",
                    "NSView",
                    "NSResponder",
                    "NSObject",
                ],
                self.image_view(node, parent, index, options)?,
            ),
            "imageCell" => (
                &["NSImageCell", "NSCell", "NSObject"],
                self.image_cell(node, parent)?,
            ),
            "constraint" => (
                &["NSLayoutConstraint", "NSObject"],
                self.constraint(node, parent)?,
            ),
            _ => unreachable!(),
        };
        Ok((classes, fields))
    }

    pub(super) fn window(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
        options: Options<'_>,
        storyboard_content: Option<usize>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "title",
                "identifier",
                "key",
                "customClass",
                "allowsToolTipsWhenApplicationIsInactive",
                "autorecalculatesKeyViewLoop",
                "releasedWhenClosed",
                "visibleAtLaunch",
                "animationBehavior",
                "frameAutosaveName",
                "restorable",
                "backingType",
                "hidesOnDeactivate",
                "deferred",
                "oneShot",
                "hasShadow",
            ],
        )?;
        // The reference archives use the default animation behavior and no
        // tooltip-on-inactive flag. Reject other values until verified.
        ensure!(
            node.attribute("animationBehavior")
                .is_none_or(|v| v == "default"),
            "Unsupported AppKit window animation behavior"
        );
        ensure!(
            !boolean(node, "allowsToolTipsWhenApplicationIsInactive", false)?,
            "Unsupported AppKit inactive-window tooltips"
        );
        let class = node.attribute("customClass").unwrap_or("NSWindow");
        ensure!(
            matches!(class, "NSWindow" | "NSPanel"),
            "Unsupported AppKit window class {class}"
        );
        let mut style = 0u64;
        if let Some(mask) = child(node, "windowStyleMask", "styleMask") {
            attributes(
                mask,
                &[
                    "key",
                    "titled",
                    "closable",
                    "miniaturizable",
                    "resizable",
                    "utility",
                    "nonactivatingPanel",
                    "fullSizeContentView",
                ],
            )?;
            ensure!(
                !mask.children().any(|n| n.is_element()),
                "Unexpected window style mask contents"
            );
            for (key, bit) in [
                ("titled", 0),
                ("closable", 1),
                ("miniaturizable", 2),
                ("resizable", 3),
                ("utility", 4),
                ("nonactivatingPanel", 7),
                ("fullSizeContentView", 15),
            ] {
                if boolean(mask, key, false)? {
                    style |= 1 << bit;
                }
            }
        }
        let mut flags = 0u32;
        // NSWindowTemplate's bit assignment is confirmed by the Apple
        // references and GNUstep's compatible window template decoder.
        for (key, default, invert, bit) in [
            ("hidesOnDeactivate", false, false, 31),
            ("releasedWhenClosed", true, true, 30),
            ("deferred", true, false, 29),
            ("oneShot", false, false, 28),
            ("visibleAtLaunch", true, false, 27),
            ("hasShadow", true, true, 12),
            ("autorecalculatesKeyViewLoop", true, false, 11),
        ] {
            if boolean(node, key, default)? != invert {
                flags |= 1 << bit;
            }
        }
        if let Some(mask) = child(node, "windowPositionMask", "initialPositionMask") {
            attributes(
                mask,
                &["key", "leftStrut", "rightStrut", "topStrut", "bottomStrut"],
            )?;
            ensure!(
                !mask.children().any(|n| n.is_element()),
                "Unexpected window position mask contents"
            );
            let struts = [
                boolean(mask, "leftStrut", false)?,
                boolean(mask, "rightStrut", false)?,
                boolean(mask, "topStrut", false)?,
                boolean(mask, "bottomStrut", false)?,
            ];
            // The paired modern archives establish the default left/bottom
            // position and the all-struts mode. Other modes need references.
            match struts {
                [true, true, true, true] => flags |= 0x0078_0000,
                [true, false, false, true] | [false, false, false, false] => (),
                _ => bail!("Unsupported AppKit window-position struts"),
            }
        }
        if flags & (1 << 27) != 0 {
            self.visible_windows.push(index);
        }
        let content =
            child(node, "view", "contentView").or_else(|| child(node, "customView", "contentView"));
        let toolbar = child(node, "toolbar", "toolbar");
        let content_uid = if let Some(content_id) = storyboard_content {
            ensure!(
                content.is_none(),
                "Storyboard window has both a content view and a relationship"
            );
            reference(content_id)
        } else {
            let content = content.context("Missing AppKit window contentView")?;
            self.populate(content, index, options)?;
            let content_id = self.ids[content.attribute("id").unwrap()];
            if toolbar.is_some() {
                let fields = self.objects[content_id].as_dictionary_mut().unwrap();
                let flags = fields["NSvFlags"].as_signed_integer().unwrap();
                fields.insert("NSvFlags".into(), (flags | 18).into());
            }
            reference(content_id)
        };
        let toolbar_uid = if let Some(toolbar) = toolbar {
            self.populate(toolbar, index, options)?;
            reference(self.ids[toolbar.attribute("id").unwrap()])
        } else {
            reference(0)
        };
        let mut frame =
            rect(child(node, "rect", "contentRect").context("Missing window contentRect")?)?;
        let screen = rect(child(node, "rect", "screenRect").context("Missing window screenRect")?)?;
        if child(node, "windowPositionMask", "initialPositionMask").is_none() {
            // Apple centers XIB and storyboard windows with the default position mask.
            frame[0] = screen[0] + (screen[2] - frame[2]) / 2.;
            frame[1] = screen[1] + (screen[3] - frame[3]) / 2.;
            flags |= 0x0078_2000;
        }
        let window_rect = self.string(&rect_value(frame));
        let screen_rect = self.string(&rect_value(screen));
        let title = self.title(node, options);
        let class = self.string(class);
        let backing = match node.attribute("backingType").unwrap_or("buffered") {
            "retained" => 0u64,
            "nonretained" => 1,
            "buffered" => 2,
            other => bail!("Unsupported AppKit backing type {other}"),
        };
        let fullscreen = self.string("{0, 0}");
        let mut max = self.string("{10000000000000, 10000000000000}");
        let mut minimum = None;
        for key in ["minSize", "maxSize"] {
            if let Some(value) = child(node, "value", key) {
                attributes(value, &["key", "type", "width", "height"])?;
                ensure!(
                    value.attribute("type") == Some("size")
                        && !value.children().any(|n| n.is_element()),
                    "Invalid AppKit window size"
                );
                let width = numeric(value, "width", 0.)?;
                let height = numeric(value, "height", 0.)?;
                ensure!(width >= 0. && height >= 0., "Negative AppKit window size");
                let encoded = self.string(&size_value(width, height));
                if key == "minSize" {
                    minimum = Some(encoded);
                } else {
                    max = encoded;
                }
            }
        }
        let mut fields = dictionary([
            ("NSWindowRect", window_rect),
            ("NSScreenRect", screen_rect),
            ("NSWindowTitle", title),
            ("NSWindowClass", class),
            ("NSWindowView", content_uid),
            ("NSViewClass", toolbar_uid),
            ("NSWindowStyleMask", style.into()),
            ("NSWindowBacking", backing.into()),
            ("NSWTFlags", (flags as i32 as i64).into()),
            ("NSMaxSize", max),
            ("NSMinFullScreenContentSize", fullscreen.clone()),
            ("NSMaxFullScreenContentSize", fullscreen),
            (
                "NSWindowIsRestorable",
                boolean(node, "restorable", true)?.into(),
            ),
            (
                "NSUserInterfaceItemIdentifier",
                node.attribute("identifier")
                    .map_or(reference(0), |identifier| self.string(identifier)),
            ),
        ]);
        fields.insert("NSWindowSubtitle".into(), self.string(""));
        if let Some(value) = minimum {
            fields.insert("NSMinSize".into(), value);
        }
        if let Some(name) = node.attribute("frameAutosaveName") {
            fields.insert("NSFrameAutosaveName".into(), self.string(name));
        }
        Ok(fields)
    }

    fn view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "customClass",
                "customModule",
                "customModuleProvider",
                "hidden",
                "autoresizesSubviews",
                "translatesAutoresizingMaskIntoConstraints",
                "fixedFrame",
                "wantsLayer",
                "horizontalHuggingPriority",
                "verticalHuggingPriority",
                "horizontalCompressionResistancePriority",
                "verticalCompressionResistancePriority",
            ],
        )?;
        self.view_fields(node, parent, index, options)
    }

    fn encoded_view_frame(&mut self, frame: [f64; 4]) -> (&'static str, Value) {
        if frame[0] == 0. && frame[1] == 0. {
            ("NSFrameSize", self.string(&size_value(frame[2], frame[3])))
        } else {
            ("NSFrame", self.string(&rect_value(frame)))
        }
    }

    fn write_view_frame(&mut self, fields: &mut Dictionary, frame: [f64; 4]) {
        let (key, value) = self.encoded_view_frame(frame);
        fields.remove("NSFrame");
        fields.remove("NSFrameSize");
        fields.insert(key.into(), value);
    }

    fn update_view_frame(&mut self, index: usize, frame: [f64; 4]) {
        let (key, value) = self.encoded_view_frame(frame);
        let fields = self.objects[index].as_dictionary_mut().unwrap();
        fields.remove("NSFrame");
        fields.remove("NSFrameSize");
        fields.insert(key.into(), value);
    }
    fn view_fields(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let frame = rect(child(node, "rect", "frame").context("Missing AppKit view frame")?)?;
        let mut fields = dictionary([
            ("NSNextResponder", reference(0)),
            ("NSNibTouchBar", reference(0)),
        ]);
        if self.views.contains(&parent) {
            fields.insert("NSNextResponder".into(), reference(parent));
            fields.insert("NSSuperview".into(), reference(parent));
        }
        self.write_view_frame(&mut fields, frame);
        let mut flags = if boolean(node, "autoresizesSubviews", true)? {
            1u32 << 8
        } else {
            0
        };
        if boolean(node, "hidden", false)? {
            flags |= 1 << 31;
        }
        if let Some(mask) = child(node, "autoresizingMask", "autoresizingMask") {
            attributes(
                mask,
                &[
                    "key",
                    "flexibleMinX",
                    "widthSizable",
                    "flexibleMaxX",
                    "flexibleMinY",
                    "heightSizable",
                    "flexibleMaxY",
                ],
            )?;
            ensure!(
                !mask.children().any(|n| n.is_element()),
                "Unexpected AppKit autoresizing mask contents"
            );
            for (bit, key) in [
                "flexibleMinX",
                "widthSizable",
                "flexibleMaxX",
                "flexibleMinY",
                "heightSizable",
                "flexibleMaxY",
            ]
            .into_iter()
            .enumerate()
            {
                if boolean(mask, key, false)? {
                    flags |= 1 << bit;
                }
            }
        } else {
            // AppKit views with omitted masks have flexible right/top margins.
            flags |= 12;
        }
        fields.insert("NSvFlags".into(), (flags as i32 as i64).into());
        fields.insert("NSViewWantsBestResolutionOpenGLSurface".into(), true.into());
        fields.insert("IBNSSafeAreaLayoutGuide".into(), reference(0));
        fields.insert("IBNSLayoutMarginsGuide".into(), reference(0));
        fields.insert("IBNSClipsToBounds".into(), 0u64.into());
        if node
            .parent()
            .and_then(|group| group.parent())
            .is_some_and(|parent| parent.has_tag_name("splitView"))
        {
            fields.insert("NSViewClipsToBoundsKeyName".into(), true.into());
        }
        if !boolean(node, "translatesAutoresizingMaskIntoConstraints", true)? {
            fields.insert("NSDoNotTranslateAutoresizingMask".into(), true.into());
        }
        boolean(node, "fixedFrame", false)?;
        if boolean(node, "wantsLayer", false)? {
            fields.insert("NSViewIsLayerTreeHost".into(), true.into());
        }
        for (horizontal, vertical, key, default) in [
            (
                "horizontalHuggingPriority",
                "verticalHuggingPriority",
                "NSHuggingPriority",
                250.,
            ),
            (
                "horizontalCompressionResistancePriority",
                "verticalCompressionResistancePriority",
                "NSAntiCompressionPriority",
                750.,
            ),
        ] {
            if node.attribute(horizontal).is_some() || node.attribute(vertical).is_some() {
                let x = numeric(node, horizontal, default)?;
                let y = numeric(node, vertical, default)?;
                ensure!(
                    (1. ..=1000.).contains(&x) && (1. ..=1000.).contains(&y),
                    "Invalid AppKit layout priority"
                );
                fields.insert(key.into(), self.string(&size_value(x, y)));
            }
        }
        self.system_guides(node, &mut fields)?;
        if let Some(group) = children(node, "constraints").next() {
            let mut ids = Vec::new();
            for child in group.children().filter(Node::is_element) {
                self.populate(child, index, options)?;
                ids.push(self.ids[child.attribute("id").unwrap()]);
            }
            fields.insert("NSViewConstraints".into(), self.array(&ids, false));
        }
        if let Some(group) = children(node, "subviews").next() {
            let mut ids = Vec::new();
            for child in group.children().filter(Node::is_element) {
                self.populate(child, index, options)?;
                ids.push(self.ids[child.attribute("id").unwrap()]);
            }
            fields.insert("NSSubviews".into(), self.array(&ids, true));
        }
        if let Some(identifier) = node.attribute("identifier") {
            fields.insert("NSReuseIdentifierKey".into(), self.string(identifier));
        }
        if let Some(tooltip) = node.attribute("toolTip") {
            let marker = self.localizable(node, "ibShadowedToolTip", tooltip, options);
            let file = self.string("NSToolTipHelpKey");
            let connector = self.object(
                &["NSIBHelpConnector", "NSObject"],
                [
                    ("NSDestination", reference(index)),
                    ("NSFile", file),
                    ("NSMarker", marker),
                ],
            );
            self.connections.push(connector);
        }
        self.runtime_attributes(node, index)?;
        self.accessibility_attributes(node, index, options)?;
        Ok(fields)
    }

    fn control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
        cell_kind: &str,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "hidden",
                "autoresizesSubviews",
                "translatesAutoresizingMaskIntoConstraints",
                "fixedFrame",
                "wantsLayer",
                "horizontalHuggingPriority",
                "verticalHuggingPriority",
                "horizontalCompressionResistancePriority",
                "verticalCompressionResistancePriority",
                "enabled",
                "tag",
                "imageHugsTitle",
                "preferredMaxLayoutWidth",
            ],
        )?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let cell = child(node, cell_kind, "cell").context("Missing AppKit control cell")?;
        self.populate(cell, index, options)?;
        fields.insert(
            "NSCell".into(),
            reference(self.ids[cell.attribute("id").unwrap()]),
        );
        fields.insert("NSEnabled".into(), boolean(node, "enabled", true)?.into());
        fields.insert("NSAllowsLogicalLayoutDirection".into(), false.into());
        if let Some(tag) = node.attribute("tag") {
            fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
        }
        if cell_kind == "buttonCell" {
            boolean(node, "imageHugsTitle", true)?;
            ensure!(
                node.attribute("preferredMaxLayoutWidth").is_none(),
                "Preferred layout width is unsupported for AppKit buttons"
            );
            if matches!(cell.attribute("type"), Some("check" | "radio" | "toggle")) {
                self.choice_button_view_fields(&mut fields);
                if cell.attribute("type") == Some("toggle") {
                    fields.insert("NSControlTextAlignment".into(), 1u64.into());
                }
            } else {
                fields.insert("NSSubviews".into(), self.array(&[], true));
            }
        } else {
            ensure!(
                node.attribute("imageHugsTitle").is_none(),
                "imageHugsTitle is unsupported for AppKit text fields"
            );
            fields.insert("NSTextFieldAlignmentRectInsetsVersion".into(), 2u64.into());
            if let Some(width) = node.attribute("preferredMaxLayoutWidth") {
                let width = width.parse::<f64>()?;
                ensure!(
                    width.is_finite() && width >= 0.,
                    "Invalid preferred text field layout width"
                );
                fields.insert("NSPreferredMaxLayoutWidth".into(), Value::Real(width));
            }
        }
        Ok(fields)
    }

    fn font(&mut self, node: Node<'_, '_>, size_class: u64, alternate: bool) -> Result<Value> {
        self.font_node(child(node, "font", "font"), size_class, alternate)
    }

    pub(super) fn font_node(
        &mut self,
        font: Option<Node<'_, '_>>,
        size_class: u64,
        alternate: bool,
    ) -> Result<Value> {
        let named = font.and_then(|node| node.attribute("name"));
        let explicit_meta = font.and_then(|node| node.attribute("metaFont"));
        ensure!(
            named.is_none() || explicit_meta.is_none(),
            "Conflicting AppKit named and system font"
        );
        let meta = explicit_meta.unwrap_or(if size_class == 1 {
            "smallSystem"
        } else {
            "system"
        });
        let (font_name, default_size, flags) = if let Some(name) = named {
            ensure!(!name.is_empty(), "Empty AppKit font name");
            (name, 13., 16u64)
        } else {
            match meta {
                "system" => (".AppleSystemUIFont", 13., 1044u64),
                "smallSystem" => (".AppleSystemUIFont", 11., 3100u64),
                "systemBold" => (".AppleSystemUIFontBold", 13., 2072u64),
                _ => bail!("Unsupported AppKit meta font {meta}"),
            }
        };
        let mut size = default_size;
        if let Some(node) = font {
            attributes(node, &["key", "metaFont", "name", "size"])?;
            ensure!(
                !node.children().any(|n| n.is_element()),
                "Unexpected AppKit font contents"
            );
            size = numeric(node, "size", default_size)?;
            ensure!(size > 0., "Invalid AppKit font size");
        }
        let name = self.string(font_name);
        let flags = if alternate { 16 } else { flags };
        Ok(reference(self.object(
            &["NSFont", "NSObject"],
            [
                ("NSName", name),
                ("NSSize", Value::Real(size)),
                ("NSfFlags", flags.into()),
            ],
        )))
    }

    fn control_size(node: Node<'_, '_>) -> Result<u64> {
        Ok(match node.attribute("controlSize").unwrap_or("regular") {
            "regular" => 0,
            "small" => 1,
            other => bail!("Unsupported AppKit control size {other}"),
        })
    }

    fn button_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        if matches!(node.attribute("type"), Some("check" | "radio")) {
            return self.choice_button_cell(node, parent, options);
        }
        if node.attribute("type") == Some("toggle") {
            return self.toggle_button_cell(node, parent, options);
        }
        attributes(
            node,
            &[
                "key",
                "type",
                "title",
                "bezelStyle",
                "alignment",
                "controlSize",
                "borderStyle",
                "inset",
                "tag",
                "keyEquivalent",
                "enabled",
            ],
        )?;
        ensure!(
            node.attribute("type").is_none_or(|v| v == "push")
                && node.attribute("bezelStyle").is_none_or(|v| v == "rounded")
                && node.attribute("alignment").is_none_or(|v| v == "center")
                && node.attribute("borderStyle").is_none_or(|v| v == "border"),
            "Only rounded, centered push-button cells are supported"
        );
        if let Some(behavior) = child(node, "behavior", "behavior") {
            attributes(
                behavior,
                &["key", "pushIn", "lightByBackground", "lightByGray"],
            )?;
            ensure!(
                boolean(behavior, "pushIn", true)?
                    && boolean(behavior, "lightByBackground", true)?
                    && boolean(behavior, "lightByGray", true)?
                    && !behavior.children().any(|n| n.is_element()),
                "Unsupported AppKit button behavior"
            );
        }
        let inset = node.attribute("inset").unwrap_or("2").parse::<u32>()?;
        ensure!(inset <= 3, "Invalid AppKit button inset");
        let size = Self::control_size(node)?;
        let font = self.font(node, size, false)?;
        let alternate = self.font(node, size, true)?;
        let title = keyed_string(node, "title")?;
        let contents = self.localizable(node, "title", &title, options);
        let key = self.string(&keyed_string(node, "keyEquivalent")?);
        let empty = self.string("");
        // Modern Apple rounded push-button cells use text-cell flags and
        // the centered alignment. NSButtonFlags encodes push-in highlight,
        // border, keyboard equivalent and the 2-bit inset value.
        let mut cell_flags = 0x0400_0000u32;
        if !boolean(
            node,
            "enabled",
            boolean(node.parent().unwrap(), "enabled", true)?,
        )? {
            cell_flags |= 1 << 29;
        }
        let flags = (0x8682_0020u32 | (inset << 13)) as i32 as i64;
        let mut fields = dictionary([
            ("NSContents", contents),
            ("NSControlView", reference(parent)),
            ("NSSupport", font),
            ("NSAlternateImage", alternate),
            ("NSAlternateContents", empty),
            ("NSKeyEquivalent", key),
            ("NSCellFlags", (cell_flags as i32 as i64).into()),
            ("NSCellFlags2", (0x0800_0000u64 | (size << 17)).into()),
            ("NSButtonFlags", flags.into()),
            ("NSButtonFlags2", 1u64.into()),
            ("NSPeriodicDelay", 400u64.into()),
            ("NSPeriodicInterval", 75u64.into()),
        ]);
        if let Some(tag) = node.attribute("tag") {
            fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
        }
        Ok(fields)
    }

    pub(super) fn named_color(
        &mut self,
        node: Node<'_, '_>,
        key: &str,
        default: &str,
    ) -> Result<Value> {
        let color = child(node, "color", key);
        let name = color.and_then(|n| n.attribute("name")).unwrap_or(default);
        if let Some(node) = color {
            attributes(node, &["key", "name", "catalog", "colorSpace"])?;
            ensure!(
                node.attribute("catalog") == Some("System")
                    && node.attribute("colorSpace") == Some("catalog")
                    && node.attribute("name").is_some()
                    && !node.children().any(|n| n.is_element()),
                "Only named AppKit System colors are supported"
            );
        }
        // The older Apple keyed archives contain a calibrated grayscale
        // fallback in addition to the name. The runtime can resolve the
        // named color for its actual appearance.
        let white = match name {
            "controlTextColor" | "textColor" | "labelColor" | "headerTextColor"
            | "selectedTextColor" => "0",
            "controlColor" | "controlBackgroundColor" | "selectedTextBackgroundColor" => {
                "0.66666669"
            }
            "textBackgroundColor" => "1",
            "gridColor" => "0.4246723652",
            _ => bail!("Unsupported AppKit System color {name}"),
        };
        let mut samples = white.as_bytes().to_vec();
        samples.push(0);
        let fallback = self.object(
            &["NSColor", "NSObject"],
            [
                ("NSWhite", Value::Data(samples)),
                ("NSColorSpace", 3u64.into()),
            ],
        );
        let catalog = self.string("System");
        let name = self.string(name);
        Ok(reference(self.object(
            &["NSColor", "NSObject"],
            [
                ("NSCatalogName", catalog),
                ("NSColorName", name),
                ("NSColorSpace", 6u64.into()),
                ("NSColor", reference(fallback)),
            ],
        )))
    }

    fn text_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut allowed = vec![
            "key",
            "title",
            "alignment",
            "controlSize",
            "enabled",
            "editable",
            "selectable",
            "scrollable",
            "drawsBackground",
            "sendsActionOnEndEditing",
            "borderStyle",
            "lineBreakMode",
            "state",
            "placeholderString",
        ];
        if node.has_tag_name("comboBoxCell") {
            allowed.extend_from_slice(&[
                "numberOfVisibleItems",
                "completes",
                "hasVerticalScroller",
            ]);
        }
        attributes(node, &allowed)?;
        let size = Self::control_size(node)?;
        let font = self.font(node, size, false)?;
        let title = keyed_string(node, "title")?;
        let contents = self.localizable(node, "title", &title, options);
        let draws = boolean(node, "drawsBackground", false)?;
        let background = self.named_color(
            node,
            "backgroundColor",
            if draws {
                "textBackgroundColor"
            } else {
                "controlColor"
            },
        )?;
        let text_color = self.named_color(
            node,
            "textColor",
            if draws {
                "textColor"
            } else {
                "controlTextColor"
            },
        )?;
        let mut flags = 0x0400_0000u32;
        for (key, default, invert, bit) in [
            (
                "enabled",
                boolean(node.parent().unwrap(), "enabled", true)?,
                true,
                29,
            ),
            ("editable", false, false, 28),
            ("selectable", false, false, 21),
            ("scrollable", false, false, 20),
        ] {
            if boolean(node, key, default)? != invert {
                flags |= 1 << bit;
            }
        }
        if boolean(node, "editable", false)? {
            flags |= 1;
        }
        match node.attribute("state").unwrap_or("off") {
            "off" => (),
            "on" => flags |= 1 << 31,
            _ => bail!("Unsupported AppKit text field state"),
        }
        match node.attribute("borderStyle").unwrap_or("none") {
            "none" => (),
            "border" => flags |= 1 << 23,
            "bezel" => flags |= 1 << 22,
            _ => bail!("Unsupported AppKit text field border"),
        }
        let alignment = match node.attribute("alignment").unwrap_or("natural") {
            "left" => 0u64,
            "right" => 1,
            "center" => 2,
            "justified" => 3,
            "natural" => 4,
            _ => bail!("Unsupported AppKit text field alignment"),
        };
        let mode = match node.attribute("lineBreakMode").unwrap_or("wordWrapping") {
            "wordWrapping" => 0u64,
            "charWrapping" => 1,
            "clipping" => 2,
            "truncatingHead" => 3,
            "truncatingTail" => 4,
            "truncatingMiddle" => 5,
            _ => bail!("Unsupported AppKit line break mode"),
        };
        if mode == 2 || mode == 4 {
            flags |= 1 << 6;
        }
        let mut flags2 = (alignment << 26) | (size << 17) | (mode << 9);
        if boolean(node, "sendsActionOnEndEditing", false)? {
            flags2 |= 1 << 22;
        }
        let mut fields = dictionary([
            ("NSContents", contents),
            ("NSControlView", reference(parent)),
            ("NSSupport", font),
            ("NSBackgroundColor", background),
            ("NSTextColor", text_color),
            ("NSCellFlags", (flags as i32 as i64).into()),
            ("NSCellFlags2", flags2.into()),
        ]);
        if draws {
            fields.insert("NSDrawsBackground".into(), true.into());
        }
        let placeholder = keyed_string(node, "placeholderString")?;
        if !placeholder.is_empty() {
            fields.insert(
                "NSPlaceholderString".into(),
                self.localizable(node, "placeholderString", &placeholder, options),
            );
        }
        Ok(fields)
    }

    fn constraint(&mut self, node: Node<'_, '_>, parent: usize) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "firstItem",
                "firstAttribute",
                "secondItem",
                "secondAttribute",
                "relation",
                "constant",
                "multiplier",
                "priority",
                "symbolic",
            ],
        )?;
        ensure!(
            !node.children().any(|n| n.is_element()),
            "Unexpected nested AppKit constraint"
        );
        let lookup = |key: &str| -> Result<Option<usize>> {
            node.attribute(key)
                .map(|id| {
                    self.ids
                        .get(id)
                        .copied()
                        .with_context(|| format!("Missing AppKit constraint item {id}"))
                })
                .transpose()
        };
        let first = lookup("firstItem")?.unwrap_or(parent);
        let second = lookup("secondItem")?;
        ensure!(
            (self.views.contains(&first) || self.layout_guides.contains(&first))
                && second.is_none_or(
                    |item| self.views.contains(&item) || self.layout_guides.contains(&item)
                ),
            "AppKit constraints require view objects"
        );
        let attr = |key: &str| -> Result<u64> {
            Ok(
                match node
                    .attribute(key)
                    .context("Missing AppKit constraint attribute")?
                {
                    "left" => 1,
                    "right" => 2,
                    "top" => 3,
                    "bottom" => 4,
                    "leading" => 5,
                    "trailing" => 6,
                    "width" => 7,
                    "height" => 8,
                    "centerX" => 9,
                    "centerY" => 10,
                    "baseline" => 11,
                    other => bail!("Unsupported AppKit layout attribute {other}"),
                },
            )
        };
        let first_attr = attr("firstAttribute")?;
        let mut fields = dictionary([
            ("NSFirstItem", reference(first)),
            ("NSFirstAttribute", first_attr.into()),
            ("NSFirstAttributeV2", first_attr.into()),
            ("NSShouldBeArchived", true.into()),
        ]);
        if let Some(second) = second {
            let attr = attr("secondAttribute")?;
            fields.insert("NSSecondItem".into(), reference(second));
            fields.insert("NSSecondAttribute".into(), attr.into());
            fields.insert("NSSecondAttributeV2".into(), attr.into());
        } else {
            ensure!(
                matches!(first_attr, 7 | 8) && node.attribute("secondAttribute").is_none(),
                "A single-item AppKit constraint must set width or height"
            );
        }
        let relation = match node.attribute("relation").unwrap_or("equal") {
            "equal" => 0i64,
            "lessThanOrEqual" => -1,
            "greaterThanOrEqual" => 1,
            _ => bail!("Unsupported AppKit constraint relation"),
        };
        if relation != 0 {
            fields.insert("NSRelation".into(), relation.into());
        }
        if boolean(node, "symbolic", false)? {
            ensure!(
                second.is_some(),
                "A symbolic AppKit constraint requires two items"
            );
            fields.insert("NSSymbolicConstant".into(), self.string("NSSpace"));
        } else {
            let constant = numeric(node, "constant", 0.)?;
            if constant != 0. {
                fields.insert("NSConstant".into(), Value::Real(constant));
                fields.insert("NSConstantV2".into(), Value::Real(constant));
            }
        }
        if let Some(multiplier) = node.attribute("multiplier") {
            let multiplier = ratio(multiplier).context("Invalid AppKit constraint multiplier")?;
            ensure!(
                multiplier.is_finite() && multiplier > 0.,
                "Invalid AppKit constraint multiplier"
            );
            if multiplier != 1. {
                fields.insert("NSMultiplier".into(), Value::Real(f64::from(multiplier)));
            }
        }
        let priority = numeric(node, "priority", 1000.)?;
        ensure!(
            (1. ..=1000.).contains(&priority) && priority.fract() == 0.,
            "Invalid AppKit constraint priority"
        );
        if priority != 1000. {
            fields.insert("NSPriority".into(), (priority as u64).into());
        }
        Ok(fields)
    }
}
