//! Which page *Cameras* opens with.

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::{AppBuilder, settings};
use serde_json::{Value, json};

use crate::add::pattern::SECTION;

const KEY: &str = "start_page";
/// The pages there are. Each delivery that builds one adds its word.
const PAGES: [&str; 1] = ["list"];

fn check(patch: &Value) -> AppResult<()> {
    match patch.get(KEY) {
        None => Ok(()),
        Some(page) if page.as_str().is_some_and(|page| PAGES.contains(&page)) => Ok(()),
        Some(_) => Err(AppError::invalid(format!(
            "cameras open with one of: {}",
            PAGES.join(", ")
        ))),
    }
}

pub fn init(builder: &mut AppBuilder) {
    settings::declare(builder, SECTION, &json!({KEY: "list"}));
    settings::check_writes(builder, SECTION, check);
}
