//! Drawings and data to take elsewhere.
//!
//! Every name in a graph may have come from an LLDP system name or an
//! interface description, which is to say from whatever a device on the
//! network chose to send. Nothing here interpolates such text without
//! escaping it first, and none of the formats uses a construct (CDATA, HTML
//! in labels, unquoted identifiers) that could be closed from inside a name.

mod dot;
mod drawio;
mod mermaid;
mod svg;

use std::collections::BTreeSet;

use nocturne_app::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};

use crate::model::{Graph, Group, GroupKind, Layer, Network, Node};

/// What `topology.export` can write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Svg,
    Drawio,
    Mermaid,
    Dot,
    Json,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Svg => "svg",
            Format::Drawio => "drawio",
            Format::Mermaid => "mermaid",
            Format::Dot => "dot",
            Format::Json => "json",
        }
    }

    /// The file name a download should use.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Svg => "svg",
            Format::Drawio => "drawio",
            Format::Mermaid => "mmd",
            Format::Dot => "dot",
            Format::Json => "json",
        }
    }
}

pub fn render(graph: &Graph, format: Format) -> AppResult<String> {
    Ok(match format {
        Format::Svg => svg::render(graph),
        Format::Drawio => drawio::render(graph),
        Format::Mermaid => mermaid::render(graph),
        Format::Dot => dot::render(graph),
        Format::Json => serde_json::to_string_pretty(graph)
            .map_err(|err| AppError::internal(format!("the graph cannot be written: {err}")))?,
    })
}

/// Escape text for XML character data: no markup can survive this.
pub fn xml_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\r' | '\n' | '\t' => escaped.push(' '),
            // XML 1.0 has no way to carry other control characters at all.
            character if (character as u32) < 0x20 => escaped.push(' '),
            character => escaped.push(character),
        }
    }
    escaped
}

/// Escape text for an XML attribute value. The same rules: attributes are
/// always written inside double quotes.
pub fn xml_attribute(text: &str) -> String {
    xml_text(text)
}

/// Collapse whitespace and cut over-long device names so a drawing stays
/// readable whatever a neighbour called itself.
pub fn clip(text: &str, limit: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= limit {
        return collapsed;
    }
    let kept: String = collapsed.chars().take(limit.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// A timestamp as `2026-11-13 09:12 UTC`, without pulling in a calendar
/// library (Howard Hinnant's civil-from-days).
pub fn timestamp(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        time / 3600,
        (time % 3600) / 60
    )
}

/// How much bigger than its nodes the outline of a group is.
pub struct Margins {
    /// The size a node is drawn in.
    pub card: (f64, f64),
    pub side: f64,
    /// Room for the label.
    pub top: f64,
    pub bottom: f64,
}

/// The outline of a group: a box around its nodes.
pub struct Outline<'a> {
    pub group: &'a Group,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Outline<'_> {
    fn area(&self) -> f64 {
        self.width * self.height
    }

    fn cuts(&self, other: &Outline) -> bool {
        self.left < other.left + other.width
            && other.left < self.left + self.width
            && self.top < other.top + other.height
            && other.top < self.top + self.height
    }
}

/// The outlines a drawing gets.
///
/// One kind per layer: the cables are grouped by site, the addresses by
/// subnet, and drawing both at once is a thicket. A lab is one outline
/// whatever sites its devices were given, because it is a lab before it is a
/// place.
///
/// Overlapping outlines make a drawing worse, not better: the smallest ones
/// are kept and anything that would cut across them is dropped. Those of the
/// real network come first, so that no lab takes one from it.
pub fn outlines<'a>(graph: &'a Graph, margins: &Margins) -> Vec<Outline<'a>> {
    let mut boxes: Vec<(&'a Network, Outline<'a>)> = graph
        .groups
        .iter()
        .filter_map(|group| {
            let members: Vec<&Node> = group.nodes.iter().filter_map(|id| graph.node(id)).collect();
            if members.len() < 2 {
                return None;
            }
            let network = &members[0].network;
            let wanted = match (graph.layer, group.kind) {
                (Layer::Physical, GroupKind::Site) => network.is_none(),
                (Layer::Physical, GroupKind::Lab) => true,
                (Layer::L3, GroupKind::Subnet) => true,
                _ => false,
            };
            wanted.then(|| (network, around(group, &members, margins)))
        })
        .collect();
    boxes.sort_by(|(one_in, one), (other_in, other)| {
        one_in
            .is_some()
            .cmp(&other_in.is_some())
            .then(one.area().total_cmp(&other.area()))
            .then_with(|| one.group.label.cmp(&other.group.label))
    });
    let mut kept: Vec<(&Network, Outline)> = Vec::new();
    let mut incomplete: BTreeSet<Option<&str>> = BTreeSet::new();
    let id_of = |network: &'a Network| network.as_ref().map(|lab| lab.lab_id.as_str());
    for (network, candidate) in boxes {
        if kept.iter().any(|(_, other)| candidate.cuts(other)) {
            incomplete.insert(id_of(network));
        } else {
            kept.push((network, candidate));
        }
    }
    // Sites divide the devices of a network between them, so drawing some of
    // the outlines and not others would say something untrue about the ones
    // left out. Subnets genuinely overlap, so there the ones that fit are drawn.
    if graph.layer == Layer::Physical {
        kept.retain(|(network, _)| !incomplete.contains(&id_of(network)));
    }
    kept.into_iter().map(|(_, outline)| outline).collect()
}

