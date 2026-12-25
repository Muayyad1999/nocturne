//! Saved pictures and where the nodes sit in them.

use std::collections::BTreeMap;

use nocturne_app::App;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::util::{new_id, now_ms};

use crate::layout;
use crate::model::{DEFAULT_VIEW, Graph, Position, SETTINGS_SECTION, Settings, View};

const VIEWS: &str = "topology.views";
const POSITIONS: &str = "topology.positions";

/// Every saved view, the built-in default first.
pub fn list(app: &App) -> AppResult<Vec<View>> {
    let mut saved: Vec<View> = app.store().list(VIEWS)?;
    saved.sort_by_key(|view| view.name.to_lowercase());
    if !saved.iter().any(|view| view.id == DEFAULT_VIEW) {
        saved.insert(0, View::default());
    }
    Ok(saved)
}

/// A view by id. The default view exists whether or not it was ever saved.
pub fn get(app: &App, id: &str) -> AppResult<View> {
    if let Some(view) = app.store().get::<View>(VIEWS, id)? {
        return Ok(view);
    }
    if id == DEFAULT_VIEW {
        return Ok(View::default());
    }
    Err(AppError::not_found(format!("view `{id}`")))
}

pub fn save(app: &App, mut view: View) -> AppResult<View> {
    view.name = view.name.trim().to_string();
    if view.name.is_empty() {
        return Err(AppError::invalid("a view needs a name"));
    }
    if view.id.is_empty() {
        view.id = new_id();
    }
    let now = now_ms();
    let existing = app.store().get::<View>(VIEWS, &view.id)?;
    view.created_at = existing.map_or(now, |existing| existing.created_at);
    view.updated_at = now;
    app.store().put(VIEWS, &view.id, &view)?;
    Ok(view)
}

pub fn delete(app: &App, id: &str) -> AppResult<bool> {
    if id == DEFAULT_VIEW {
        return Err(AppError::invalid(
            "the default view cannot be deleted; save over it instead",
        ));
    }
    let removed = app.store().delete(VIEWS, id)?;
    app.store().delete(POSITIONS, id)?;
    Ok(removed)
}

/// The stored positions of one view.
pub fn positions(app: &App, view: &str) -> AppResult<BTreeMap<String, Position>> {
    Ok(app.store().get(POSITIONS, view)?.unwrap_or_default())
}

/// Store positions, merging with what is already there.
pub fn save_positions(
    app: &App,
    view: &str,
    changes: BTreeMap<String, Position>,
) -> AppResult<BTreeMap<String, Position>> {
    let mut stored = positions(app, view)?;
    for (node, position) in changes {
        stored.insert(node, position);
    }
    app.store().put(POSITIONS, view, &stored)?;
    Ok(stored)
}

/// Forget the positions of one view.
pub fn clear_positions(app: &App, view: &str) -> AppResult<()> {
    app.store().delete(POSITIONS, view)?;
    Ok(())
}

/// Put every node somewhere sensible: stored positions where there are any,
/// a full automatic layout where there are none, and new nodes next to their
/// neighbours without moving anything that is already placed.
pub fn apply_positions(app: &App, view: &str, graph: &mut Graph) -> AppResult<()> {
    let mut stored = positions(app, view)?;
    keep_former_places(graph, &mut stored);
    let config: Settings = nocturne_app::settings::get(app, SETTINGS_SECTION)?;
    let placed = layout::complete(graph, &stored, config.default_algorithm);
    for node in &mut graph.nodes {
        if let Some(position) = placed.get(&node.id) {
            node.x = position.x;
            node.y = position.y;
            node.pinned = position.pinned;
        }
    }
    Ok(())
}

/// Find the places stored before a lab's neighbours and hosts had ids of their
/// own, when the access point of a lab was `u:ap-lobby` like a real one. Such
/// a place is the lab's only where no other node can have been meant by it.
fn keep_former_places(graph: &Graph, stored: &mut BTreeMap<String, Position>) {
    let mut former: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for node in &graph.nodes {
        let id = match &node.network {
            Some(lab) => node.id.strip_suffix(&format!("@{}", lab.lab_id)),
            None => None,
        };
        former
            .entry(id.unwrap_or(&node.id).to_string())
            .or_default()
            .push(&node.id);
    }
    for (id, nodes) in former {
        if let ([only], Some(place)) = (nodes.as_slice(), stored.get(&id).copied()) {
            stored.entry((*only).to_string()).or_insert(place);
        }
    }
}
