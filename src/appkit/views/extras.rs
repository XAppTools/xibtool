//! Additional control and container fields verified by Apple reference NIBs.
use super::*;

pub(super) fn view_attributes(node: Node<'_, '_>, extra: &[&str]) -> Result<()> {
    let mut allowed = vec![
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
    ];
    allowed.extend_from_slice(extra);
    attributes(node, &allowed)
}

impl Archive {
    pub(super) fn control_metadata(
        &mut self,
        node: Node<'_, '_>,
        fields: &mut Dictionary,
        size: u64,
        alignment: u64,
        continuous: bool,
        mask: u64,
    ) -> Result<()> {
        for (key, value) in [
            ("NSEnabled", boolean(node, "enabled", true)?.into()),
            ("NSAllowsLogicalLayoutDirection", false.into()),
            ("NSControlSize", size.into()),
            ("NSControlContinuous", continuous.into()),
            ("NSControlRefusesFirstResponder", false.into()),
            ("NSControlUsesSingleLineMode", false.into()),
            ("NSControlTextAlignment", alignment.into()),
            ("NSControlLineBreakMode", 0u64.into()),
            ("NSControlWritingDirection", (-1i64).into()),
            ("NSControlSendActionMask", mask.into()),
        ] {
            fields.insert(key.into(), value);
        }
        if let Some(tag) = node.attribute("tag") {
            fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
        }
        Ok(())
    }

    pub(super) fn default_hugging(&mut self, fields: &mut Dictionary, priority: &str) {
        if !fields.contains_key("NSHuggingPriority") {
            fields.insert("NSHuggingPriority".into(), self.string(priority));
        }
    }

