// Adapted from Paron, MIT. See LICENSE-Paron.
//! Which view holds a constraint, and the order of the constraints that a view holds. `ibtool` does
//! not always leave a constraint where the document has it, and sorts the ones of each view.

use super::layout::Frames;
use super::{id_of, variation};
use crate::xml::Element;
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Where an object is: what holds it, and the place of its corner in that.
struct Object {
    holder: Option<String>,
    is_guide: bool,
    collection_safe_area: bool,
    corner: [f64; 2],
    height: f64,
    /// Whether it is a view that is only there for some size classes.
    is_left_out: bool,
}

/// The objects of a document, by their identifiers.
type Holders = BTreeMap<String, Object>;

/// Give each constraint to the view that holds it in the nib. It stays where it is if it names its
/// holder. When one of the two views it relates is the other one or is around it, that is the
/// view. Any other constraint stays too.
pub(super) fn settle(document: &mut Element) -> Result<(), String> {
    let mut holders = Holders::new();
    read(document, None, &Frames::default(), &mut holders);
    let mut moved = BTreeMap::new();
    take(document, &holders, &mut moved)?;
    give(document, &mut moved);
    Ok(())
}

/// The document with the constraints of each view in the order of `ibtool`, which measures where
/// the views are in the nib.
pub(super) fn with_sorted_constraints(document: &Element, frames: &Frames) -> Element {
    let mut holders = Holders::new();
    read(document, None, frames, &mut holders);
    let mut document = document.clone();
    sort(&mut document, &holders);
    // Launch art is constrained from the foreground to the background.
    if document.attribute("toolsVersion").is_none()
        && document.attribute("launchScreen") == Some("YES")
    {
        fn front_first(view: &mut Element) {
            let own = view.attribute("id").map(str::to_owned);
            if let Some(subs) = view.child("subviews")
                && subs.children.iter().all(|c| c.name == "imageView")
            {
                let ids: Vec<_> = subs
                    .children
                    .iter()
                    .rev()
                    .filter_map(|c| c.attribute("id").map(str::to_owned))
                    .collect();
                if let Some(list) = view.children.iter_mut().find(|c| c.name == "constraints") {
                    for constraint in &mut list.children {
                        if constraint.attribute("firstAttribute") == Some("trailing")
                            && constraint.attribute("secondAttribute") == Some("trailing")
                            && constraint.attribute("relation").unwrap_or("equal") == "equal"
                            && constraint.attribute("constant").unwrap_or("0") == "0"
                            && constraint.attribute("multiplier").unwrap_or("1") == "1"
                            && constraint.attribute("secondItem") == own.as_deref()
                            && let Some(first) = constraint.attributes.remove("firstItem")
                            && let Some(second) =
                                constraint.attributes.insert("secondItem".into(), first)
                        {
                            constraint.attributes.insert("firstItem".into(), second);
                        }
                    }
                    list.children.sort_by_cached_key(|c| {
                        ids.iter().position(|id| {
                            [c.attribute("firstItem"), c.attribute("secondItem")]
                                .contains(&Some(id.as_str()))
                        })
                    });
                }
            }
            view.children.iter_mut().for_each(front_first);
        }
        front_first(&mut document);
    }
    document
}

fn read(element: &Element, holder: Option<&str>, frames: &Frames, holders: &mut Holders) {
    let id = element.attribute("id");
    if let Some(id) = id {
        let (x, y, _, height) = frames.document_frame_of(element);
        let object = Object {
            holder: if element.is_for("view") {
                None
            } else {
                holder.map(str::to_string)
            },
            is_guide: element.name.ends_with("LayoutGuide"),
            collection_safe_area: false,
            corner: [x, y],
            height,
            is_left_out: false,
        };
        // Of an identifier that is there twice, the first place counts, so that the chain of
        // holders always ends.
        holders.entry(id.to_string()).or_insert(object);
    }
    for child in &element.children {
        read(child, id.or(holder), frames, holders);
    }
    if element.name == "collectionViewCell"
        && let Some(content) = element
            .children_named("view")
            .find(|e| e.is_for("contentView"))
    {
        for guide in content
            .children_named("viewLayoutGuide")
            .filter(|g| g.is_for("safeArea"))
        {
            if let Some(g) = guide.attribute("id").and_then(|id| holders.get_mut(id)) {
                g.collection_safe_area = true;
            }
        }
    }
    // Controller layout guides are declared outside the scene's root view.
    // Order constraints by the edge the guide represents in that view.
    if let Some(guides) = element.child("layoutGuides")
        && let Some(view) = element.child("view")
        && view.is_for("view")
        && let Some(root) = view.attribute("id")
        && holders
            .get(root)
            .is_some_and(|v| v.holder.is_none() && !v.is_guide)
    {
        for guide in guides.children_named("viewControllerLayoutGuide") {
            if let Some(g) = guide.attribute("id").and_then(|id| holders.get_mut(id))
                && g.is_guide
            {
                g.holder = Some(root.into());
                if guide.attribute("type") == Some("bottom") {
                    g.corner[1] = frames.document_frame_of(view).3;
                }
            }
        }
    }
    for id in variation::left_out(element) {
        if let Some(view) = holders.get_mut(id) {
            view.is_left_out = true;
        }
    }
}

