//! AppKit collection view objects from Apple NIBArchive captures.
use super::{extras::view_attributes, *};

impl Archive {
    pub(super) fn collection_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(node, &["selectable"])?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let layout = child(node, "collectionViewFlowLayout", "collectionViewLayout")
            .context("Missing supported AppKit collection view layout")?;
        self.populate(layout, index, options)?;
        let layout_id = self.ids[layout.attribute("id").unwrap()];
        let core = self.object(
            &["_NSCollectionViewCore", "NSObject"],
            [("UICollectionLayout", reference(layout_id))],
        );
        let color = self.named_color(node, "primaryBackgroundColor", "controlBackgroundColor")?;
        let color_id = color.as_uid().unwrap().get() as usize;
        fields.insert("NSCollectionViewCore".into(), reference(core));
        fields.insert("NSSubviews".into(), self.array(&[], true));
        fields.insert("NSBackgroundColors".into(), self.array(&[color_id], false));
        let zero = self.string("{0, 0}");
        fields.insert("NSMinGridSize".into(), zero.clone());
        fields.insert("NSMaxGridSize".into(), zero);
        fields.insert("NSMaxNumberOfGridRows".into(), 0u64.into());
        fields.insert("NSMaxNumberOfGridColumns".into(), 0u64.into());
        fields.insert(
            "NSSelectable".into(),
            boolean(node, "selectable", false)?.into(),
        );
        fields.insert("NSDraggingSourceMaskForLocal".into(), (-1i64).into());
        fields.insert("NSDraggingSourceMaskForNonLocal".into(), 0u64.into());
        Ok(fields)
    }

    pub(super) fn collection_flow_layout(&mut self, node: Node<'_, '_>) -> Result<Dictionary> {
        attributes(
            node,
            &["key", "minimumInteritemSpacing", "minimumLineSpacing"],
        )?;
        let size =
            child(node, "size", "itemSize").context("Missing AppKit collection item size")?;
        attributes(size, &["key", "width", "height"])?;
        ensure!(
            !size.children().any(|child| child.is_element()),
            "Unexpected nested AppKit collection item size"
        );
        let width = numeric(size, "width", 0.)?;
        let height = numeric(size, "height", 0.)?;
        let interitem = numeric(node, "minimumInteritemSpacing", 10.)?;
        let line = numeric(node, "minimumLineSpacing", 10.)?;
        ensure!(
            width >= 0. && height >= 0. && interitem >= 0. && line >= 0.,
            "Invalid AppKit collection view dimensions"
        );
        let size = self.size_archive(width, height);
        Ok(dictionary([
            ("NSInteritemSpacing", Value::Real(interitem)),
            ("NSLineSpacing", Value::Real(line)),
            ("NSItemSize", size),
        ]))
    }

    pub(super) fn size_archive(&mut self, width: f64, height: f64) -> Value {
        let size = self.string(&size_value(width, height));
        reference(self.object(
            &["NSValue", "NSObject"],
            [("NS.special", 2u64.into()), ("NS.sizeval", size)],
        ))
    }
}
