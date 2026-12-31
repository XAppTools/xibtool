//! AppKit controls and controllers with fields verified against the Xcode
//! 26.6 Apple reference captures in the private validation repository.
use super::*;

impl Archive {
    pub(super) fn view_controller(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(node, &["key"])?;
        let view = child(node, "view", "view")
            .or_else(|| child(node, "customView", "view"))
            .context("Missing AppKit view controller view")?;
        self.populate(view, index, options)?;
        Ok(dictionary([
            ("NSView", reference(self.ids[view.attribute("id").unwrap()])),
            ("showSeguePresentationStyle", 0u64.into()),
        ]))
    }

    pub(super) fn progress_indicator(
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
                "hidden",
                "autoresizesSubviews",
                "translatesAutoresizingMaskIntoConstraints",
                "fixedFrame",
                "wantsLayer",
                "horizontalHuggingPriority",
                "verticalHuggingPriority",
                "horizontalCompressionResistancePriority",
                "verticalCompressionResistancePriority",
                "minValue",
                "maxValue",
                "doubleValue",
                "bezeled",
                "indeterminate",
                "controlSize",
                "style",
                "displayedWhenStopped",
            ],
        )?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        // Apple's spinner and determinate bar encode a common 0x4004,
        // bezeled/indeterminate bits 0/1 and inverse visibility bit 13.
        let mut flags = 0x4004u32;
        if boolean(node, "bezeled", true)? {
            flags |= 1;
        }
        if boolean(node, "indeterminate", false)? {
            flags |= 2;
        }
        if !boolean(node, "displayedWhenStopped", true)? {
            flags |= 0x2000;
        }
        if Self::control_size(node)? == 1 {
            flags |= 0x100;
        }
        match node.attribute("style").unwrap_or("bar") {
            "bar" => (),
            "spinning" => flags |= 0x1000,
            other => bail!("Unsupported AppKit progress indicator style {other}"),
        }
        let min = numeric(node, "minValue", 0.)?;
        let max = numeric(node, "maxValue", 100.)?;
        let value = numeric(node, "doubleValue", min)?;
        ensure!(
            min <= max && (min..=max).contains(&value),
            "Invalid AppKit progress indicator range"
        );
        fields.insert("NSpiFlags".into(), flags.into());
        if min != 0. {
            fields.insert("NSMinValue".into(), Value::Real(min));
        }
        fields.insert("NSMaxValue".into(), Value::Real(max));
        if node.attribute("doubleValue").is_some() {
            fields.insert("NSProgressIndicatorDoubleValue".into(), Value::Real(value));
        }
        fields.insert(
            "NSViewIsLayerTreeHost".into(),
            boolean(node, "wantsLayer", true)?.into(),
        );
        if !fields.contains_key("NSHuggingPriority") {
            fields.insert("NSHuggingPriority".into(), self.string("{250, 250}"));
        }
        Ok(fields)
    }
    pub(super) fn choice_button_view_fields(&mut self, fields: &mut Dictionary) {
        for (key, value) in [
            ("NSControlSize", 0u64.into()),
            ("NSControlContinuous", false.into()),
            ("NSControlRefusesFirstResponder", false.into()),
            ("NSControlUsesSingleLineMode", false.into()),
            ("NSControlTextAlignment", 0u64.into()),
            ("NSControlLineBreakMode", 0u64.into()),
            ("NSControlWritingDirection", (-1i64).into()),
            ("NSControlSendActionMask", 4u64.into()),
            ("IBNSShadowedSymbolConfiguration", reference(0)),
        ] {
            fields.insert(key.into(), value);
        }
    }

    pub(super) fn choice_button_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "type",
                "title",
                "bezelStyle",
                "imagePosition",
                "alignment",
                "state",
                "inset",
                "controlSize",
                "tag",
                "keyEquivalent",
                "enabled",
            ],
        )?;
        ensure!(
            node.attribute("bezelStyle")
                .is_none_or(|v| v == "regularSquare")
                && node.attribute("imagePosition").is_none_or(|v| v == "left")
                && node.attribute("alignment").is_none_or(|v| v == "left")
                && node.attribute("inset").is_none_or(|v| v == "2")
                && Self::control_size(node)? == 0,
            "Unsupported AppKit checkbox or radio button style"
        );
        if let Some(behavior) = child(node, "behavior", "behavior") {
            attributes(
                behavior,
                &[
                    "key",
                    "changeContents",
                    "doesNotDimImage",
                    "lightByContents",
                ],
            )?;
            ensure!(
                boolean(behavior, "changeContents", true)?
                    && boolean(behavior, "doesNotDimImage", true)?
                    && boolean(behavior, "lightByContents", true)?
                    && !behavior.children().any(|n| n.is_element()),
                "Unsupported AppKit checkbox or radio button behavior"
            );
        }
        let mut cell_flags = 0x0400_0000u32;
        match node.attribute("state").unwrap_or("off") {
            "off" => (),
            "on" => cell_flags |= 1 << 31,
            other => bail!("Unsupported AppKit checkbox or radio state {other}"),
        }
        if !boolean(
            node,
            "enabled",
            boolean(node.parent().unwrap(), "enabled", true)?,
        )? {
            cell_flags |= 1 << 29;
        }
        let (button_type, image) = match node.attribute("type") {
            Some("check") => (3u64, "NSSwitch"),
            Some("radio") => (4u64, "NSRadioButton"),
            _ => unreachable!(),
        };
        let name = self.string(image);
        let image = reference(self.object(
            &["NSButtonImageSource", "NSObject"],
            [("NSImageName", name)],
        ));
        let font = self.font(node, 0, false)?;
        let title = keyed_string(node, "title")?;
        let contents = self.localizable(node, "title", &title, options);
        let key = self.string(&keyed_string(node, "keyEquivalent")?);
        let empty = self.string("");
        // Apple emits the same regular-square style and flags for both
        // controls. NSAuxButtonType and the image source distinguish them.
        let mut fields = dictionary([
            ("NSContents", contents),
            ("NSControlView", reference(parent)),
            ("NSSupport", font),
            ("NSAlternateImage", image),
            ("NSAlternateContents", empty),
            ("NSKeyEquivalent", key),
            ("NSCellFlags", (cell_flags as i32 as i64).into()),
            ("NSCellFlags2", 0u64.into()),
            ("NSButtonFlags", 0x4838_5100u64.into()),
            ("NSButtonFlags2", 2u64.into()),
            ("NSBezelStyle", 2u64.into()),
            ("NSPeriodicDelay", 400u64.into()),
            ("NSPeriodicInterval", 75u64.into()),
            ("NSAuxButtonType", button_type.into()),
        ]);
        if let Some(tag) = node.attribute("tag") {
            fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
        }
        Ok(fields)
    }
    pub(super) fn toggle_button_cell(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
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
                "state",
                "inset",
                "controlSize",
                "tag",
                "keyEquivalent",
                "enabled",
            ],
        )?;
        ensure!(
            node.attribute("bezelStyle")
                .is_none_or(|value| value == "regularSquare")
                && node
                    .attribute("borderStyle")
                    .is_none_or(|value| value == "border")
                && node
                    .attribute("alignment")
                    .is_none_or(|value| value == "center")
                && node.attribute("inset").is_none_or(|value| value == "2")
                && Self::control_size(node)? == 0,
            "Unsupported AppKit toggle button style"
        );
        if let Some(behavior) = child(node, "behavior", "behavior") {
            attributes(
                behavior,
                &["key", "pushIn", "changeContents", "lightByBackground"],
            )?;
            ensure!(
                boolean(behavior, "pushIn", true)?
                    && boolean(behavior, "changeContents", true)?
                    && boolean(behavior, "lightByBackground", true)?
                    && !behavior.children().any(|child| child.is_element()),
                "Unsupported AppKit toggle button behavior"
            );
        }
        let mut flags = 0x0400_0000u32;
        match node.attribute("state").unwrap_or("off") {
            "off" => (),
            "on" => flags |= 1 << 31,
            other => bail!("Unsupported AppKit toggle state {other}"),
        }
        if !boolean(
            node,
            "enabled",
            boolean(node.parent().unwrap(), "enabled", true)?,
        )? {
            flags |= 1 << 29;
        }
        let font = self.font(node, 0, false)?;
        let title = keyed_string(node, "title")?;
        let title = self.localizable(node, "title", &title, options);
        let key = self.string(&keyed_string(node, "keyEquivalent")?);
        let empty = self.string("");
        let mut fields = dictionary([
            ("NSCellFlags", (flags as i32 as i64).into()),
            ("NSCellFlags2", 0x0800_0000u64.into()),
            ("NSContents", title),
            ("NSSupport", font),
            ("NSControlView", reference(parent)),
            ("NSButtonFlags", (0xc480_4000u32 as i32 as i64).into()),
            ("NSButtonFlags2", 2u64.into()),
            ("NSBezelStyle", 2u64.into()),
            ("NSAlternateContents", empty),
            ("NSKeyEquivalent", key),
            ("NSPeriodicDelay", 400u64.into()),
            ("NSPeriodicInterval", 75u64.into()),
            ("NSAuxButtonType", 0u64.into()),
        ]);
        if let Some(tag) = node.attribute("tag") {
            fields.insert("NSTag".into(), tag.parse::<i64>()?.into());
        }
        Ok(fields)
    }
}