/// An object, and what is around it.
fn chain<'a>(object: &'a str, holders: &'a Holders) -> impl Iterator<Item = &'a str> {
    std::iter::successors(Some(object), |id| holders.get(*id)?.holder.as_deref())
}

/// Whether a view is an object, or is around it.
fn is_around(view: &str, object: &str, holders: &Holders) -> bool {
    let is_view = holders.get(view).is_some_and(|object| !object.is_guide);
    is_view && chain(object, holders).any(|id| id == view)
}

/// Take out the constraints that belong to another view, by its identifier.
fn take(
    element: &mut Element,
    holders: &Holders,
    moved: &mut BTreeMap<String, Vec<Element>>,
) -> Result<(), String> {
    if element.child("constraints").is_some() {
        let own = id_of(element)?.to_string();
        let lists = element.children.iter_mut();
        for list in lists.filter(|child| child.name == "constraints") {
            for mut constraint in std::mem::take(&mut list.children) {
                let first = constraint.attribute("firstItem").unwrap_or(&own);
                let second = constraint.attribute("secondItem");
                let holder = match second {
                    _ if first == own || second == Some(&own) => &own,
                    Some(second) if is_around(first, second, holders) => first,
                    Some(second) if is_around(second, first, holders) => second,
                    _ => &own,
                };
                if holder == own {
                    list.children.push(constraint);
                    continue;
                }
                let (holder, first) = (holder.to_string(), first.to_string());
                constraint.attributes.insert("firstItem".to_string(), first);
                moved.entry(holder).or_default().push(constraint);
            }
        }
    }
    let mut children = element.children.iter_mut();
    children.try_for_each(|child| take(child, holders, moved))
}

fn give(element: &mut Element, moved: &mut BTreeMap<String, Vec<Element>>) {
    let own = element.attribute("id").and_then(|id| moved.remove(id));
    if let Some(constraints) = own {
        element.children.push(Element {
            name: "constraints".to_string(),
            children: constraints,
            ..Element::default()
        });
    }
    element
        .children
        .iter_mut()
        .for_each(|child| give(child, moved));
}

/// Sort the constraints of each view. Those that `ibtool` does not tell apart keep their order.
fn sort(element: &mut Element, holders: &Holders) {
    if let Some(own) = element.attribute("id").map(str::to_string) {
        let is_list = |child: &Element| child.name == "constraints";
        let (lists, mut parts): (Vec<_>, Vec<_>) = std::mem::take(&mut element.children)
            .into_iter()
            .partition(is_list);
        let has_list = !lists.is_empty();
        // The order of the views can go in a circle, so this is not a sort of the standard library.
        let mut constraints: Vec<Element> = Vec::new();
        for constraint in lists.into_iter().flat_map(|list| list.children) {
            let is_before =
                |other: &Element| compare(other, &constraint, &own, holders) != Ordering::Greater;
            let index = constraints.partition_point(is_before);
            constraints.insert(index, constraint);
        }
        if has_list {
            parts.push(Element {
                name: "constraints".to_string(),
                children: constraints,
                ..Element::default()
            });
        }
        element.children = parts;
    }
    let children = element.children.iter_mut();
    children.for_each(|child| sort(child, holders));
}

/// What a constraint is about, in the order of `ibtool`.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// It relates the centre of the holder, or the holder and the centre of a view.
    Centre,
    /// It relates a view and the holder, or is the size of one view.
    Holder,
    /// It relates two views inside the holder.
    Views,
    /// It gives two views inside the holder the same width or height.
    SameSize,
}

/// The attributes in the order of `ibtool`.
const ATTRIBUTES: [&str; 20] = [
    "centerXWithinMargins",
    "centerX",
    "rightMargin",
    "leftMargin",
    "right",
    "left",
    "trailingMargin",
    "leadingMargin",
    "trailing",
    "leading",
    "width",
    "centerYWithinMargins",
    "centerY",
    "topMargin",
    "bottomMargin",
    "bottom",
    "top",
    "firstBaseline",
    "baseline",
    "height",
];

