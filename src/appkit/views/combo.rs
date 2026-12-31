//! NSComboBox has an internal, self-contained NSComboTableView graph.
use super::*;

impl Archive {
    pub(super) fn combo_box_cell(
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
        let count = node
            .attribute("numberOfVisibleItems")
            .unwrap_or("5")
            .parse::<u64>()?;
        ensure!(
            (1..=i32::MAX as u64).contains(&count),
            "Invalid AppKit combo visible item count"
        );
        fields.insert("NSVisibleItemCount".into(), count.into());
        fields.insert(
            "NSHasVerticalScroller".into(),
            boolean(node, "hasVerticalScroller", true)?.into(),
        );
        fields.insert(
            "NSCompletes".into(),
            boolean(node, "completes", true)?.into(),
        );
        let mut entries = Vec::new();
        if let Some(group) = children(node, "objectValues").next() {
            attributes(group, &[])?;
            for (position, item) in group.children().filter(Node::is_element).enumerate() {
                attributes(item, &[])?;
                ensure!(
                    item.has_tag_name("string") && !item.children().any(|child| child.is_element()),
                    "Only string AppKit combo box items are supported"
                );
                let value = self.localizable(
                    node,
                    &format!("ibShadowedObjectValues[{position}]"),
                    item.text().unwrap_or(""),
                    options,
                );
                entries.push(value.as_uid().unwrap().get() as usize);
            }
        }
        fields.insert("NSPopUpListData".into(), self.array(&entries, true));
        let table = self.combo_table(node, index)?;
        fields.insert("NSTableView".into(), reference(table));
        fields.insert("NSAutomaticTextCompletionStored".into(), true.into());
        Ok(fields)
    }

