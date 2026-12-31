//! AppKit toolbar graphs and toolbar-item identifiers from Apple captures.
use super::*;

impl Archive {
    pub(super) fn toolbar(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(
            node,
            &[
                "key",
                "implicitIdentifier",
                "autosavesConfiguration",
                "displayMode",
                "sizeMode",
                "allowsUserCustomization",
            ],
        )?;
        let name = node
            .attribute("implicitIdentifier")
            .context("Missing AppKit toolbar identifier")?;
        ensure!(!name.is_empty(), "Empty AppKit toolbar identifier");
        let allowed = children(node, "allowedToolbarItems")
            .next()
            .context("Missing AppKit allowed toolbar items")?;
        let mut keys = Vec::new();
        let mut ids = Vec::new();
        let mut selectable = Vec::new();
        let mut unique = BTreeSet::new();
        for item in allowed.children().filter(Node::is_element) {
            let item_name = item
                .attribute("implicitItemIdentifier")
                .context("Missing AppKit toolbar item identifier")?;
            ensure!(
                !item_name.is_empty() && unique.insert(item_name),
                "Invalid or duplicate AppKit toolbar item identifier {item_name}"
            );
            self.populate(item, index, options)?;
            let id = self.ids[item.attribute("id").unwrap()];
            keys.push(self.string(item_name));
            ids.push(id);
            if boolean(item, "selectable", false)? {
                selectable.push(id);
            }
        }
        let defaults = children(node, "defaultToolbarItems")
            .next()
            .context("Missing AppKit default toolbar items")?;
        attributes(defaults, &[])?;
        let mut default_ids = Vec::new();
        for item in defaults.children().filter(Node::is_element) {
            attributes(item, &["reference"])?;
            ensure!(
                item.has_tag_name("toolbarItem")
                    && !item.children().any(|child| child.is_element()),
                "Unsupported AppKit default toolbar item"
            );
            let id = item
                .attribute("reference")
                .context("Missing AppKit default toolbar item reference")?;
            let id = *self
                .ids
                .get(id)
                .with_context(|| format!("Unknown AppKit toolbar item reference {id}"))?;
            ensure!(
                ids.contains(&id),
                "AppKit default toolbar item is not in allowed items"
            );
            default_ids.push(id);
        }
        let map = reference(self.object(
            &["NSMutableDictionary", "NSDictionary", "NSObject"],
            [
                ("NS.keys", Value::Array(keys)),
                (
                    "NS.objects",
                    Value::Array(ids.iter().copied().map(reference).collect()),
                ),
            ],
        ));
        let display = match node.attribute("displayMode").unwrap_or("iconAndLabel") {
            "default" => 0u64,
            "iconAndLabel" => 1,
            "iconOnly" => 2,
            "labelOnly" => 3,
            other => bail!("Unsupported AppKit toolbar display mode {other}"),
        };
        let size = match node.attribute("sizeMode").unwrap_or("regular") {
            "default" => 0u64,
            "regular" => 1,
            "small" => 2,
            other => bail!("Unsupported AppKit toolbar size mode {other}"),
        };
        let name = self.string(name);
        let allowed = self.array(&ids, false);
        let defaults = self.array(&default_ids, false);
        let selectable = self.array(&selectable, true);
        Ok(dictionary([
            ("NSToolbarIdentifier", name),
            ("NSToolbarDelegate", reference(0)),
            ("NSToolbarPrefersToBeShown", true.into()),
            (
                "NSToolbarAllowsUserCustomization",
                boolean(node, "allowsUserCustomization", true)?.into(),
            ),
            (
                "NSToolbarAutosavesConfiguration",
                boolean(node, "autosavesConfiguration", false)?.into(),
            ),
            ("NSToolbarDisplayMode", display.into()),
            ("NSToolbarSizeMode", size.into()),
            ("NSToolbarCenteredItemIdentifier", reference(0)),
            ("NSToolbarIBIdentifiedItems", map),
            ("NSToolbarIBAllowedItems", allowed),
            ("NSToolbarIBDefaultItems", defaults),
            ("NSToolbarIBSelectableItems", selectable),
        ]))
    }

