//! What a person made of the columns of a list, for the next one with those
//! headings. Kept when the list is written, and for that person alone.

use std::collections::BTreeMap;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult};
use nocturne_cabling::model::Who;
use nocturne_cabling::read::{Role, Signature};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const KEPT_IN: &str = "places.columns";
/// So many tables of one person. The one that was used longest ago goes.
const TABLES: usize = 100;

/// One table, by its headings as names are compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    headings: String,
    at: i64,
    columns: BTreeMap<String, Role>,
}

type Everybody = BTreeMap<String, Vec<Table>>;

/// What is kept, without the tables that this build cannot read: one of them,
/// of another version, would stop every list otherwise.
fn kept(app: &App) -> AppResult<Everybody> {
    let all: BTreeMap<String, Vec<Value>> = app.store().kv_get(KEPT_IN)?.unwrap_or_default();
    Ok(all
        .into_iter()
        .map(|(who, tables)| {
            let tables = tables
                .into_iter()
                .filter_map(|table| serde_json::from_value(table).ok())
                .collect();
            (who, tables)
        })
        .collect())
}

/// Two windows write into one text.
#[derive(Default)]
pub struct Lock(Mutex<()>);

/// Everything one person said, the latest first.
pub fn of(app: &App, who: &Who) -> AppResult<Vec<Table>> {
    let mut everybody = kept(app)?;
    let mut tables = everybody.remove(&who.id).unwrap_or_default();
    tables.sort_by_key(|table| std::cmp::Reverse(table.at));
    Ok(tables)
}

/// What a column was taken as: in a table of the same headings, else
/// wherever a column was called so last.
pub fn role(tables: &[Table], headings: Option<&str>, heading: &str) -> Option<Role> {
    let same = tables
        .iter()
        .filter(|table| Some(table.headings.as_str()) == headings);
    same.chain(tables)
        .find_map(|table| table.columns.get(heading))
        .cloned()
}

/// Keep what was said of the columns of a list that is written now.
pub fn keep(
    app: &App,
    who: &Who,
    signature: &Signature,
    chosen: &BTreeMap<u32, Role>,
) -> AppResult<()> {
    let columns: BTreeMap<String, Role> = chosen
        .iter()
        .filter_map(|(column, role)| {
            let heading = signature.headings.get(*column as usize)?;
            (!heading.is_empty()).then(|| (heading.clone(), role.clone()))
        })
        .collect();
    if columns.is_empty() {
        return Ok(());
    }
    let lock = app.state::<Lock>();
    let _one = lock.0.lock();
    let mut everybody = kept(app)?;
    let tables = everybody.entry(who.id.clone()).or_default();
    let at = now_ms();
    match tables
        .iter_mut()
        .find(|table| table.headings == signature.whole)
    {
        Some(table) => {
            table.at = at;
            table.columns.extend(columns);
        }
        None => tables.push(Table {
            headings: signature.whole.clone(),
            at,
            columns,
        }),
    }
    tables.sort_by_key(|table| std::cmp::Reverse(table.at));
    tables.truncate(TABLES);
    app.store().kv_set(KEPT_IN, &everybody)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_cabling::read::Plain;

    fn table(headings: &str, at: i64, columns: &[(&str, Plain)]) -> Table {
        Table {
            headings: headings.into(),
            at,
            columns: columns
                .iter()
                .map(|(heading, plain)| ((*heading).to_owned(), Role::Plain(*plain)))
                .collect(),
        }
    }

    #[test]
    fn the_same_table_says_more_than_one_heading_of_another() {
        let tables = [
            table("name|box", 2, &[("box", Plain::Building)]),
            table("switch|box", 1, &[("box", Plain::Code)]),
        ];
        assert_eq!(
            role(&tables, Some("switch|box"), "box"),
            Some(Plain::Code.into())
        );
        assert_eq!(
            role(&tables, Some("camera|box"), "box"),
            Some(Plain::Building.into()),
            "the latest, where no table is the same"
        );
        assert_eq!(role(&tables, None, "room"), None);
    }
}