    fn combo_table(&mut self, node: Node<'_, '_>, cell: usize) -> Result<usize> {
        let table = self.add(Value::Dictionary(Dictionary::new()));
        let column = self.add(Value::Dictionary(Dictionary::new()));
        let frame = self.string("{38, 10}");
        let action = self.string("tableViewAction:");
        let empty = self.string("");
        let transparent = reference(self.object(
            &["NSColor", "NSObject"],
            [
                ("NSColorSpace", 3u64.into()),
                ("NSWhite", Value::Data(b"0 0\0".to_vec())),
            ],
        ));
        let grid = self.named_color(node, "gridColor", "gridColor")?;
        let catalog = self.string("System");
        let separator = self.string("separatorColor");
        let grid = reference(self.object(
            &["NSColor", "NSObject"],
            [
                ("NSColorSpace", 6u64.into()),
                ("NSCatalogName", catalog),
                ("NSColorName", separator),
                ("NSColor", grid),
            ],
        ));
        let header_color = self.named_color(node, "headerColor", "headerTextColor")?;
        let font = self.table_header_font();
        let header = self.object(
            &[
                "NSTableHeaderCell",
                "NSTextFieldCell",
                "NSActionCell",
                "NSCell",
                "NSObject",
            ],
            [
                ("NSCellFlags", 0x0400_0040u64.into()),
                ("NSCellFlags2", 0x1000_0800u64.into()),
                ("NSContents", empty),
                ("NSSupport", font),
                ("NSBackgroundColor", transparent.clone()),
                ("NSTextColor", header_color),
            ],
        );
        let data_background = self.named_color(node, "dataBackground", "controlBackgroundColor")?;
        let data_text = self.named_color(node, "dataText", "controlTextColor")?;
        let font = self.font(node, 0, false)?;
        let contents = self.string("Field");
        let data = self.object(
            &["NSTextFieldCell", "NSActionCell", "NSCell", "NSObject"],
            [
                ("NSCellFlags", 0x1420_0040u64.into()),
                ("NSCellFlags2", 0x1000_0800u64.into()),
                ("NSContents", contents),
                ("NSSupport", font),
                ("NSControlView", reference(table)),
                ("NSBackgroundColor", data_background),
                ("NSTextColor", data_text),
            ],
        );
        let identifier = self.string("0");
        let column_class = reference(self.class(&["NSTableColumn", "NSObject"]));
        self.objects[column] = Value::Dictionary(dictionary([
            ("$class", column_class),
            ("NSIdentifier", identifier),
            ("NSWidth", Value::Real(10.)),
            ("NSMinWidth", Value::Real(10.)),
            ("NSMaxWidth", Value::Real(f32::MAX as f64)),
            ("NSHeaderCell", reference(header)),
            ("NSDataCell", reference(data)),
            ("NSResizingMask", 3u64.into()),
            ("NSIsResizeable", true.into()),
            ("NSTableView", reference(table)),
        ]));
        let columns = self.array(&[column], true);
        let class = reference(self.class(&[
            "NSComboTableView",
            "NSTableView",
            "NSControl",
            "NSView",
            "NSResponder",
            "NSObject",
        ]));
        self.objects[table] = Value::Dictionary(dictionary([
            ("$class", class),
            ("NSNextResponder", reference(0)),
            ("NSNibTouchBar", reference(0)),
            ("NSvFlags", 274u64.into()),
            ("NSFrameSize", frame),
            ("NSSuperview", reference(0)),
            ("NSWindow", reference(0)),
            ("NSViewWantsBestResolutionOpenGLSurface", true.into()),
            ("IBNSSafeAreaLayoutGuide", reference(0)),
            ("IBNSLayoutMarginsGuide", reference(0)),
            ("IBNSClipsToBounds", 0u64.into()),
            ("NSEnabled", true.into()),
            ("NSAllowsLogicalLayoutDirection", false.into()),
            ("NSControlAllowsExpansionToolTips", true.into()),
            ("NSControlAction", action.clone()),
            ("NSControlTarget", reference(cell)),
            ("NSControlSize", 0u64.into()),
            ("NSControlContinuous", false.into()),
            ("NSControlRefusesFirstResponder", false.into()),
            ("NSControlUsesSingleLineMode", false.into()),
            ("NSControlTextAlignment", 0u64.into()),
            ("NSControlLineBreakMode", 0u64.into()),
            ("NSControlWritingDirection", 0u64.into()),
            ("NSControlSendActionMask", 0u64.into()),
            ("NSTableColumns", columns),
            ("NSIntercellSpacingWidth", Value::Real(17.)),
            ("NSIntercellSpacingHeight", Value::Real(0.)),
            ("NSBackgroundColor", transparent),
            ("NSGridColor", grid),
            ("NSRowHeight", Value::Real(18.)),
            ("NSAction", action),
            ("NSTvFlags", (-765427712i64).into()),
            ("NSDelegate", reference(cell)),
            ("NSDataSource", reference(cell)),
            ("NSTarget", reference(cell)),
            ("NSColumnAutoresizingStyle", 1u64.into()),
            ("NSDraggingSourceMaskForLocal", (-1i64).into()),
            ("NSDraggingSourceMaskForNonLocal", 0u64.into()),
            ("NSAllowsTypeSelect", true.into()),
            ("NSTableViewDraggingDestinationStyle", 0u64.into()),
            ("NSTableViewGroupRowStyle", 1u64.into()),
        ]));
        Ok(table)
    }

    pub(super) fn table_header_font(&mut self) -> Value {
        let size_category = self.string("NSCTFontSizeCategoryAttribute");
        let usage = self.string("NSCTFontUIUsageAttribute");
        let font_size = self.string("NSFontSizeAttribute");
        let category = reference(self.add(3u64.into()));
        let subhead = self.string("UICTFontTextStyleSubhead");
        let size = reference(self.add(Value::Real(11.)));
        let attrs = reference(self.object(
            &["NSDictionary", "NSObject"],
            [
                (
                    "NS.keys",
                    Value::Array(vec![size_category, usage, font_size]),
                ),
                ("NS.objects", Value::Array(vec![category, subhead, size])),
            ],
        ));
        let descriptor = reference(self.object(
            &["NSFontDescriptor", "NSObject"],
            [
                ("NSFontDescriptorAttributes", attrs),
                ("NSFontDescriptorOptions", 0x8000_8404u64.into()),
            ],
        ));
        let name = self.string(".AppleSystemUIFont");
        reference(self.object(
            &["NSFont", "NSObject"],
            [
                ("NSName", name),
                ("NSSize", Value::Real(11.)),
                ("NSfFlags", 16u64.into()),
                ("NSTextStyleDescriptor", descriptor),
                ("NSHasWidth", false.into()),
            ],
        ))
    }
}
