//! AppKit tab and scroll containers. Object and responder references come
//! from the corresponding Apple-generated NIBArchive captures.
use super::{extras::view_attributes, *};

fn tab_item_view<'a, 'input>(node: Node<'a, 'input>) -> Result<Node<'a, 'input>> {
    child(node, "view", "view")
        .or_else(|| child(node, "customView", "view"))
        .context("Missing AppKit tab item view")
}

fn tab_items<'a, 'input>(node: Node<'a, 'input>) -> Result<Vec<Node<'a, 'input>>> {
    let group = children(node, "tabViewItems")
        .next()
        .context("Missing AppKit tab view items")?;
    let items = group
        .children()
        .filter(Node::is_element)
        .collect::<Vec<_>>();
    ensure!(!items.is_empty(), "Empty AppKit tab view");
    Ok(items)
}

fn selected_tab<'a, 'input>(node: Node<'a, 'input>) -> Result<&'a str> {
    let items = tab_items(node)?;
    if let Some(selected) = node.attribute("initialItem") {
        ensure!(
            items
                .iter()
                .any(|item| item.attribute("id") == Some(selected)),
            "Unknown AppKit selected tab view item {selected}"
        );
        Ok(selected)
    } else {
        items[0]
            .attribute("id")
            .context("Missing AppKit tab view item id")
    }
}