fn around<'a>(group: &'a Group, members: &[&Node], margins: &Margins) -> Outline<'a> {
    let (half_width, half_height) = (margins.card.0 / 2.0, margins.card.1 / 2.0);
    let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
    let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for node in members {
        left = left.min(node.x - half_width);
        right = right.max(node.x + half_width);
        top = top.min(node.y - half_height);
        bottom = bottom.max(node.y + half_height);
    }
    left -= margins.side;
    top -= margins.top;
    Outline {
        group,
        left,
        top,
        width: right + margins.side - left,
        height: bottom + margins.bottom - top,
    }
}

/// The labs of a drawing that also has another network in it, each with its
/// nodes. The formats without positions put them in a box of their own: the
/// real `AP-LOBBY` and the one a lab has seen are not told apart by a name.
/// A lab that is all there is needs no telling apart.
pub fn labs_apart(graph: &Graph) -> Vec<(&str, Vec<&Node>)> {
    let mut labs: Vec<(&crate::model::Lab, Vec<&Node>)> = Vec::new();
    let mut real = false;
    for node in &graph.nodes {
        match &node.network {
            None => real = true,
            Some(lab) => match labs
                .iter_mut()
                .find(|(known, _)| known.lab_id == lab.lab_id)
            {
                Some((_, nodes)) => nodes.push(node),
                None => labs.push((lab, vec![node])),
            },
        }
    }
    if !real && labs.len() < 2 {
        return Vec::new();
    }
    labs.sort_by_key(|(lab, _)| (lab.name.to_lowercase(), lab.lab_id.clone()));
    labs.into_iter()
        .map(|(lab, nodes)| (lab.name.as_str(), nodes))
        .collect()
}

/// A short, safe identifier for a node, for formats with their own id syntax.
pub fn node_ids(graph: &Graph) -> std::collections::BTreeMap<String, String> {
    graph
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.clone(), format!("n{index}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTILE: &str = "<script>alert(1)</script> \"quoted\" 'single' & ]]> \n\u{7}end";

    #[test]
    fn hostile_text_cannot_escape_xml() {
        let escaped = xml_text(HOSTILE);
        assert!(!escaped.contains('<'), "{escaped}");
        assert!(!escaped.contains('>'), "{escaped}");
        assert!(!escaped.contains('"'), "{escaped}");
        assert!(!escaped.contains('\''), "{escaped}");
        assert!(!escaped.contains('\n'), "{escaped}");
        assert!(!escaped.contains('\u{7}'), "{escaped}");
        assert!(escaped.contains("&lt;script&gt;"));
        // `]]>` only matters inside CDATA, which nothing here emits; the `>`
        // is escaped all the same.
        assert!(!escaped.contains("]]>"));
    }

    #[test]
    fn long_names_are_clipped_not_wrapped() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("a\nb   c", 10), "a b c");
        assert_eq!(clip("0123456789abc", 6), "01234…");
    }
}
