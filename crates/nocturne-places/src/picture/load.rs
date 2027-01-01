//! The records as they are kept.

use std::sync::Arc;

use nocturne_app::AppResult;
use nocturne_app::store::Store;
use nocturne_cabling::ident::{Ref, RefKind};
use nocturne_cabling::model::{Body, Row};

use super::records::{Entry, Given, Records, Register};

/// Every row there is. One that cannot be read is left out and named, and the
/// others are there all the same.
pub fn records(store: &Store) -> AppResult<Records> {
    let mut records = Records::default();
    store.with(|conn| {
        records.step =
            conn.query_row("SELECT COALESCE(MAX(id), 0) FROM places_step", [], |row| {
                row.get(0)
            })?;
        let mut statement = conn.prepare("SELECT kind, id, rev, body, slot FROM places_record")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let (kind, id): (String, String) = (row.get(0)?, row.get(1)?);
            let rev: i64 = row.get(2)?;
            let body = row.get::<_, String>(3);
            let read = RefKind::from_word(&kind)
                .ok_or_else(|| format!("this version keeps no {kind}s"))
                .and_then(|kind| {
                    let body = body.map_err(|err| err.to_string())?;
                    let body = Body::read(kind, &body)?;
                    let of = Ref::parse(&format!("{kind}:{id}", kind = kind.word()))
                        .ok_or("its name is none")?;
                    Ok((of, body))
                });
            match read {
                Ok((of, body)) => {
                    let row = Arc::new(Row {
                        of: of.clone(),
                        rev,
                        body,
                    });
                    records.put(&of, Some(row));
                }
                Err(why) => {
                    tracing::warn!("{kind}:{id} cannot be read and is left as it is: {why}");
                    let of = format!("{kind}:{id}");
                    if let Some(slot) = row.get::<_, Option<String>>(4)? {
                        records.holds(&of, slot);
                    }
                    records.cannot_read(of, why);
                }
            }
        }
        if !records.unreadable().is_empty() {
            let mut statement = conn.prepare("SELECT socket, cable FROM places_end")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let (socket, cable): (String, String) = (row.get(0)?, row.get(1)?);
                if records.unreadable().contains_key(&cable) {
                    records.holds(&cable, socket);
                }
            }
        }
        for (table, register, column, whose) in [
            ("places_code", Register::Code, "code", "ref"),
            ("places_number", Register::Number, "number", "cable"),
        ] {
            let mut statement = conn.prepare(&format!(
                "SELECT side, {column}, {whose}, until FROM {table}"
            ))?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let whose: String = row.get(2)?;
                if let Some(of) = Ref::parse(&whose) {
                    records.give(
                        Entry {
                            register,
                            side: row.get(0)?,
                            text: row.get(1)?,
                        },
                        Some(Given {
                            of,
                            until: row.get(3)?,
                        }),
                    );
                }
            }
        }
        Ok(())
    })?;
    Ok(records)
}
