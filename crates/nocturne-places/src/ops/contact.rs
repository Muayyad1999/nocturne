//! People to call.

use nocturne_app::util::new_id;
use nocturne_cabling::ident::{Ref, RefKind, in_order};
use nocturne_cabling::model::{Body, Contact};
use nocturne_cabling::op::{RemoveContact, SaveContact};
use nocturne_cabling::rules::{Code, listing};

use super::names::From;
use super::{Doing, Stop, stop};

impl Doing<'_> {
    pub(super) fn contact_save(&mut self, op: &SaveContact) -> Result<Ref, Stop> {
        let known = match &op.of {
            Some(said) => Some(self.contact(said)?),
            None => None,
        };
        if let Some(of) = &known {
            self.unchanged(of, op.rev)?;
        }
        let set = self.fields::<Contact>(&op.set, &From::default())?;
        let before = known
            .as_ref()
            .and_then(|of| self.view().records.row(of)?.contact().cloned());
        let mut contact = self.onto(&set, &before.clone().unwrap_or_default())?;
        if contact.rec.name.is_empty() {
            return Err(stop(Code::NoName, "Somebody to call needs a name."));
        }
        self.tidy(
            before.as_ref().map(|before| &before.rec),
            &mut contact.rec,
            &set,
        )?;
        let of = known.unwrap_or_else(|| Ref::new(RefKind::Contact, &new_id()));
        self.write(&of, Body::Contact(contact));
        Ok(of)
    }

    pub(super) fn contact_remove(&mut self, op: &RemoveContact) -> Result<Ref, Stop> {
        let of = self.contact(&op.of)?;
        self.unchanged(&of, op.rev)?;
        let mut doors: Vec<_> = self
            .draft
            .records()
            .named_by(&of)
            .iter()
            .map(|of| (in_order(&self.view().spelled_path(of)), self.name(of)))
            .collect();
        doors.sort();
        let doors: Vec<String> = doors.into_iter().map(|(_, name)| name).collect();
        if !doors.is_empty() {
            self.say(
                Code::AlsoGoes,
                format!(
                    "{} is named at {}, and will not be any more.",
                    self.name(&of),
                    listing(&doors, 6)
                ),
            );
        }
        self.unname(&of, None);
        self.draft.remove(&of);
        Ok(of)
    }
}
