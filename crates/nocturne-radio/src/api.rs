//! The methods of this feature, one line each: the parameters, and where the
//! work is done.

use nocturne_app::{App, AppBuilder, AppResult};
use serde::Deserialize;

use crate::model::HistoryPage;
use crate::state::RadioState;
use crate::{detail, edit, history, list, refresh};

#[derive(Debug, Deserialize)]
struct IdParams {
    id: String,
}

#[derive(Debug, Deserialize)]
struct HistoryParams {
    link_id: String,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    cursor: Option<String>,
}

pub fn init(builder: &mut AppBuilder) {
    let router = &mut builder.router;
    router.add("radio.links", |app: App, params| async move {
        list::links(&app, params).await
    });
    router.add("radio.link.get", |app: App, params: IdParams| async move {
        detail::link(&app, &params.id).await
    });
    router.add("radio.link.save", |app: App, params| async move {
        edit::save(&app, params).await
    });
    router.add(
        "radio.link.delete",
        |app: App, params: IdParams| async move { edit::delete(&app, &params.id).await },
    );
    router.add("radio.links.refresh", |app: App, params| async move {
        refresh::start(&app, params).await
    });
    router.add("radio.history", |app: App, params| async move {
        moves(&app, params).await
    });
}

/// Every channel a link has been on, newest first.
async fn moves(app: &App, params: HistoryParams) -> AppResult<HistoryPage> {
    let state = app.state::<RadioState>();
    let hub = state.current(app).await?;
    // A link that is not there has no history, which is not an empty one.
    hub.link(&params.link_id)?;
    let limit = params.limit.unwrap_or(50).clamp(1, 500);
    let cursor = params.cursor.as_deref().filter(|cursor| !cursor.is_empty());
    history::page(app, &params.link_id, limit, cursor)
}
