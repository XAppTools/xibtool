//! AppKit flat-hierarchy stack views with the captured default container.
use super::{extras::view_attributes, *};

impl Archive {
    pub(super) fn stack_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &[
                "distribution",
                "orientation",
                "alignment",
                "spacing",
                "detachesHiddenViews",
                "horizontalStackHuggingPriority",
                "verticalStackHuggingPriority",
            ],
        )?;
        let vertical = node
            .attribute("orientation")
            .is_none_or(|value| value == "vertical");
        let horizontal = node.attribute("orientation") == Some("horizontal");
        let distribution = match node.attribute("distribution").unwrap_or("fill") {
            "fill" => 0u64,
            "fillEqually" => 1,
            "fillProportionally" => 2,
            "equalSpacing" => 3,
            "equalCentering" => 4,
            other => bail!("Unsupported AppKit stack view distribution {other}"),
        };
        let (alignment, secondary) = match (vertical, node.attribute("alignment")) {
            (true, None | Some("leading")) => (5u64, 1u64),
            (false, Some("top")) if horizontal => (3, 1),
            (false, Some("centerY")) if horizontal => (10, 3),
            _ => bail!("Unsupported AppKit stack view orientation or alignment"),
        };
        let arranged: Vec<_> = children(node, "subviews")
            .flat_map(|group| group.children())
            .filter(Node::is_element)
            .collect();
        let ids: Vec<_> = arranged
            .iter()
            .map(|child| self.ids[child.attribute("id").unwrap()])
            .collect();
        let mut visibility = Vec::new();
        for (group, element, expected) in [
            ("visibilityPriorities", "integer", 1000.),
            ("customSpacing", "real", f32::MAX as f64),
        ] {
            if let Some(group) = children(node, group).next() {
                attributes(group, &[])?;
                let children: Vec<_> = group.children().filter(Node::is_element).collect();
                ensure!(
                    children.len() == ids.len(),
                    "AppKit stack view priority/spacing count does not match views"
                );
                for child in children {
                    attributes(child, &["value"])?;
                    let value = numeric(child, "value", expected)?;
                    ensure!(
                        child.has_tag_name(element)
                            && !child.children().any(|nested| nested.is_element()),
                        "Invalid AppKit stack priority or spacing"
                    );
                    if element == "integer" {
                        ensure!(
                            (0. ..=1000.).contains(&value) && value.fract() == 0.,
                            "Invalid AppKit stack visibility priority"
                        );
                        visibility.push(value);
                    } else {
                        // ibtool decodes flat stack customSpacing arrays with the default after-space map.
                        ensure!(
                            value.is_finite() && value.abs() <= expected,
                            "Invalid AppKit stack spacing"
                        );
                    }
                }
            }
        }
        let mut fields = self.view_fields(node, parent, index, options)?;
        // A top-level vertical stack of two otherwise unconstrained plain views
        // is anchored by the trailing arranged view in the Apple archive.
        // Both captured children share the first view origin relative to that frame.
        if vertical
            && distribution == 0
            && node
                .parent()
                .is_some_and(|parent| parent.has_tag_name("objects"))
            && arranged.len() == 2
            && arranged.iter().all(|view| {
                view.has_tag_name("view") && children(*view, "constraints").next().is_none()
            })
        {
            let frame = rect(child(node, "rect", "frame").context("Missing AppKit stack frame")?)?;
            let trailing = rect(
                child(*arranged.last().unwrap(), "rect", "frame")
                    .context("Missing AppKit trailing view frame")?,
            )?;
            self.write_view_frame(
                &mut fields,
                [
                    frame[0] + trailing[0],
                    frame[1] + trailing[1],
                    trailing[2],
                    trailing[3],
                ],
            );
            let first = rect(
                child(arranged[0], "rect", "frame")
                    .context("Missing AppKit first arranged view frame")?,
            )?;
            for (view, id) in arranged.into_iter().zip(&ids) {
                let frame = rect(
                    child(view, "rect", "frame").context("Missing AppKit arranged view frame")?,
                )?;
                self.update_view_frame(
                    *id,
                    [
                        first[0] - trailing[0],
                        first[1] - trailing[1],
                        frame[2],
                        frame[3],
                    ],
                );
            }
        }
        let spacing = numeric(node, "spacing", 0.)?;
        let vertical_hugging = numeric(node, "verticalStackHuggingPriority", 249.)?;
        let horizontal_hugging = numeric(node, "horizontalStackHuggingPriority", 249.)?;
        ensure!(
            (0. ..=1000.).contains(&vertical_hugging)
                && (0. ..=1000.).contains(&horizontal_hugging),
            "Invalid AppKit stack view hugging priority"
        );
        let frame = self.string("{0, 0}");
        let children = self.array(&ids, true);
        let visibility_priorities = if visibility.iter().any(|priority| *priority != 1000.) {
            let mut fields = dictionary([("$0", 517u64.into()), ("$1", 0u64.into())]);
            let mut count = 0;
            for (id, value) in ids.iter().zip(visibility) {
                if value == 1000. {
                    continue;
                }
                fields.insert(format!("${}", 2 + count * 2), reference(*id));
                fields.insert(
                    format!("${}", 3 + count * 2),
                    reference(self.add(Value::Real(value))),
                );
                count += 1;
            }
            fields.insert(format!("${}", 2 + count * 2), reference(0));
            fields.insert("NS.count".into(), (count as u64).into());
            let class = self.class(&["NSMapTable", "NSObject"]);
            fields.insert("$class".into(), reference(class));
            reference(self.add(Value::Dictionary(fields)))
        } else {
            reference(0)
        };
        let container = reference(self.object(
            &["NSStackViewContainer", "NSView", "NSResponder", "NSObject"],
            [
                ("NSNextResponder", reference(0)),
                ("NSNibTouchBar", reference(0)),
                ("NSvFlags", 256u64.into()),
                ("NSFrameSize", frame),
                ("NSViewWantsBestResolutionOpenGLSurface", true.into()),
                ("NSDoNotTranslateAutoresizingMask", true.into()),
                ("IBNSSafeAreaLayoutGuide", reference(0)),
                ("IBNSLayoutMarginsGuide", reference(0)),
                ("IBNSClipsToBounds", 0u64.into()),
                ("NSStackViewContainerStackView", reference(index)),
                (
                    "NSStackViewContainerViewToCustomAfterSpaceMap",
                    reference(0),
                ),
                (
                    "NSStackViewContainerVisibilityPriorities",
                    visibility_priorities,
                ),
                ("NSStackViewContainerNonDroppedViews", children),
            ],
        ));
        for (key, value) in [
            ("NSStackViewOrientation", u64::from(vertical).into()),
            ("NSStackViewSecondaryAlignment", secondary.into()),
            ("NSStackViewAlignment", alignment.into()),
            ("NSStackViewVerticalClippingResistance", Value::Real(1000.)),
            (
                "NSStackViewHorizontalClippingResistance",
                Value::Real(1000.),
            ),
            ("NSStackViewVerticalHugging", Value::Real(vertical_hugging)),
            (
                "NSStackViewHorizontalHugging",
                Value::Real(horizontal_hugging),
            ),
            ("NSStackViewSpacing", Value::Real(spacing)),
            ("NSStackViewdistribution", distribution.into()),
            ("NSStackViewEdgeInsets.top", Value::Real(0.)),
            ("NSStackViewEdgeInsets.left", Value::Real(0.)),
            ("NSStackViewEdgeInsets.right", Value::Real(0.)),
            ("NSStackViewEdgeInsets.bottom", Value::Real(0.)),
            ("NSStackViewBeginningContainer", container),
            (
                "NSStackViewDetachesHiddenViews",
                boolean(node, "detachesHiddenViews", true)?.into(),
            ),
            ("NSStackViewHasFlatViewHierarchy", true.into()),
        ] {
            fields.insert(key.into(), value);
        }
        let label = self.string("Encoding NSStackView requires being decoded before other connections with an early decoding order priority of 1000000.");
        let connector = self.object(
            &["NSNibConnector", "NSObject"],
            [("NSSource", reference(index)), ("NSLabel", label)],
        );
        self.connections.insert(0, connector);
        Ok(fields)
    }
}
