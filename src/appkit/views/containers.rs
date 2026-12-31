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
        ensure!(
            node.attribute("type")
                .is_none_or(|value| value == "topTabsBezelBorder"),
            "Unsupported AppKit tab view style"
        );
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
        let frame = rect(child(node, "rect", "frame").context("Missing AppKit tab view frame")?)?;
        self.update_view_frame(
            selected_view,
            [10., 33., (frame[2] - 20.).max(0.), (frame[3] - 46.).max(0.)],
        );
        fields.insert("NSTabViewItems".into(), self.array(&ids, true));
        fields.insert(
            "NSSelectedTabViewItem".into(),
            reference(self.ids[selected]),
        );
        fields.insert("NSSubviews".into(), self.array(&[selected_view], true));
        fields.insert("NSNextKeyView".into(), reference(selected_view));
        fields.insert("NSFont".into(), self.font(node, 1, false)?);
        fields.insert("NSTvFlags".into(), 0u64.into());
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
            &["borderType", "hasVerticalScroller", "hasHorizontalScroller"],
        )?;
        ensure!(
            node.attribute("borderType")
                .is_none_or(|value| value == "none")
                && boolean(node, "hasVerticalScroller", true)?
                && !boolean(node, "hasHorizontalScroller", false)?,
            "Only borderless AppKit scroll views with a vertical scroller are currently supported"
        );
        let mut fields = self.view_fields(node, parent, index, options)?;
        let clip = child(node, "clipView", "contentView")
            .context("Missing AppKit scroll view clip view")?;
        let scroller = child(node, "scroller", "verticalScroller")
            .context("Missing AppKit vertical scroller")?;
        self.populate(clip, index, options)?;
        self.populate(scroller, index, options)?;
        let clip_id = self.ids[clip.attribute("id").unwrap()];
        let scroller_id = self.ids[scroller.attribute("id").unwrap()];
        // Borderless scroll views with a regular vertical scroller use
        // AppKit's captured 17-point legacy scroller width and bottom inset.
        let frame =
            rect(child(node, "rect", "frame").context("Missing AppKit scroll view frame")?)?;
        let width = (frame[2] - 17.).max(0.);
        self.update_view_frame(clip_id, [0., 0., width, frame[3]]);
        self.update_view_frame(
            scroller_id,
            [width, 0., frame[2] - width, (frame[3] - 7.5).max(0.)],
        );
        fields.insert(
            "NSSubviews".into(),
            self.array(&[clip_id, scroller_id], true),
        );
        fields.insert("NSNextKeyView".into(), reference(clip_id));
        fields.insert("NSContentView".into(), reference(clip_id));
        fields.insert("NSVScroller".into(), reference(scroller_id));
        fields.insert("NSsFlags".into(), 198736u64.into());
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
        ensure!(
            !boolean(node, "horizontal", false)?,
            "Horizontal AppKit scrollbars are currently unsupported"
        );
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
        let clip_height =
            rect(child(clip, "rect", "frame").context("Missing AppKit clip frame")?)?[3];
        let doc_height =
            rect(child(document, "rect", "frame").context("Missing AppKit document frame")?)?[3];
        let percent = if doc_height == 0. {
            1.
        } else {
            (clip_height / doc_height).min(1.)
        };
        let value = numeric(node, "doubleValue", 1.)?;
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
            ("NSCurValue", Value::Real(value)),
            ("NSPercent", Value::Real(percent)),
        ] {
            fields.insert(key.into(), value);
        }
        Ok(fields)
    }
}
