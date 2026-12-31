use super::*;

impl Archive {
    pub(super) fn binding_controller(
        &mut self,
        node: Node<'_, '_>,
        array: bool,
    ) -> Result<Dictionary> {
        let flags = [
            ("avoidsEmptySelection", "NSAvoidsEmptySelection"),
            ("preservesSelection", "NSPreservesSelection"),
            ("selectsInsertedObjects", "NSSelectsInsertedObjects"),
            ("filterRestrictsInsertion", "NSFilterRestrictsInsertion"),
            (
                "clearsFilterPredicateOnInsertion",
                "NSClearsFilterPredicateOnInsertion",
            ),
        ];
        let mut allowed = vec![
            "editable",
            "automaticallyPreparesContent",
            "objectClassName",
        ];
        if array {
            allowed.extend(flags.iter().map(|(key, _)| *key));
        }
        attributes(node, &allowed)?;
        let class = node
            .attribute("objectClassName")
            .unwrap_or("NSMutableDictionary");
        ensure!(
            !class.is_empty(),
            "Empty AppKit binding controller object class"
        );
        let proxy = self.object(&["_NSManagedProxy", "NSObject"], []);
        let mut fields = dictionary([("_NSManagedProxy", reference(proxy))]);
        if class != "NSMutableDictionary" {
            fields.insert("NSObjectClassName".into(), self.string(class));
        }
        for (attribute, key) in [
            ("editable", "NSEditable"),
            (
                "automaticallyPreparesContent",
                "NSAutomaticallyPreparesContent",
            ),
        ] {
            if boolean(node, attribute, true)? {
                fields.insert(key.into(), true.into());
            }
        }
        if array {
            for (key, field) in flags {
                // AppKit serializes enabled flags only. Its capture retains
                // the default insertion restriction even with the XML NO.
                let value = boolean(node, key, true)?;
                if key == "filterRestrictsInsertion" {
                    ensure!(
                        value,
                        "Disabling AppKit array-controller filter insertion restriction is unsupported"
                    );
                }
                if value {
                    fields.insert(field.into(), true.into());
                }
            }
        }
        Ok(fields)
    }
    pub(super) fn defaults_controller(&mut self, node: Node<'_, '_>) -> Result<Dictionary> {
        attributes(node, &["representsSharedInstance"])?;
        ensure!(
            boolean(node, "representsSharedInstance", true)?,
            "Unsupported nonshared AppKit user-defaults controller"
        );
        Ok(dictionary([("NSSharedInstance", true.into())]))
    }
}
