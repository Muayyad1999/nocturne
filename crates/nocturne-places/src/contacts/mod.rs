//! People to call: `places.contacts`. They are made and changed like any
//! other record (`contact.save`), and whose number changes changes it once.

use nocturne_app::{App, AppBuilder, AppResult};
use nocturne_cabling::ident::{Ref, RefKind, fold, in_order};
use nocturne_cabling::op::Right;
use serde::{Deserialize, Serialize};

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture;
use crate::tree::{Page, Rows};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ContactsParams {
    q: Option<String>,
    limit: Option<usize>,
    cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ContactRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// How many places name them.
    pub doors: usize,
    pub rev: i64,
}

pub fn init(builder: &mut AppBuilder) {
    out::add(
        builder,
        Mark {
            method: "places.contacts",
            takes: Takes::One(Right::Field),
            reach: Reach::Narrow,
            refs: &[],
            assistant: Assistant::Never("whom to call and who has a key is about people"),
        },
        |app: App, _: Caller, params: ContactsParams| async move { contacts(&app, &params) },
    );
}

fn contacts(app: &App, params: &ContactsParams) -> AppResult<Rows<ContactRow>> {
    let page = Page::of(params.limit, params.cursor.as_deref())?;
    let picture = picture::now(app)?;
    let view = picture.view();
    let typed = params.q.as_deref().map(fold).filter(|q| !q.is_empty());
    let is_in = |text: &str| {
        typed.as_ref().is_none_or(|typed| {
            fold(text)
                .keys()
                .any(|key| typed.keys().any(|typed| key.contains(typed)))
        })
    };
    // A number is typed with the gaps somebody likes.
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let wanted = params.q.as_deref().map(digits).unwrap_or_default();
    let dialled =
        |phone: &str| typed.is_none() || (!wanted.is_empty() && digits(phone).contains(&wanted));
    let mut all: Vec<ContactRow> = view
        .records
        .contacts()
        .filter_map(|of| {
            let row = view.records.row(of)?;
            let contact = row.contact()?;
            let phone = contact.phone.clone();
            let fits = is_in(&contact.rec.name)
                || phone.as_deref().is_some_and(dialled)
                || contact.rec.aliases.iter().any(|alias| is_in(&alias.name));
            fits.then(|| ContactRow {
                name: contact.rec.name.clone(),
                phone,
                private: contact.private,
                doors: view
                    .records
                    .named_by(of)
                    .iter()
                    .filter(|who| who.is(RefKind::Place))
                    .count(),
                rev: row.rev,
                of: of.clone(),
            })
        })
        .collect();
    all.sort_by_cached_key(|row| (in_order(&row.name), row.of.clone()));
    let (rows, next) = page.cut(&all, |row| row.of.to_string());
    Ok(Rows {
        rows: rows.to_vec(),
        next,
        total: all.len(),
    })
}
