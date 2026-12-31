//! AppKit table and outline view graphs, including reusable cell NIBs.
use super::{extras::view_attributes, *};

impl Archive {
    pub(super) fn table_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &[
                "enabled",
                "tag",
                "allowsExpansionToolTips",
                "columnAutoresizingStyle",
                "rowHeight",
                "outlineTableColumn",
                "viewBased",
            ],
        )?;
        ensure!(
            node.attribute("columnAutoresizingStyle")
                .is_none_or(|value| value == "lastColumnOnly"),
            "Unsupported AppKit table column autoresizing style"
        );
        let mut fields = self.view_fields(node, parent, index, options)?;
        let columns = children(node, "tableColumns")
            .next()
            .context("Missing AppKit table columns")?;
        let mut ids = Vec::new();
        for column in columns.children().filter(Node::is_element) {
            self.populate(column, index, options)?;
            ids.push(self.ids[column.attribute("id").unwrap()]);
        }
        ensure!(!ids.is_empty(), "Empty AppKit table columns");
        let (width, height) = if let Some(spacing) = child(node, "size", "intercellSpacing") {
            attributes(spacing, &["key", "width", "height"])?;
            ensure!(
                !spacing.children().any(|child| child.is_element()),
                "Unexpected nested AppKit table spacing"
            );
            (
                numeric(spacing, "width", 3.)?,
                numeric(spacing, "height", 2.)?,
            )
        } else {
            (3., 2.)
        };
        let row_height = numeric(node, "rowHeight", 20.)?;
        ensure!(
            width >= 0. && height >= 0. && row_height > 0.,
            "Invalid AppKit table dimensions"
        );
        let has_prototypes = columns
            .children()
            .filter(Node::is_element)
            .any(|column| children(column, "prototypeCellViews").next().is_some());
        if node.attribute("viewBased").is_some() {
            ensure!(
                boolean(node, "viewBased", false)? == has_prototypes,
                "AppKit view-based table requires reusable prototypes"
            );
        }
        if has_prototypes {
            let frame = rect(child(node, "rect", "frame").context("Missing AppKit table frame")?)?;
            let mut keys = Vec::new();
            let mut values = Vec::new();
            let mut seen = BTreeSet::new();
            let mut column_offset = 0.;
            let first_margin = 10. + (width / 2.).floor();
            let last_margin = 10. + (width / 2.).ceil();
            let mut max_first_height: f64 = 0.;
            for (position, column) in columns.children().filter(Node::is_element).enumerate() {
                let column_id = self.ids[column.attribute("id").unwrap()];
                let column_width = self.objects[column_id].as_dictionary().unwrap()["NSWidth"]
                    .as_real()
                    .unwrap();
                // Apple retains the column widths and adds sixteen points
                // at the two outer edges of a multicolumn table's design layout.
                // The prototype cells are inset by the margins and intercell spacing.
                let leading = if position == 0 { first_margin } else { 0. };
                let trailing = if position + 1 == ids.len() {
                    last_margin
                } else {
                    0.
                };
                let slot_width = if ids.len() == 1 {
                    frame[2] + last_margin
                } else {
                    column_width
                        + if position == 0 { 16. } else { 0. }
                        + if position + 1 == ids.len() { 16. } else { 0. }
                };
                let prototype_width = slot_width - leading - trailing;
                let x = column_offset + leading;
                column_offset += slot_width + width;
                let Some(group) = children(column, "prototypeCellViews").next() else {
                    continue;
                };
                let mut y = (height / 2.).floor();
                let mut first_row = true;
                for prototype in group.children().filter(Node::is_element) {
                    let identifier = prototype
                        .attribute("identifier")
                        .filter(|value| !value.is_empty())
                        .context("Missing AppKit table prototype identifier")?;
                    ensure!(
                        seen.insert(identifier),
                        "Duplicate AppKit table prototype identifier {identifier}"
                    );
                    let mut prototype_frame = rect(
                        child(prototype, "rect", "frame")
                            .context("Missing AppKit prototype frame")?,
                    )?;
                    ensure!(
                        prototype_width >= 0. && prototype_frame[3] >= 0.,
                        "Invalid AppKit table prototype geometry"
                    );
                    prototype_frame[0] = x;
                    prototype_frame[1] = y;
                    prototype_frame[2] = prototype_width;
                    if first_row {
                        max_first_height = max_first_height.max(prototype_frame[3]);
                        first_row = false;
                    }
                    y += prototype_frame[3] + height;
                    self.populate(prototype, column_id, options)?;
                    let prototype_id = self.ids[prototype.attribute("id").unwrap()];
                    self.update_view_frame(prototype_id, prototype_frame);
                    let bytes = self.reusable_table_nib(prototype, prototype_frame, options)?;
                    let data = reference(self.add(Value::Data(bytes)));
                    let nib = self.object(
                        &["NSNib", "NSObject"],
                        [
                            ("NSNibFileData", data),
                            ("NSNibFileIsKeyed", true.into()),
                            ("NSNibFileUseParentBundle", true.into()),
                            ("NSNibFileImages", reference(0)),
                            ("NSNibFileSounds", reference(0)),
                        ],
                    );
                    keys.push(self.string(identifier));
                    values.push(reference(nib));
                }
            }
            ensure!(!keys.is_empty(), "Empty AppKit table prototype group");
            if ids.len() > 1 {
                let mut table_frame = frame;
                table_frame[2] = column_offset - width;
                table_frame[3] = max_first_height + height;
                if node.has_tag_name("outlineView") {
                    // The captured outline template includes the disclosure
                    // row region above its prototype preview.
                    table_frame[1] -= row_height + height;
                    table_frame[3] += 11.;
                }
                self.write_view_frame(&mut fields, table_frame);
            }
            let reusable = self.object(
                &["NSMutableDictionary", "NSDictionary", "NSObject"],
                [
                    ("NS.keys", Value::Array(keys)),
                    ("NS.objects", Value::Array(values)),
                ],
            );
            fields.insert(
                "NSTableViewArchivedReusableViewsKey".into(),
                reference(reusable),
            );
        }
        if let Some(selected) = node.attribute("outlineTableColumn") {
            ensure!(
                node.has_tag_name("outlineView") && self.ids.get(selected) == ids.first(),
                "Only first-column AppKit outline disclosure is supported"
            );
        }
        let bg = self.named_color(node, "backgroundColor", "controlBackgroundColor")?;
        let grid = self.named_color(node, "gridColor", "gridColor")?;
        let corner_size = self.string("{17, 28}");
        let corner = reference(self.object(
            &["_NSCornerView", "NSView", "NSResponder", "NSObject"],
            [
                ("NSNextResponder", reference(0)),
                ("NSNibTouchBar", reference(0)),
                ("NSvFlags", 256u64.into()),
                ("NSFrameSize", corner_size),
                ("NSViewWantsBestResolutionOpenGLSurface", true.into()),
                ("IBNSSafeAreaLayoutGuide", reference(0)),
                ("IBNSLayoutMarginsGuide", reference(0)),
                ("IBNSClipsToBounds", 0u64.into()),
            ],
        ));
        self.control_metadata(node, &mut fields, 0, 0, false, 0)?;
        self.default_hugging(&mut fields, "{250, 250}");
        let columns = self.array(&ids, true);
        for (key, value) in [
            (
                "NSControlAllowsExpansionToolTips",
                boolean(node, "allowsExpansionToolTips", true)?.into(),
            ),
            ("NSControlWritingDirection", 0u64.into()),
            ("NSCornerView", corner),
            ("NSTableColumns", columns),
            ("NSIntercellSpacingWidth", Value::Real(width)),
            ("NSIntercellSpacingHeight", Value::Real(height)),
            ("NSBackgroundColor", bg),
            ("NSGridColor", grid),
            ("NSRowHeight", Value::Real(row_height)),
            ("NSTvFlags", (-616562688i64).into()),
            ("NSDelegate", reference(0)),
            ("NSDataSource", reference(0)),
            ("NSColumnAutoresizingStyle", 4u64.into()),
            ("NSDraggingSourceMaskForLocal", (-1i64).into()),
            ("NSDraggingSourceMaskForNonLocal", 0u64.into()),
            ("NSAllowsTypeSelect", true.into()),
            ("NSTableViewDraggingDestinationStyle", 0u64.into()),
            ("NSTableViewGroupRowStyle", 1u64.into()),
        ] {
            fields.insert(key.into(), value);
        }
        if node.has_tag_name("outlineView") {
            fields.insert(
                "NSOutlineViewAutoresizesOutlineColumnKey".into(),
                false.into(),
            );
            fields.insert(
                "NSOutlineViewIndentationPerLevelKey".into(),
                Value::Real(0.),
            );
            fields.insert("NSOutineViewStronglyReferencesItems".into(), true.into());
        }
        Ok(fields)
    }

    fn reusable_table_nib(
        &self,
        prototype: Node<'_, '_>,
        frame: [f64; 4],
        options: Options<'_>,
    ) -> Result<Vec<u8>> {
        let mut archive = Archive::new();
        let name = archive.string("NSObject");
        archive.root = archive.object(&["NSCustomObject", "NSObject"], [("NSClassName", name)]);
        let objects = prototype
            .ancestors()
            .find(|ancestor| ancestor.has_tag_name("objects"))
            .context("Missing AppKit table prototype objects group")?;
        for placeholder in children(objects, "customObject") {
            let id = placeholder
                .attribute("id")
                .context("Missing AppKit placeholder identifier")?;
            match placeholder.attribute("userLabel") {
                Some("File's Owner") => {
                    archive.ids.insert(id.into(), archive.root);
                }
                Some("First Responder") => {
                    archive.ids.insert(id.into(), 0);
                }
                Some("Application") => {
                    let name = archive.string("NSApplication");
                    let application =
                        archive.object(&["NSCustomObject", "NSObject"], [("NSClassName", name)]);
                    archive.ids.insert(id.into(), application);
                    archive.parents.push((application, archive.root));
                }
                _ => (),
            }
        }
        archive.allocate(prototype, archive.root)?;
        archive.on_image = archive.custom_resource("NSMenuCheckmark");
        archive.mixed_image = archive.custom_resource("NSMenuMixedState");
        archive.populate(prototype, archive.root, options)?;
        let prototype_id = archive.ids[prototype.attribute("id").unwrap()];
        archive.update_view_frame(prototype_id, frame);
        super::super::modern::write(&mut archive)
    }

    pub(super) fn table_column(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        _index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &["identifier", "width", "minWidth", "maxWidth", "editable"],
        )?;
        ensure!(
            node.parent()
                .and_then(|group| group.parent())
                .is_some_and(|table| matches!(
                    table.tag_name().name(),
                    "tableView" | "outlineView"
                )),
            "AppKit table column outside of a table view"
        );
        let width = numeric(node, "width", 100.)?;
        let min = numeric(node, "minWidth", 10.)?;
        let max = numeric(node, "maxWidth", f32::MAX as f64)?;
        ensure!(
            min >= 0. && min <= width && width <= max,
            "Invalid AppKit table column width range"
        );
        let header = child(node, "tableHeaderCell", "headerCell")
            .context("Missing AppKit table header cell")?;
        let data =
            child(node, "textFieldCell", "dataCell").context("Missing AppKit table data cell")?;
        let header_id = self.table_header_cell(header, node, options)?;
        self.populate(data, parent, options)?;
        let data_id = self.ids[data.attribute("id").unwrap()];
        let identifier = self.string(node.attribute("identifier").unwrap_or(""));
        let mask = if let Some(mask) = child(node, "tableColumnResizingMask", "resizingMask") {
            attributes(mask, &["key", "resizeWithTable", "userResizable"])?;
            ensure!(
                !mask.children().any(|child| child.is_element()),
                "Unexpected AppKit column resizing mask"
            );
            u64::from(boolean(mask, "resizeWithTable", false)?)
                | (u64::from(boolean(mask, "userResizable", false)?) << 1)
        } else {
            3
        };
        Ok(dictionary([
            ("NSIdentifier", identifier),
            ("NSWidth", Value::Real(width)),
            ("NSMinWidth", Value::Real(min)),
            ("NSMaxWidth", Value::Real(max)),
            ("NSHeaderCell", reference(header_id)),
            ("NSDataCell", reference(data_id)),
            ("NSResizingMask", mask.into()),
            ("NSIsResizeable", (mask & 2 != 0).into()),
            ("NSIsEditable", boolean(node, "editable", true)?.into()),
            ("NSTableView", reference(parent)),
        ]))
    }

    fn table_header_cell(
        &mut self,
        node: Node<'_, '_>,
        column: Node<'_, '_>,
        options: Options<'_>,
    ) -> Result<usize> {
        attributes(
            node,
            &["key", "lineBreakMode", "borderStyle", "alignment", "title"],
        )?;
        ensure!(
            node.attribute("lineBreakMode")
                .is_none_or(|value| value == "truncatingTail")
                && node
                    .attribute("borderStyle")
                    .is_none_or(|value| value == "border")
                && node
                    .attribute("alignment")
                    .is_none_or(|value| value == "left"),
            "Unsupported AppKit table header style"
        );
        for child in node.children().filter(Node::is_element) {
            ensure!(
                matches!(
                    (
                        child.tag_name().name(),
                        child.attribute("key").unwrap_or("")
                    ),
                    ("font", "font") | ("color", "textColor" | "backgroundColor")
                ),
                "Unsupported nested AppKit table header feature <{}>",
                child.tag_name().name()
            );
        }
        if let Some(font) = child(node, "font", "font") {
            attributes(font, &["key", "metaFont"])?;
            ensure!(
                font.attribute("metaFont") == Some("smallSystem")
                    && !font.children().any(|child| child.is_element()),
                "Unsupported AppKit table header font"
            );
        }
        let title = self.localizable(
            column,
            "headerCell.title",
            node.attribute("title").unwrap_or(""),
            options,
        );
        let font = self.table_header_font();
        let background = self.named_color(node, "backgroundColor", "controlBackgroundColor")?;
        let text = self.named_color(node, "textColor", "headerTextColor")?;
        Ok(self.object(
            &[
                "NSTableHeaderCell",
                "NSTextFieldCell",
                "NSActionCell",
                "NSCell",
                "NSObject",
            ],
            [
                ("NSCellFlags", 0x0480_0040u64.into()),
                ("NSCellFlags2", 2048u64.into()),
                ("NSContents", title),
                ("NSSupport", font),
                ("NSBackgroundColor", background),
                ("NSTextColor", text),
            ],
        ))
    }
}