    pub(super) fn split_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["vertical", "dividerStyle", "autosaveName"])?;
        let subviews = children(node, "subviews")
            .next()
            .context("Missing AppKit split view subviews")?;
        let mut holding_priorities = Vec::new();
        if let Some(priorities) = children(node, "holdingPriorities").next() {
            attributes(priorities, &[])?;
            for priority in priorities.children().filter(Node::is_element) {
                attributes(priority, &["value"])?;
                let value = numeric(priority, "value", 250.)?;
                ensure!(
                    priority.has_tag_name("real")
                        && (0. ..=1000.).contains(&value)
                        && !priority.children().any(|node| node.is_element()),
                    "Invalid AppKit split view holding priority"
                );
                holding_priorities.push(value);
            }
            ensure!(
                holding_priorities.len() == subviews.children().filter(Node::is_element).count(),
                "AppKit split view holding priority count does not match subviews"
            );
        }
        let mut fields = self.view_fields(node, parent, index, options)?;
        let style = match node.attribute("dividerStyle").unwrap_or("thick") {
            "thick" => 1u64,
            "thin" => 2,
            "paneSplitter" => 3,
            other => bail!("Unsupported AppKit split view divider style {other}"),
        };
        fields.insert(
            "NSIsVertical".into(),
            boolean(node, "vertical", false)?.into(),
        );
        fields.insert("NSDividerStyle".into(), style.into());
        if holding_priorities.iter().any(|priority| *priority != 250.) {
            let keys = (0..holding_priorities.len())
                .map(|index| reference(self.add((index as u64).into())))
                .collect();
            let values = holding_priorities
                .into_iter()
                .map(|value| reference(self.add(Value::Real(value))))
                .collect();
            let priorities = self.object(
                &["NSMutableDictionary", "NSDictionary", "NSObject"],
                [
                    ("NS.keys", Value::Array(keys)),
                    ("NS.objects", Value::Array(values)),
                ],
            );
            fields.insert("NSHoldingPriorities".into(), reference(priorities));
        }
        if let Some(name) = node.attribute("autosaveName") {
            fields.insert("NSAutosaveName".into(), self.string(name));
        }
        Ok(fields)
    }

    pub(super) fn visual_effect_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["material", "blendingMode", "state"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        // The archived values match the public NSVisualEffectView enums.
        let material = match node.attribute("material").unwrap_or("appearanceBased") {
            "appearanceBased" => 0u64,
            "light" => 1,
            "dark" => 2,
            "titlebar" => 3,
            "selection" => 4,
            "menu" => 5,
            "popover" => 6,
            "sidebar" => 7,
            "mediumLight" => 8,
            "ultraDark" => 9,
            "headerView" => 10,
            "sheet" => 11,
            "windowBackground" => 12,
            "hudWindow" => 13,
            "fullScreenUI" => 15,
            "toolTip" => 17,
            "contentBackground" => 18,
            "underWindowBackground" => 21,
            "underPageBackground" => 22,
            other => bail!("Unsupported AppKit visual effect material {other}"),
        };
        let blend = match node.attribute("blendingMode").unwrap_or("behindWindow") {
            "behindWindow" => 0u64,
            "withinWindow" => 1,
            other => bail!("Unsupported AppKit visual effect blending mode {other}"),
        };
        let state = match node
            .attribute("state")
            .unwrap_or("followsWindowActiveState")
        {
            "followsWindowActiveState" => 0u64,
            "active" => 1,
            "inactive" => 2,
            other => bail!("Unsupported AppKit visual effect state {other}"),
        };
        for (key, value) in [
            ("NSVisualEffectViewBlendingMode", blend.into()),
            ("NSVisualEffectViewState", state.into()),
            ("NSVisualEffectViewMaskImage", reference(0)),
            ("NSVisualEffectViewMaterial", material.into()),
            ("IBVisualEffectViewExternalMaterial", material.into()),
            ("IBVisualEffectViewAppearanceType", 0u64.into()),
        ] {
            fields.insert(key.into(), value);
        }
        Ok(fields)
    }

    pub(super) fn switch_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["enabled", "tag", "state", "controlSize"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        self.control_metadata(node, &mut fields, Self::control_size(node)?, 4, false, 4)?;
        self.default_hugging(&mut fields, "{250, 250}");
        let state = match node.attribute("state").unwrap_or("off") {
            "off" => 0u64,
            "on" => 1,
            other => bail!("Unsupported AppKit switch state {other}"),
        };
        fields.insert(
            "NSControlContents".into(),
            reference(self.add(state.into())),
        );
        fields.insert("NSUserInterfaceLayoutDirection".into(), 0u64.into());
        Ok(fields)
    }

    pub(super) fn numeric_control(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
        cell_kind: &str,
    ) -> Result<Dictionary> {
        view_attributes(node, &["enabled", "tag"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let cell = child(node, cell_kind, "cell").context("Missing AppKit numeric control cell")?;
        self.populate(cell, index, options)?;
        fields.insert(
            "NSCell".into(),
            reference(self.ids[cell.attribute("id").unwrap()]),
        );
        let mask = if cell_kind == "sliderCell" { 70 } else { 65538 };
        self.control_metadata(node, &mut fields, Self::control_size(cell)?, 0, true, mask)?;
        if cell_kind == "sliderCell" {
            fields.insert("NSSubviews".into(), self.array(&[], true));
            self.default_hugging(&mut fields, "{250, 250}");
        } else {
            self.default_hugging(&mut fields, "{250, 250}");
            for key in [
                "NSStepperMinValue",
                "NSStepperMaxValue",
                "NSStepperIncrement",
            ] {
                fields.insert(key.into(), Value::Real(0.));
            }
            fields.insert("NSStepperWraps".into(), false.into());
            fields.insert("NSStepperAutorepeat".into(), false.into());
        }
        Ok(fields)
    }

    pub(super) fn slider_cell(&mut self, node: Node<'_, '_>, parent: usize) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "continuous",
                "state",
                "alignment",
                "minValue",
                "maxValue",
                "doubleValue",
                "tickMarkPosition",
                "sliderType",
                "controlSize",
                "enabled",
            ],
        )?;
        ensure!(
            boolean(node, "continuous", true)?
                && node
                    .attribute("alignment")
                    .is_none_or(|value| value == "left")
                && node
                    .attribute("tickMarkPosition")
                    .is_none_or(|value| value == "below")
                && node
                    .attribute("sliderType")
                    .is_none_or(|value| value == "linear"),
            "Unsupported AppKit slider style or action behavior"
        );
        let (min, max, value) = numeric_range(node)?;
        let flags = match node.attribute("state").unwrap_or("on") {
            "on" => 0x8004_0100u32,
            "off" => 0x0004_0100,
            other => bail!("Unsupported AppKit slider state {other}"),
        } | if boolean(
            node,
            "enabled",
            boolean(node.parent().unwrap(), "enabled", true)?,
        )? {
            0
        } else {
            1 << 29
        };
        Ok(dictionary([
            ("NSCellFlags", (flags as i32 as i64).into()),
            ("NSCellFlags2", (Self::control_size(node)? << 17).into()),
            ("NSControlView", reference(parent)),
            ("NSMaxValue", Value::Real(max)),
            ("NSMinValue", Value::Real(min)),
            ("NSValue", Value::Real(value)),
            ("NSAltIncValue", Value::Real(0.)),
            ("NSNumberOfTickMarks", 0u64.into()),
            ("NSTickMarkPosition", 0u64.into()),
            ("NSAllowsTickMarkValuesOnly", false.into()),
            ("NSVertical", false.into()),
        ]))
    }

    pub(super) fn stepper_cell(&mut self, node: Node<'_, '_>, parent: usize) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "continuous",
                "alignment",
                "minValue",
                "maxValue",
                "doubleValue",
                "increment",
                "autorepeat",
                "controlSize",
                "enabled",
            ],
        )?;
        ensure!(
            boolean(node, "continuous", true)?
                && node
                    .attribute("alignment")
                    .is_none_or(|value| value == "left"),
            "Unsupported AppKit stepper action behavior"
        );
        let (min, max, value) = numeric_range(node)?;
        let increment = numeric(node, "increment", 1.)?;
        ensure!(increment > 0., "Invalid AppKit stepper increment");
        let flags = 0x000c_0020u32
            | if boolean(
                node,
                "enabled",
                boolean(node.parent().unwrap(), "enabled", true)?,
            )? {
                0
            } else {
                1 << 29
            };
        Ok(dictionary([
            ("NSCellFlags", flags.into()),
            ("NSCellFlags2", (Self::control_size(node)? << 17).into()),
            ("NSControlView", reference(parent)),
            ("NSValue", Value::Real(value)),
            ("NSMinValue", Value::Real(min)),
            ("NSMaxValue", Value::Real(max)),
            ("NSIncrement", Value::Real(increment)),
            ("NSAutorepeat", boolean(node, "autorepeat", true)?.into()),
        ]))
    }

    pub(super) fn special_text_field(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
        cell_kind: &str,
    ) -> Result<Dictionary> {
        let mut fields = self.control(node, parent, index, options, cell_kind)?;
        let cell = child(node, cell_kind, "cell").unwrap();
        ensure!(
            cell.attribute("alignment")
                .is_none_or(|value| value == "natural")
                && cell
                    .attribute("lineBreakMode")
                    .is_none_or(|value| value == "wordWrapping"),
            "Unsupported AppKit search or secure text field alignment or line break mode"
        );
        self.control_metadata(node, &mut fields, Self::control_size(cell)?, 4, false, 4)?;
        self.default_hugging(&mut fields, "{250, 250}");
        fields.insert(
            "NSAllowsWritingTools".into(),
            (cell_kind == "comboBoxCell").into(),
        );
        fields.insert(
            "NSTextFieldAllowsWritingToolsAffordance".into(),
            false.into(),
        );
        fields.insert(
            "NS.resolvesNaturalAlignmentWithBaseWritingDirection".into(),
            false.into(),
        );
        Ok(fields)
    }

    pub(super) fn secure_text_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields = self.text_cell(node, parent, options)?;
        let flags = fields["NSCellFlags"].as_signed_integer().unwrap();
        if boolean(node, "editable", false)? {
            fields.insert("NSCellFlags".into(), (flags | 1).into());
        }
        let locale = self.add("NSAllRomanInputSourcesLocaleIdentifier".into());
        fields.insert("NSAllowedInputLocales".into(), self.array(&[locale], false));
        Ok(fields)
    }

    pub(super) fn search_text_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        let mut fields = self.text_cell(node, parent, options)?;
        let flags = fields["NSCellFlags"].as_signed_integer().unwrap();
        if boolean(node, "editable", false)? {
            fields.insert("NSCellFlags".into(), (flags | 1).into());
        }
        let search = self.internal_search_button(parent, index, false);
        let cancel = self.internal_search_button(parent, index, true);
        fields.insert("NSSearchButtonCell".into(), reference(search));
        fields.insert("NSCancelButtonCell".into(), reference(cancel));
        fields.insert("NSMaximumRecents".into(), 255u64.into());
        fields.insert("NSSearchFieldFlags".into(), Value::Data(vec![6, 0, 0, 0]));
        fields.insert("NSAutomaticTextCompletionStored".into(), true.into());
        Ok(fields)
    }

    fn internal_search_button(&mut self, parent: usize, target: usize, cancel: bool) -> usize {
        let action = self.string(if cancel {
            "_searchFieldCancel:"
        } else {
            "_searchFieldSearch:"
        });
        let key = self.string("");
        let flags = if cancel { i32::MIN as i64 } else { 0 };
        let mut fields = vec![
            ("NSCellFlags", flags.into()),
            ("NSCellFlags2", 0u64.into()),
            ("NSControlView", reference(parent)),
            ("NSTarget", reference(target)),
            ("NSAction", action),
            ("NSButtonFlags", 0x0840_4000u64.into()),
            ("NSButtonFlags2", 0u64.into()),
            ("NSBezelStyle", 0u64.into()),
            ("NSKeyEquivalent", key),
            ("NSPeriodicDelay", 400u64.into()),
            ("NSPeriodicInterval", 75u64.into()),
            ("NSAuxButtonType", 5u64.into()),
        ];
        if cancel {
            let description = self.string("AXDescription");
            let value_type = self.string("NSAccessibilityEncodedAttributesValueType");
            let label = self.string("cancel");
            let one = reference(self.add(1u64.into()));
            let entry = self.object(
                &["NSMutableDictionary", "NSDictionary", "NSObject"],
                [
                    ("NS.keys", Value::Array(vec![description, value_type])),
                    ("NS.objects", Value::Array(vec![label, one])),
                ],
            );
            let overrides = self.array(&[entry], true);
            fields.push(("NSAccessibilityOverriddenAttributes", overrides));
        } else {
            fields.push(("NSContents", self.string("search")));
        }
        self.object(
            &["NSButtonCell", "NSActionCell", "NSCell", "NSObject"],
            fields,
        )
    }

    pub(super) fn box_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["title", "boxType", "borderType", "titlePosition"])?;
        ensure!(
            node.attribute("boxType")
                .is_none_or(|value| value == "primary")
                && node
                    .attribute("borderType")
                    .is_none_or(|value| value == "line")
                && node
                    .attribute("titlePosition")
                    .is_none_or(|value| value == "atTop"),
            "Unsupported AppKit NSBox type, border, or title position"
        );
        let mut fields = self.view_fields(node, parent, index, options)?;
        let content =
            child(node, "view", "contentView").context("Missing AppKit box content view")?;
        self.populate(content, index, options)?;
        let content_id = self.ids[content.attribute("id").unwrap()];
        // AppKit primary boxes with zero content margins and the standard
        // small title cell reserve twelve points for the top title.
        let frame = rect(child(node, "rect", "frame").context("Missing AppKit box frame")?)?;
        self.update_view_frame(content_id, [0., 0., frame[2], (frame[3] - 12.).max(0.)]);
        fields.insert("NSContentView".into(), reference(content_id));
        fields.insert("NSSubviews".into(), self.array(&[content_id], true));
        let title = self.title(node, options);
        let font = self.font(node, 1, false)?;
        let background = self.named_color(node, "backgroundColor", "textBackgroundColor")?;
        let text = self.named_color(node, "textColor", "labelColor")?;
        let title_cell = self.object(
            &["NSTextFieldCell", "NSActionCell", "NSCell", "NSObject"],
            [
                ("NSCellFlags", 0x0400_0000u64.into()),
                ("NSCellFlags2", 0x0800_0000u64.into()),
                ("NSContents", title),
                ("NSSupport", font),
                ("NSControlView", reference(0)),
                ("NSBackgroundColor", background),
                ("NSTextColor", text),
            ],
        );
        fields.insert("NSTitleCell".into(), reference(title_cell));
        fields.insert("NSOffsets".into(), self.string("{0, 0}"));
        fields.insert("NSBorderType".into(), 1u64.into());
        fields.insert("NSBoxType".into(), 0u64.into());
        fields.insert("NSTitlePosition".into(), 2u64.into());
        fields.insert("NSTransparent".into(), false.into());
        fields.insert("IBNSBoxIsUsingDocumentContentView".into(), true.into());
        Ok(fields)
    }

    pub(super) fn image_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["enabled", "tag", "editable"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let cell = child(node, "imageCell", "cell").context("Missing AppKit image cell")?;
        self.populate(cell, index, options)?;
        fields.insert(
            "NSCell".into(),
            reference(self.ids[cell.attribute("id").unwrap()]),
        );
        self.control_metadata(node, &mut fields, 0, 4, false, 4)?;
        fields.insert("NSSubviews".into(), self.array(&[], true));
        let editable = boolean(node, "editable", true)?;
        fields.insert("NSEditable".into(), editable.into());
        if editable {
            let entries = [
                "Apple PDF pasteboard type",
                "Apple PICT pasteboard type",
                "Apple PNG pasteboard type",
                "NSFilenamesPboardType",
                "NeXT TIFF v4.0 pasteboard type",
                "com.apple.NSFilePromiseItemMetaData",
                "com.apple.pasteboard.promised-file-content-type",
                "dyn.ah62d4rv4gu8yc6durvwwa3xmrvw1gkdusm1044pxqyuha2pxsvw0e55bsmwca7d3sbwu",
            ]
            .into_iter()
            .map(|name| reference(self.add(name.into())))
            .collect();
            let types = self.object(
                &["NSMutableSet", "NSSet", "NSObject"],
                [("NS.objects", Value::Array(entries))],
            );
            fields.insert("NSDragTypes".into(), reference(types));
        }
        fields.insert("NSImageViewPlaceholderPrecedence".into(), 0u64.into());
        fields.insert("IBNSShadowedSymbolConfiguration".into(), reference(0));
        Ok(fields)
    }

    pub(super) fn image_cell(&mut self, node: Node<'_, '_>, parent: usize) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "imageScaling",
                "imageAlignment",
                "alignment",
                "refusesFirstResponder",
                "imageFrameStyle",
                "animates",
                "image",
            ],
        )?;
        let scale = match node
            .attribute("imageScaling")
            .unwrap_or("proportionallyDown")
        {
            "proportionallyDown" => 0u64,
            "axesIndependently" => 1,
            "none" => 2,
            "proportionallyUpOrDown" => 3,
            other => bail!("Unsupported AppKit image cell scaling {other}"),
        };
        let alignment = match node.attribute("imageAlignment").unwrap_or("center") {
            "center" => 0u64,
            "top" => 1,
            "topLeft" => 2,
            "topRight" => 3,
            "left" => 4,
            "bottom" => 5,
            "bottomLeft" => 6,
            "bottomRight" => 7,
            "right" => 8,
            other => bail!("Unsupported AppKit image cell alignment {other}"),
        };
        let style = match node.attribute("imageFrameStyle").unwrap_or("none") {
            "none" => 0u64,
            "photo" => 1,
            "grayBezel" => 2,
            "groove" => 3,
            "button" => 4,
            other => bail!("Unsupported AppKit image cell frame style {other}"),
        };
        let mut fields = dictionary([
            ("NSCellFlags", 0u64.into()),
            (
                "NSCellFlags2",
                ((cell_alignment(node)? << 26)
                    | (u64::from(boolean(node, "refusesFirstResponder", false)?) << 25))
                    .into(),
            ),
            ("NSControlView", reference(parent)),
            ("NSAlign", alignment.into()),
            ("NSScale", scale.into()),
            ("NSStyle", style.into()),
            ("NSAnimates", boolean(node, "animates", false)?.into()),
            ("NSImageAnimation", (-1i64).into()),
        ]);
        if let Some(name) = node.attribute("image") {
            fields.insert("NSContents".into(), self.image_resource(node, name)?);
        }
        Ok(fields)
    }
}

fn numeric_range(node: Node<'_, '_>) -> Result<(f64, f64, f64)> {
    let min = numeric(node, "minValue", 0.)?;
    let max = numeric(node, "maxValue", 100.)?;
    let value = numeric(node, "doubleValue", min)?;
    ensure!(
        min <= max && (min..=max).contains(&value),
        "Invalid AppKit control range"
    );
    Ok((min, max, value))
}