    pub(super) fn toolbar_item(
        &mut self,
        node: Node<'_, '_>,
        options: Options<'_>,
    ) -> Result<(&'static [&'static str], Dictionary)> {
        attributes(
            node,
            &[
                "implicitItemIdentifier",
                "label",
                "paletteLabel",
                "toolTip",
                "tag",
                "selectable",
                "enabled",
            ],
        )?;
        let identifier = node
            .attribute("implicitItemIdentifier")
            .context("Missing AppKit toolbar item identifier")?;
        let flexible = identifier == "NSToolbarFlexibleSpaceItem";
        ensure!(
            !identifier.starts_with("NSToolbar") || flexible,
            "Unsupported built-in AppKit toolbar item {identifier}"
        );
        let classes: &[&str] = if flexible {
            &["NSToolbarFlexibleSpaceItem", "NSToolbarItem", "NSObject"]
        } else {
            &["NSToolbarItem", "NSObject"]
        };
        let name = self.string(identifier);
        let label = self.localizable(
            node,
            "label",
            node.attribute("label").unwrap_or(""),
            options,
        );
        let palette = if flexible {
            self.string("Flexible Space")
        } else {
            self.localizable(
                node,
                "paletteLabel",
                node.attribute("paletteLabel")
                    .unwrap_or(node.attribute("label").unwrap_or("")),
                options,
            )
        };
        let tooltip = node.attribute("toolTip").map_or(reference(0), |tip| {
            self.localizable(node, "toolTip", tip, options)
        });
        let empty = self.string("");
        let min = if flexible {
            self.string("{8, 24}")
        } else {
            self.string("{32, 32}")
        };
        let max = if flexible {
            self.string("{20000, 24}")
        } else {
            self.string("{32, 32}")
        };
        let tag = node
            .attribute("tag")
            .map(str::parse::<i64>)
            .transpose()?
            .unwrap_or(if flexible { -1 } else { 0 });
        let mut fields = dictionary([
            ("NSToolbarItemIdentifier", name),
            ("NSToolbarItemLabel", label),
            ("NSToolbarItemPaletteLabel", palette),
            ("NSToolbarItemToolTip", tooltip),
            ("NSToolbarItemView", reference(0)),
            ("NSToolbarItemBordered", false.into()),
            ("NSToolbarItemImage", reference(0)),
            ("NSToolbarItemTitle", empty.clone()),
            ("NSToolbarItemTarget", reference(0)),
            ("NSToolbarItemAction", reference(0)),
            ("NSToolbarItemMinSize", min),
            ("NSToolbarItemMaxSize", max),
            ("NSToolbarItemIgnoreMinMaxSizes", false.into()),
            (
                "NSToolbarItemEnabled",
                boolean(node, "enabled", true)?.into(),
            ),
            ("NSToolbarItemAutovalidates", true.into()),
            ("NSToolbarItemTag", tag.into()),
            ("NSToolbarItemVisibilityPriority", 0u64.into()),
            ("NSToolbarItemNavigational", false.into()),
            ("NSToolbarIsUserRemovable", true.into()),
            ("NSToolbarItemStyle", 0u64.into()),
        ]);
        if flexible {
            let separator = self.object(
                &["NSMenuItem", "NSObject"],
                [
                    ("NSIsDisabled", true.into()),
                    ("NSIsSeparator", true.into()),
                    ("NSAllowsKeyEquivalentLocalization", true.into()),
                    ("NSAllowsKeyEquivalentMirroring", true.into()),
                    ("NSTitle", empty.clone()),
                    ("NSKeyEquiv", empty),
                    ("NSKeyEquivModMask", 1048576u64.into()),
                    ("NSMnemonicLoc", i32::MAX.into()),
                    ("NSOnImage", reference(self.on_image)),
                    ("NSMixedImage", reference(self.mixed_image)),
                    ("NSHiddenInRepresentation", false.into()),
                ],
            );
            fields.insert(
                "NSToolbarItemMenuFormRepresentation".into(),
                reference(separator),
            );
        }
        Ok((classes, fields))
    }
}