/// Compare two constraints of one view. First come those that only name the view itself, and then
/// the others by the first other view that they name.
fn compare(one: &Element, other: &Element, own: &str, holders: &Holders) -> Ordering {
    let by_view = match [one, other].map(|constraint| other_view(constraint, own)) {
        [Some(one), Some(other)] => compare_views(one, other, holders),
        [one, other] => one.is_some().cmp(&other.is_some()),
    };
    let [a, b] = [one, other].map(|c| items(c, own));
    by_view
        .then_with(|| {
            if a[0] == b[0]
                && holders.get(a[0]).is_some_and(|v| v.is_guide)
                && a[1] != own
                && b[1] != own
            {
                // Constraints to a detached view precede the installed
                // edges of the same guide in the trait candidates.
                let detached = |id: &str| holders.get(id).is_some_and(|v| v.is_left_out);
                detached(b[1]).cmp(&detached(a[1]))
            } else {
                Ordering::Equal
            }
        })
        .then_with(|| about(one, own, holders).cmp(&about(other, own, holders)))
}

/// The items of a constraint.
fn items<'a>(constraint: &'a Element, own: &'a str) -> [&'a str; 2] {
    ["firstItem", "secondItem"].map(|key| constraint.attribute(key).unwrap_or(own))
}

/// The first item of a constraint that is not its holder.
fn other_view<'a>(constraint: &'a Element, own: &'a str) -> Option<&'a str> {
    let mut items = items(constraint, own).into_iter();
    items.find(|item| *item != own)
}

/// Compare two views by how far their corners are from the corner of the nearest view around both.
/// A view that is left out is in no view. Then nothing is around both, and `ibtool` measures from
/// the bottom of the outermost view of each.
fn compare_views(one: &str, other: &str, holders: &Holders) -> Ordering {
    let chains = [one, other].map(|view| {
        let around = |id: &&str| {
            let object = holders.get(*id).filter(|object| !object.is_left_out);
            object?.holder.as_deref()
        };
        let chain = std::iter::successors(Some(view), around);
        chain.collect::<Vec<_>>()
    });
    let around = chains[0].iter().find(|id| chains[1].contains(id));
    let [distance, other_distance] = chains.each_ref().map(|chain| {
        let inside = chain.iter().take_while(|id| Some(*id) != around);
        let corners = inside.filter_map(|id| Some(holders.get(*id)?.corner));
        let [x, y] = corners.fold([0.0, 0.0], |[x, y], corner| [x + corner[0], y + corner[1]]);
        let outermost = chain.last().filter(|_| around.is_none());
        match outermost.and_then(|id| holders.get(*id)) {
            Some(outermost) => x.hypot(2.0 * outermost.corner[1] + outermost.height - y),
            None => x.hypot(y),
        }
    });
    distance
        .total_cmp(&other_distance)
        .then_with(|| one.cmp(other))
}

/// What a constraint says, to compare it with another one about the same view.
fn about(
    constraint: &Element,
    own: &str,
    holders: &Holders,
) -> (Kind, [Option<usize>; 2], u32, u8) {
    let attributes = ["firstAttribute", "secondAttribute"].map(|key| constraint.attribute(key));
    let is_centre = |name: Option<&str>| name.is_some_and(|name| name.starts_with("center"));
    let [first, second] = items(constraint, own);
    // A collection cell's original constraints were on the cell. Its
    // content view and safe area have equal rank when comparing edges.
    let is_between_views = first != own
        && second != own
        && !holders.get(second).is_some_and(|v| v.collection_safe_area);
    let kind = match attributes {
        [Some("width"), Some("width")] | [Some("height"), Some("height")] if is_between_views => {
            Kind::SameSize
        }
        _ if is_between_views => Kind::Views,
        _ if attributes.into_iter().any(is_centre) => Kind::Centre,
        _ => Kind::Holder,
    };

    let priority = constraint.attribute("priority");
    let priority = priority.and_then(|priority| priority.parse().ok());
    let relation = match constraint.attribute("relation") {
        Some("lessThanOrEqual") => 0,
        Some("greaterThanOrEqual") => 1,
        _ => 2,
    };
    (
        kind,
        attributes.map(|name| ATTRIBUTES.iter().position(|it| Some(*it) == name)),
        // The bits of numbers that are not negative have the order of the numbers.
        priority.unwrap_or(1000.0_f32).to_bits(),
        relation,
    )
}
