//! Standard cell controls compiled from reference AppKit NIBArchive fields.
use super::{extras::view_attributes, *};

impl Archive {
    fn standard_cell_control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
        cell_kind: &str,
    ) -> Result<Dictionary> {
        view_attributes(node, &["enabled", "tag"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let cell = child(node, cell_kind, "cell").context("Missing AppKit control cell")?;
        self.populate(cell, index, options)?;
        fields.insert(
            "NSCell".into(),
            reference(self.ids[cell.attribute("id").unwrap()]),
        );
        self.control_metadata(node, &mut fields, Self::control_size(cell)?, 0, false, 4)?;
        self.default_hugging(&mut fields, "{250, 250}");
        Ok(fields)
    }

    pub(super) fn popup_control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields =
            self.standard_cell_control(node, parent, index, options, "popUpButtonCell")?;
        fields.insert("NSControlLineBreakMode".into(), 4u64.into());
        fields.insert("IBNSShadowedSymbolConfiguration".into(), reference(0));
        Ok(fields)
    }

    pub(super) fn popup_cell(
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
                "type",
                "title",
                "bezelStyle",
                "borderStyle",
                "alignment",
                "lineBreakMode",
                "inset",
                "controlSize",
                "selectedItem",
            ],
        )?;
        ensure!(
            node.attribute("type").is_none_or(|value| value == "push")
                && node
                    .attribute("bezelStyle")
                    .is_none_or(|value| value == "rounded")
                && node
                    .attribute("borderStyle")
                    .is_none_or(|value| value == "border")
                && node
                    .attribute("alignment")
                    .is_none_or(|value| value == "left")
                && node
                    .attribute("lineBreakMode")
                    .is_none_or(|value| value == "truncatingTail")
                && node.attribute("inset").is_none_or(|value| value == "2")
                && Self::control_size(node)? == 0,
            "Unsupported AppKit popup button style"
        );
        if let Some(behavior) = child(node, "behavior", "behavior") {
            attributes(behavior, &["key", "lightByBackground", "lightByGray"])?;
            ensure!(
                boolean(behavior, "lightByBackground", true)?
                    && boolean(behavior, "lightByGray", true)?
                    && !behavior.children().any(|child| child.is_element()),
                "Unsupported AppKit popup button behavior"
            );
        }
        let menu = child(node, "menu", "menu").context("Missing AppKit popup button menu")?;
        let items = children(menu, "items")
            .next()
            .context("Missing AppKit popup menu items")?;
        let items: Vec<_> = items.children().filter(Node::is_element).collect();
        let first = *items.first().context("Empty AppKit popup menu")?;
        let selection = node
            .attribute("selectedItem")
            .map(|id| {
                items
                    .iter()
                    .position(|item| item.attribute("id") == Some(id))
                    .with_context(|| format!("Unknown selected AppKit popup menu item {id}"))
            })
            .transpose()?;
        let displayed = selection.map_or(first, |index| items[index]);
        ensure!(
            node.attribute("title").is_none_or(|value| value.is_empty() || displayed.attribute("title") == Some(value)),
            "Unsupported AppKit popup title that differs from its selected menu item"
        );
        self.populate(menu, index, options)?;
        let menu_id = self.ids[menu.attribute("id").unwrap()];
        let empty = self.string("");
        let (selected, title, flags, selected_index) = if let Some(position) = selection {
            let item = self.ids[displayed.attribute("id").unwrap()];
            let title = self.objects[item].as_dictionary().unwrap()["NSTitle"].clone();
            (
                reference(item),
                title,
                0x8400_0040u32 as i32 as i64,
                position as i64,
            )
        } else {
            (reference(0), empty.clone(), 0x0400_0040, -1)
        };
        let font = self.font(node, 0, false)?;
        let font_id = font.as_uid().unwrap().get() as usize;
        self.objects[font_id]
            .as_dictionary_mut()
            .unwrap()
            .insert("NSfFlags".into(), 1558u64.into());
        Ok(dictionary([
            ("NSCellFlags", flags.into()),
            ("NSCellFlags2", 2048u64.into()),
            ("NSContents", title),
            ("NSSupport", font),
            ("NSControlView", reference(parent)),
            ("NSButtonFlags", 0x0680_4000u64.into()),
            ("NSButtonFlags2", 1u64.into()),
            ("NSBezelStyle", 1u64.into()),
            ("NSAlternateContents", empty.clone()),
            ("NSKeyEquivalent", empty),
            ("NSPeriodicDelay", 400u64.into()),
            ("NSPeriodicInterval", 75u64.into()),
            ("NSAuxButtonType", 0u64.into()),
            ("NSMenuItem", selected),
            ("NSMenuItemRespectAlignment", true.into()),
            ("NSMenu", reference(menu_id)),
            ("NSSelectedIndex", selected_index.into()),
            ("NSPreferredEdge", 1u64.into()),
            ("NSUsesItemFromMenu", true.into()),
            ("NSAltersState", true.into()),
            ("NSArrowPosition", 2u64.into()),
        ]))
    }

    pub(super) fn path_control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields = self.standard_cell_control(node, parent, index, options, "pathCell")?;
        let types = self.drag_types(&["Apple URL pasteboard type", "NSFilenamesPboardType"]);
        fields.insert("NSDragTypes".into(), types);
        Ok(fields)
    }

    pub(super) fn path_cell(&mut self, node: Node<'_, '_>, parent: usize) -> Result<Dictionary> {
        attributes(node, &["key", "alignment", "controlSize", "pathStyle"])?;
        ensure!(
            node.attribute("alignment")
                .is_none_or(|value| value == "left")
                && node
                    .attribute("pathStyle")
                    .is_none_or(|value| value == "standard"),
            "Unsupported AppKit path control alignment or style"
        );
        let size = Self::control_size(node)?;
        let support = self.font(node, size, false)?;
        Ok(dictionary([
            ("NSCellFlags", 0x0400_0000u64.into()),
            ("NSCellFlags2", (size << 17).into()),
            ("NSSupport", support),
            ("NSControlView", reference(parent)),
            ("NSDelegate", reference(parent)),
        ]))
    }

    pub(super) fn segmented_control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields =
            self.standard_cell_control(node, parent, index, options, "segmentedCell")?;
        fields.insert("NSSubviews".into(), self.array(&[], true));
        Ok(fields)
    }

    pub(super) fn segmented_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "borderStyle",
                "alignment",
                "style",
                "trackingMode",
                "controlSize",
            ],
        )?;
        ensure!(
            node.attribute("alignment")
                .is_none_or(|value| value == "left")
                && node
                    .attribute("style")
                    .is_none_or(|value| value == "rounded")
                && node
                    .attribute("borderStyle")
                    .is_none_or(|value| value == "border")
                && node
                    .attribute("trackingMode")
                    .is_none_or(|value| value == "selectOne"),
            "Unsupported AppKit segmented control style or tracking mode"
        );
        let size = Self::control_size(node)?;
        let font = self.font(node, size, false)?;
        let group = children(node, "segments")
            .next()
            .context("Missing AppKit segmented control items")?;
        attributes(group, &[])?;
        let mut items = Vec::new();
        let mut selected = false;
        for (position, segment) in group.children().filter(Node::is_element).enumerate() {
            attributes(segment, &["label", "width", "selected"])?;
            ensure!(
                segment.has_tag_name("segment")
                    && !segment.children().any(|child| child.is_element()),
                "Unsupported nested AppKit segment feature"
            );
            let width = numeric(segment, "width", 0.)?;
            ensure!(width >= 0., "Invalid AppKit segmented control item width");
            let label = segment.attribute("label").unwrap_or("");
            let text = self.localizable(
                node,
                &format!("ibShadowedLabels[{position}]"),
                label,
                options,
            );
            let mut fields = vec![
                ("NSSegmentItemWidth", Value::Real(width)),
                ("NSSegmentItemLabel", text),
                ("NSSegmentItemImageScaling", 0u64.into()),
            ];
            if boolean(segment, "selected", false)? {
                ensure!(
                    !selected,
                    "Multiple selected items in single-selection AppKit segmented control"
                );
                selected = true;
                fields.push(("NSSegmentItemSelected", true.into()));
            }
            items.push(self.object(&["NSSegmentItem", "NSObject"], fields));
        }
        let items = self.array(&items, true);
        Ok(dictionary([
            ("NSCellFlags", 0x0480_0000u64.into()),
            ("NSCellFlags2", (size << 17).into()),
            ("NSSupport", font),
            ("NSControlView", reference(parent)),
            ("NSSegmentImages", items),
            ("NSSegmentStyle", 1u64.into()),
            ("NSSegmentDistribution", 0u64.into()),
        ]))
    }

    pub(super) fn date_picker(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields =
            self.standard_cell_control(node, parent, index, options, "datePickerCell")?;
        fields.insert("presentsCalendarOverlay".into(), false.into());
        Ok(fields)
    }

    pub(super) fn date_picker_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "alignment",
                "borderStyle",
                "drawsBackground",
                "datePickerStyle",
                "controlSize",
            ],
        )?;
        ensure!(
            node.attribute("alignment")
                .is_none_or(|value| value == "left")
                && node
                    .attribute("borderStyle")
                    .is_none_or(|value| value == "bezel")
                && node
                    .attribute("datePickerStyle")
                    .is_none_or(|value| value == "textFieldAndStepper")
                && boolean(node, "drawsBackground", true)?,
            "Unsupported AppKit date picker style"
        );
        if let Some(elements) = child(node, "datePickerElements", "datePickerElements") {
            attributes(elements, &["key", "yearMonthDay"])?;
            ensure!(
                boolean(elements, "yearMonthDay", true)?
                    && !elements.children().any(|child| child.is_element()),
                "Unsupported AppKit date picker elements"
            );
        }
        let date =
            child(node, "date", "date").context("Missing AppKit explicit date picker value")?;
        attributes(date, &["key", "timeIntervalSinceReferenceDate"])?;
        ensure!(
            !date.children().any(|child| child.is_element()),
            "Unexpected nested AppKit date value"
        );
        let time = numeric(date, "timeIntervalSinceReferenceDate", 0.)?;
        let date =
            reference(self.object(&["NSDate", "NSObject"], [("NS.time", Value::Real(time))]));
        let size = Self::control_size(node)?;
        let font = self.font(node, size, false)?;
        let background = self.named_color(node, "backgroundColor", "controlBackgroundColor")?;
        let text = self.named_color(node, "textColor", "controlTextColor")?;
        Ok(dictionary([
            ("NSCellFlags", 0x0440_0000u64.into()),
            ("NSCellFlags2", (size << 17).into()),
            ("NSContents", date),
            ("NSSupport", font),
            ("NSControlView", reference(parent)),
            ("NSTimeInterval", Value::Real(0.)),
            ("NSBackgroundColor", background),
            ("NSTextColor", text),
            ("NSDatePickerUseCurrentDateDuringDecoding", false.into()),
        ]))
    }

    pub(super) fn color_well(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["enabled", "tag", "bordered", "controlSize"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        self.control_metadata(node, &mut fields, Self::control_size(node)?, 0, false, 4)?;
        fields.insert("NSControlWritingDirection".into(), 0u64.into());
        fields.insert("NSSubviews".into(), self.array(&[], true));
        fields.insert(
            "NSDragTypes".into(),
            self.drag_types(&["NSColor pasteboard type"]),
        );
        fields.insert(
            "NSIsBordered".into(),
            boolean(node, "bordered", true)?.into(),
        );
        let color = child(node, "color", "color").context("Missing AppKit color well color")?;
        let color = if color.attribute("colorSpace") == Some("catalog") {
            self.named_color(node, "color", "controlColor")?
        } else {
            self.component_color(color)?
        };
        fields.insert("NSColor".into(), color);
        Ok(fields)
    }

    pub(super) fn component_color(&mut self, node: Node<'_, '_>) -> Result<Value> {
        attributes(
            node,
            &[
                "key",
                "red",
                "green",
                "blue",
                "white",
                "alpha",
                "colorSpace",
                "customColorSpace",
            ],
        )?;
        let space = node.attribute("customColorSpace").unwrap_or("");
        ensure!(
            node.attribute("colorSpace") == Some("custom")
                && matches!(space, "sRGB" | "displayP3" | "genericGamma22GrayColorSpace")
                && !node.children().any(|child| child.is_element()),
            "Unsupported AppKit explicit color space {space}"
        );
        let gray = space == "genericGamma22GrayColorSpace";
        ensure!(
            if gray {
                ["red", "green", "blue"]
                    .iter()
                    .all(|key| node.attribute(*key).is_none())
            } else {
                node.attribute("white").is_none()
            },
            "Invalid AppKit color components for {space}"
        );
        let rgb = [
            numeric(node, "red", 0.)?,
            numeric(node, "green", 0.)?,
            numeric(node, "blue", 0.)?,
        ];
        let white = numeric(node, "white", 0.)?;
        let alpha = numeric(node, "alpha", 1.)?;
        ensure!(
            rgb.iter()
                .chain([&white, &alpha])
                .all(|value| (0. ..=1.).contains(value)),
            "Invalid AppKit color component"
        );
        self.color_components(space, rgb, white, alpha)
    }

    pub(super) fn srgb_components(&mut self, rgb: [f64; 3], alpha: f64) -> Result<Value> {
        self.color_components("sRGB", rgb, 0., alpha)
    }

    fn color_components(
        &mut self,
        space: &str,
        rgb: [f64; 3],
        white: f64,
        alpha: f64,
    ) -> Result<Value> {
        let gray = space == "genericGamma22GrayColorSpace";
        let calibrated = crate::colour::calibrated(&format!("custom {space}"), rgb, white)
            .context("Unable to convert AppKit color to calibrated components")?;
        let mut fallback = if gray {
            format!("{:.10}", calibrated[0])
        } else {
            format!(
                "{:.10} {:.10} {:.10}",
                calibrated[0], calibrated[1], calibrated[2]
            )
        };
        if alpha != 1. {
            fallback.push_str(&format!(" {alpha}"));
        }
        fallback.push('\0');
        let components = if gray {
            format!("{white} {alpha}")
        } else {
            format!("{} {} {} {}", rgb[0], rgb[1], rgb[2], alpha)
        };
        // The captured AppKit standard space identifiers and color models
        // accompany independent CC0 profiles from Compact-ICC-Profiles.
        let (key, id, icc): (&str, u64, &[u8]) = match space {
            "sRGB" => ("NSID", 7, include_bytes!("../sRGB-v4.icc")),
            "displayP3" => ("NSSpaceID", 12, include_bytes!("../DisplayP3-v4.icc")),
            "genericGamma22GrayColorSpace" => ("NSID", 9, include_bytes!("../sGrey-v4.icc")),
            _ => bail!("Unsupported AppKit color space {space}"),
        };
        let profile = reference(self.add(Value::Data(icc.to_vec())));
        let mut fields = dictionary([(key, id.into()), ("NSICC", profile)]);
        if gray {
            fields.insert("NSModel".into(), 0u64.into());
        }
        let class = self.class(&["NSColorSpace", "NSObject"]);
        fields.insert("$class".into(), reference(class));
        let space = reference(self.add(Value::Dictionary(fields)));
        Ok(reference(self.object(
            &["NSColor", "NSObject"],
            [
                ("NSColorSpace", if gray { 3u64 } else { 1u64 }.into()),
                (
                    if gray { "NSWhite" } else { "NSRGB" },
                    Value::Data(fallback.into_bytes()),
                ),
                ("NSCustomColorSpace", space),
                ("NSComponents", Value::Data(components.into_bytes())),
                ("NSLinearExposure", Value::Data(b"1".to_vec())),
            ],
        )))
    }

    pub(super) fn drag_types(&mut self, names: &[&str]) -> Value {
        let entries = names
            .iter()
            .map(|name| reference(self.add((*name).into())))
            .collect();
        reference(self.object(
            &["NSMutableSet", "NSSet", "NSObject"],
            [("NS.objects", Value::Array(entries))],
        ))
    }
}
