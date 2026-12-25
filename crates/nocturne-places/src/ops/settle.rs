//! What was decided about a finding, and a line for Review.

use nocturne_app::util::new_id;
use nocturne_cabling::ident::{Ref, RefKind};
use nocturne_cabling::model::{Body, Decide, Decision, Remark, Src};
use nocturne_cabling::op::{AddRemark, DecideOn};
use nocturne_cabling::rules::{Code, clean_note};
use serde_json::Map;

use super::names::From;
use super::{Doing, Stop, stop};

const A_DAY: i64 = 86_400_000;

impl Doing<'_> {
    pub(super) fn decide(&mut self, op: &DecideOn) -> Result<Ref, Stop> {
        let of = Ref::new(RefKind::Decision, &op.key);
        let why = op
            .why
            .as_deref()
            .map(|why| clean_note("the reason", why))
            .transpose()?
            .filter(|why| !why.is_empty());
        let until = match (op.does, op.until) {
            // *Not now* ends by itself, and says when.
            (Decide::Ignore, None) => {
                Some(self.moment.at + i64::from(self.moment.settings.ignore_days) * A_DAY)
            }
            (_, until) => until,
        };
        let decision = Decision {
            does: op.does,
            why,
            until,
            src: Src::default(),
            rest: Map::new(),
        };
        self.write(&of, Body::Decision(decision));
        Ok(of)
    }

    pub(super) fn remark(&mut self, op: &AddRemark) -> Result<Ref, Stop> {
        let about = self.one_of(
            &op.of,
            &[RefKind::Place, RefKind::Gear, RefKind::Port, RefKind::Cable],
            &From::default(),
        )?;
        let text = clean_note("the remark", &op.text)?;
        if text.trim().is_empty() {
            return Err(stop(Code::NoName, "The remark has no words."));
        }
        if !op.photos.is_empty() {
            return Err(stop(
                Code::NotFound,
                "There are no photographs in this version that a remark could show.",
            ));
        }
        let of = Ref::new(RefKind::Remark, &new_id());
        self.write(
            &of,
            Body::Remark(Remark {
                of: about,
                text,
                photos: Vec::new(),
                src: Src::default(),
                rest: Map::new(),
            }),
        );
        Ok(of)
    }
}