impl Archive {
    pub(super) fn tab_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &[
                "type",
                "initialItem",
                "allowsTruncatedLabels",
                "drawsBackground",
            ],
        )?;
        let style = match node.attribute("type").unwrap_or("topTabsBezelBorder") {
            "topTabsBezelBorder" => 0u64,
            "leftTabsBezelBorder" => 1,
            "bottomTabsBezelBorder" => 2,
            "rightTabsBezelBorder" => 3,
            "noTabsBezelBorder" => 4,
            "noTabsLineBorder" => 5,
            "noTabsNoBorder" => 6,
            other => bail!("Unsupported AppKit tab view style {other}"),
        };
        let mut fields = self.view_fields(node, parent, index, options)?;
        let selected = selected_tab(node)?;
        let items = tab_items(node)?;
        let mut ids = Vec::new();
        let mut selected_view = None;
        for item in items {
            self.populate(item, index, options)?;
            let id = item.attribute("id").unwrap();
            ids.push(self.ids[id]);
            if id == selected {
                let view = tab_item_view(item)?;
                selected_view = Some(self.ids[view.attribute("id").unwrap()]);
            }
        }
        let selected_view = selected_view.context("Missing AppKit selected tab view")?;
        // The default top-tab bezel and small system font establish the
        // content rectangle independently of the selected item's design frame.
        // Side-tab styles preserve the authored outer frame. Interface Builder's
        // enlargement of undersized frames depends on Apple font label metrics.
        let frame = rect(child(node, "rect", "frame").context("Missing AppKit tab view frame")?)?;
        let content = match style {
            0 => [10., 33., frame[2] - 20., frame[3] - 46.],
            1 => [32., 7., frame[2] - 42., frame[3] - 20.],
            2 => [10., 7., frame[2] - 20., frame[3] - 38.],
            3 => [10., 7., frame[2] - 41., frame[3] - 20.],
            4 => [10., 7., frame[2] - 20., frame[3] - 20.],
            5 => [1., 1., frame[2] - 2., frame[3] - 2.],
            6 => [0., 0., frame[2], frame[3]],
            _ => unreachable!(),
        };
        self.update_view_frame(
            selected_view,
            [
                content[0],
                content[1],
                content[2].max(0.),
                content[3].max(0.),
            ],
        );
        fields.insert("NSTabViewItems".into(), self.array(&ids, true));
        fields.insert(
            "NSSelectedTabViewItem".into(),
            reference(self.ids[selected]),
        );
        fields.insert("NSSubviews".into(), self.array(&[selected_view], true));
        fields.insert("NSNextKeyView".into(), reference(selected_view));
        fields.insert("NSFont".into(), self.font(node, 1, false)?);
        fields.insert("NSTvFlags".into(), style.into());
        fields.insert(
            "NSAllowTruncatedLabels".into(),
            boolean(node, "allowsTruncatedLabels", true)?.into(),
        );
        fields.insert(
            "NSDrawsBackground".into(),
            boolean(node, "drawsBackground", true)?.into(),
        );
        Ok(fields)
    }

    pub(super) fn tab_view_item(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(node, &["label"])?;
        let tab = node
            .parent()
            .and_then(|items| items.parent())
            .filter(|tab| tab.has_tag_name("tabView"))
            .context("AppKit tab item outside a tab view")?;
        let view = tab_item_view(node)?;
        let selected = selected_tab(tab)? == node.attribute("id").unwrap();
        self.populate(view, if selected { parent } else { index }, options)?;
        let view_id = self.ids[view.attribute("id").unwrap()];
        if selected {
            self.objects[view_id]
                .as_dictionary_mut()
                .unwrap()
                .insert("NSNextKeyView".into(), reference(parent));
        }
        let label = self.localizable(
            node,
            "label",
            node.attribute("label").unwrap_or(""),
            options,
        );
        let color = self.named_color(node, "color", "controlColor")?;
        Ok(dictionary([
            ("NSView", reference(view_id)),
            ("NSLabel", label),
            ("NSColor", color),
            ("NSTabView", reference(parent)),
        ]))
    }

    pub(super) fn scroll_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &[
                "borderType",
                "hasVerticalScroller",
                "hasHorizontalScroller",
                "autohidesScrollers",
                "usesPredominantAxisScrolling",
                "horizontalLineScroll",
                "horizontalPageScroll",
                "verticalLineScroll",
                "verticalPageScroll",
            ],
        )?;
        for key in [
            "horizontalLineScroll",
            "horizontalPageScroll",
            "verticalLineScroll",
            "verticalPageScroll",
        ] {
            ensure!(
                numeric(node, key, 10.)? == 10.,
                "Unsupported nondefault scroll increment {key}"
            );
        }
        let autohide = boolean(node, "autohidesScrollers", false)?;
        let axis = boolean(node, "usesPredominantAxisScrolling", true)?;
        let has_horizontal = boolean(
            node,
            "hasHorizontalScroller",
            child(node, "scroller", "horizontalScroller").is_some(),
        )?;
        let has_vertical = boolean(node, "hasVerticalScroller", true)?;
        let border_style = match node.attribute("borderType").unwrap_or("bezel") {
            "none" => 0u64,
            "line" => 1,
            "bezel" => 2,
            other => bail!("Unsupported AppKit scroll view border {other}"),
        };
        let border = if border_style == 0 { 0. } else { 1. };
        let mut fields = self.view_fields(node, parent, index, options)?;
        let clip = child(node, "clipView", "contentView")
            .context("Missing AppKit scroll view clip view")?;
        let horizontal = child(node, "scroller", "horizontalScroller");
        let vertical = child(node, "scroller", "verticalScroller");
        ensure!(
            has_horizontal == horizontal.is_some() && has_vertical == vertical.is_some(),
            "AppKit scroll view scroller declarations do not match enabled scrollers"
        );
        self.populate(clip, index, options)?;
        let clip_id = self.ids[clip.attribute("id").unwrap()];
        let frame =
            rect(child(node, "rect", "frame").context("Missing AppKit scroll view frame")?)?;
        let clip_frame =
            rect(child(clip, "rect", "frame").context("Missing AppKit clip view frame")?)?;
        let document = children(clip, "subviews")
            .next()
            .and_then(|group| group.children().find(Node::is_element))
            .context("Missing AppKit scroll view document")?;
        let document_id = self.ids[document.attribute("id").unwrap()];
        let mut document_frame =
            rect(child(document, "rect", "frame").context("Missing AppKit document frame")?)?;
        // A bordered horizontal-only scroll view uses the captured overlay
        // geometry. Other enabled scrollers occupy seventeen points.
        let hidden_h = autohide
            && horizontal
                .map(|s| boolean(s, "hidden", false))
                .transpose()?
                .unwrap_or(false);
        let hidden_v = autohide
            && vertical
                .map(|s| boolean(s, "hidden", false))
                .transpose()?
                .unwrap_or(false);
        let overlay_horizontal = border != 0. && has_horizontal && !has_vertical;
        let width =
            (frame[2] - 2. * border - if has_vertical && !hidden_v { 17. } else { 0. }).max(0.);
        let height = (frame[3]
            - 2. * border
            - if has_horizontal && !hidden_h && !overlay_horizontal {
                17.
            } else {
                0.
            })
        .max(0.);
        self.update_view_frame(clip_id, [border, border, width, height]);
        if border != 0. || has_horizontal {
            ensure!(
                (clip_frame[..2] == [0., 0.] || clip_frame[..2] == [border, border])
                    && document_frame[..2] == [0., 0.],
                "Unsupported AppKit scroll content origin"
            );
            document_frame[1] += height - clip_frame[3];
            self.update_view_frame(document_id, document_frame);
        }
        let mut subviews = vec![clip_id];
        let mut bounds_y = 0.;
        if let Some(horizontal) = horizontal {
            ensure!(
                boolean(horizontal, "horizontal", false)?,
                "Horizontal AppKit scroller must be horizontal"
            );
            ensure!(
                numeric(horizontal, "doubleValue", 0.)? == 0.,
                "Unsupported nondefault AppKit horizontal scroll position"
            );
            self.populate(horizontal, index, options)?;
            let id = self.ids[horizontal.attribute("id").unwrap()];
            let original = rect(
                child(horizontal, "rect", "frame")
                    .context("Missing AppKit horizontal scroller frame")?,
            )?;
            if hidden_h {
                self.objects[id]
                    .as_dictionary_mut()
                    .unwrap()
                    .remove("NSPercent");
            } else {
                bounds_y = original[3];
                let bounds = self.string(&rect_value([0., bounds_y, width, height]));
                self.objects[clip_id]
                    .as_dictionary_mut()
                    .unwrap()
                    .insert("NSBounds".into(), bounds);
                self.update_view_frame(
                    id,
                    [
                        border + 7.5,
                        (frame[3] - border - 17.).max(0.),
                        (width - if has_vertical { 7.5 } else { 15. }).max(0.),
                        17.,
                    ],
                );
                let scroller = self.objects[id].as_dictionary_mut().unwrap();
                let percent = if document_frame[2] == 0. {
                    1.
                } else {
                    (width / document_frame[2]).min(1.)
                };
                scroller.insert("NSPercent".into(), Value::Real(percent));
                if overlay_horizontal {
                    scroller.insert("NSViewIsLayerTreeHost".into(), true.into());
                }
            }
            fields.insert("NSHScroller".into(), reference(id));
            subviews.push(id);
        }
        if let Some(vertical) = vertical {
            ensure!(
                !boolean(vertical, "horizontal", false)?,
                "Vertical AppKit scroller cannot be horizontal"
            );
            if border != 0. || has_horizontal {
                ensure!(
                    numeric(vertical, "doubleValue", 1.)? == 1.,
                    "Unsupported nondefault AppKit vertical scroll position"
                );
            }
            self.populate(vertical, index, options)?;
            let id = self.ids[vertical.attribute("id").unwrap()];
            if hidden_v {
                self.objects[id]
                    .as_dictionary_mut()
                    .unwrap()
                    .remove("NSPercent");
            } else {
                self.update_view_frame(
                    id,
                    [
                        border + width,
                        border,
                        17.,
                        (height - if has_horizontal { 0. } else { 7.5 }).max(0.),
                    ],
                );
                if border != 0. || has_horizontal {
                    let scroller = self.objects[id].as_dictionary_mut().unwrap();
                    let percent = if document_frame[3] == 0. {
                        1.
                    } else {
                        (height / document_frame[3]).min(1.)
                    };
                    let value = if document_frame[3] > height {
                        (1. - (bounds_y - document_frame[1]) / (document_frame[3] - height))
                            .clamp(0., 1.)
                    } else {
                        1.
                    };
                    scroller.insert("NSPercent".into(), Value::Real(percent));
                    scroller.insert("NSCurValue".into(), Value::Real(value));
                }
            }
            fields.insert("NSVScroller".into(), reference(id));
            subviews.push(id);
        }
        fields.insert("NSSubviews".into(), self.array(&subviews, true));
        fields.insert("NSNextKeyView".into(), reference(clip_id));
        fields.insert("NSContentView".into(), reference(clip_id));
        fields.insert(
            "NSsFlags".into(),
            (133120u64
                + 65536 * u64::from(axis)
                + 512 * u64::from(autohide)
                + border_style
                + 16 * u64::from(has_vertical)
                + 64 * u64::from(has_vertical && !hidden_v)
                + 32 * u64::from(has_horizontal)
                + 128 * u64::from(has_horizontal && !hidden_h))
            .into(),
        );
        fields.insert("NSMinMagnification".into(), Value::Real(0.25));
        fields.insert("NSMaxMagnification".into(), Value::Real(4.));
        fields.insert("NSMagnification".into(), Value::Real(1.));
        let action = self.string("_panWithGestureRecognizer:");
        let recognizer = self.object(
            &["NSPanGestureRecognizer", "NSGestureRecognizer", "NSObject"],
            [
                ("NSGestureRecognizer.allowedTouchTypes", 1u64.into()),
                ("NSGestureRecognizer.action", action),
                ("NSGestureRecognizer.target", reference(index)),
                ("NSGestureRecognizer.delegate", reference(index)),
                ("NSPanGestureRecognizer.buttonMask", 0u64.into()),
                (
                    "NSPanGestureRecognizer.numberOfTouchesRequired",
                    1u64.into(),
                ),
            ],
        );
        fields.insert(
            "NSGestureRecognizers".into(),
            self.array(&[recognizer], false),
        );
        Ok(fields)
    }

    pub(super) fn clip_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &[])?;
        let group = children(node, "subviews")
            .next()
            .context("Missing AppKit clip view document")?;
        let views = group
            .children()
            .filter(Node::is_element)
            .collect::<Vec<_>>();
        let [view] = views.as_slice() else {
            bail!("AppKit clip view requires one document view")
        };
        let mut fields = self.view_fields(node, parent, index, options)?;
        let flags = fields["NSvFlags"].as_signed_integer().unwrap();
        fields.insert("NSvFlags".into(), (flags & !0x3f).into());
        let view = self.ids[view.attribute("id").unwrap()];
        fields.insert("NSDocView".into(), reference(view));
        fields.insert("NSNextKeyView".into(), reference(view));
        fields.insert(
            "NSBGColor".into(),
            self.named_color(node, "backgroundColor", "controlBackgroundColor")?,
        );
        fields.insert("NScvFlags".into(), 4u64.into());
        fields.insert("NSAutomaticallyAdjustsContentInsets".into(), true.into());
        Ok(fields)
    }

    pub(super) fn scroller(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &["enabled", "tag", "doubleValue", "horizontal", "controlSize"],
        )?;
        let horizontal = boolean(node, "horizontal", false)?;
        ensure!(
            children(node, "connections").next().is_none(),
            "Unsupported explicit AppKit scroller connections"
        );
        let scroll = node
            .parent()
            .filter(|parent| parent.has_tag_name("scrollView"))
            .context("AppKit scroller must belong to a scroll view")?;
        let clip = child(scroll, "clipView", "contentView")
            .context("Missing AppKit scroll view clip view")?;
        let document = children(clip, "subviews")
            .next()
            .and_then(|group| group.children().find(Node::is_element))
            .context("Missing AppKit scroller document view")?;
        let dimension = if horizontal { 2 } else { 3 };
        let clip_height =
            rect(child(clip, "rect", "frame").context("Missing AppKit clip frame")?)?[dimension];
        let doc_height =
            rect(child(document, "rect", "frame").context("Missing AppKit document frame")?)?
                [dimension];
        let percent = if doc_height == 0. {
            1.
        } else {
            (clip_height / doc_height).min(1.)
        };
        let value = numeric(node, "doubleValue", if horizontal { 0. } else { 1. })?;
        ensure!((0. ..=1.).contains(&value), "Invalid AppKit scroller value");
        let mut fields = self.view_fields(node, parent, index, options)?;
        self.control_metadata(node, &mut fields, Self::control_size(node)?, 0, false, 4)?;
        let action = self.string("_doScroller:");
        for (key, value) in [
            ("NSControlWritingDirection", 0u64.into()),
            ("NSControlAction", action.clone()),
            ("NSControlTarget", reference(parent)),
            ("NSAction", action),
            ("NSTarget", reference(parent)),
            ("NSPercent", Value::Real(percent)),
        ] {
            fields.insert(key.into(), value);
        }
        if horizontal {
            fields.insert("NSsFlags".into(), 1u64.into());
        }
        if value != 0. || !horizontal {
            fields.insert("NSCurValue".into(), Value::Real(value));
        }
        Ok(fields)
    }
}
