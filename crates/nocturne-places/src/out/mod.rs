//! The one door out.
//!
//! Every method of this crate is registered here ([`add`]), with a [`Mark`]:
//! the right it takes, how far it reaches, which of its parameters name
//! records, and whether the assistant may ever have it. Every answer, and
//! every error with something in it, is taken through one function
//! ([`build`]) on its way out: what is about people is removed there for a
//! caller who may not see it, and the answer says that it was.
//!
//! Until people can sign in there is one caller, "This computer", who may do
//! all. The door is here from the first day all the same, because a door that
//! is added later is one that some method goes round.

mod take_out;

use std::sync::Arc;

use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::model::Who;
pub use nocturne_cabling::op::Right;
use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use take_out::{LeftOut, People, take_out};

/// Whose question it is, and what they may see.
#[derive(Clone, Debug)]
pub struct Caller {
    pub who: Who,
    /// Contacts, who sits where, own fields about a person: with the right
    /// `field`, and never for the assistant.
    pub sees_people: bool,
}

impl Caller {
    /// Whoever sits at the application. May do all.
    pub fn here() -> Caller {
        Caller {
            who: Who::here(),
            sees_people: true,
        }
    }

    /// The application itself, on nobody's behalf.
    pub fn nocturne() -> Caller {
        Caller {
            who: Who::nocturne(),
            sees_people: true,
        }
    }
}

/// Who is asking. One person until accounts come; this is where they come in.
pub fn caller(_app: &App) -> Caller {
    Caller::here()
}

/// What one must be allowed to do for a method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    One(Right),
    /// What each of the operations that are sent takes
    /// ([`nocturne_cabling::op::Op::right`]).
    ByOperation,
}

/// How far a method reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The right is asked for at every thing it touches.
    Thing,
    /// It answers with what lies in the caller's places, and says that
    /// something was left out.
    Narrow,
    /// The caller's own.
    Own,
    /// It is about everything there is.
    Whole,
    /// It is about nothing of anybody's.
    Any,
}

/// Whether the assistant may call it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assistant {
    /// Through one of its tools.
    May,
    /// And why not.
    Never(&'static str),
}

/// What is to be known about a method before anybody may call it. One of
/// these beside each method is the row that the access table and the
/// assistant's lists are made from.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub method: &'static str,
    pub takes: Takes,
    pub reach: Reach,
    /// The parameters that name records, as they are sent: `ref`, `things[]`,
    /// `ops[]`. A name typed there counts as naming that record.
    pub refs: &'static [&'static str],
    pub assistant: Assistant,
}

/// Every method that was registered here.
#[derive(Default)]
pub struct Marks(Mutex<Vec<Mark>>);

impl Marks {
    pub fn all(&self) -> Vec<Mark> {
        self.0.lock().clone()
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Marks::default());
}

/// Register a method. There is no other way to do so in this crate; a test
/// compares what is registered with what is marked.
pub fn add<P, R, F, Fut>(builder: &mut AppBuilder, mark: Mark, handler: F)
where
    P: DeserializeOwned + Send + 'static,
    R: Serialize + Send + 'static,
    F: Fn(App, Caller, P) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = AppResult<R>> + Send + 'static,
{
    builder.get::<Marks>().0.lock().push(mark);
    let handler = Arc::new(handler);
    builder.router.add(mark.method, move |app: App, params: P| {
        let handler = handler.clone();
        async move {
            let caller = caller(&app);
            let answer = handler(app.clone(), caller.clone(), params).await;
            match answer {
                Ok(answer) => build(&app, &caller, serde_json::to_value(answer)?),
                Err(err) => Err(build_error(&app, &caller, err)),
            }
        }
    });
}

/// An answer as this caller may have it.
pub fn build(app: &App, caller: &Caller, mut answer: Value) -> AppResult<Value> {
    if !caller.sees_people {
        if take_out::is_a_person(&answer) {
            return Err(AppError::forbidden(
                "Who is called and who has a key is seen with the right `field`",
            ));
        }
        let settings = crate::settings::get(app)?;
        take_out(&mut answer, &People::of(&settings));
    }
    Ok(answer)
}

/// What an error tells is an answer too: rows that changed, names nearly
/// alike.
fn build_error(app: &App, caller: &Caller, mut err: AppError) -> AppError {
    if let Some(details) = err.details.take() {
        err.details = build(app, caller, details).ok();
    }
    err
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// "Two are called that: ..." lists rows as an answer does.
    #[tokio::test]
    async fn an_error_tells_no_more_about_people_than_an_answer() {
        let mut builder = nocturne_app::testing::builder();
        crate::init(&mut builder);
        let app = builder.build();
        let details = json!({
            "near": [{"ref": "contact:a", "name": "Ann Miller"}, {"ref": "place:c", "name": "Closet 2"}],
        });
        let refused = || AppError::conflict("Two are called that").with_details(details.clone());
        let everything = build_error(&app, &Caller::here(), refused());
        assert_eq!(everything.details, Some(details.clone()));
        let caller = Caller {
            sees_people: false,
            ..Caller::here()
        };
        let err = build_error(&app, &caller, refused());
        assert_eq!(err.message, "Two are called that");
        assert_eq!(
            err.details,
            Some(json!({
                "near": [{"ref": "place:c", "name": "Closet 2"}],
                "left_out": [{"what": "contacts", "right": "field", "count": 1}],
            }))
        );
        // One that is about a person and nothing else has nothing left.
        let about = AppError::conflict("Changed").with_details(json!({"ref": "contact:a"}));
        assert_eq!(build_error(&app, &caller, about).details, None);
        app.shutdown();
    }
}
