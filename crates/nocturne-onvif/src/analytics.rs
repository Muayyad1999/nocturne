//! What the device itself looks for in the picture: its rules and the modules
//! behind them. Read and shown, so that a rule here knows whether anything
//! will ever come from the camera; they are set by the maker's own way, which
//! says more about them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::answer::Answer;
use crate::ask::Args;
use crate::failure::Failure;
use crate::op::{Op, Purpose};
use crate::session::Device;
use crate::xml::Element;

/// A rule or a module, with the values it was given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// The name somebody gave it; its events carry it.
    pub name: String,
    /// The standard's or the maker's word: `CellMotionDetector`.
    pub kind: String,
    /// Single values as the device wrote them. Areas and grids are left out.
    pub values: BTreeMap<String, String>,
}

pub(crate) fn rules(answer: &Element, entry: &str) -> Vec<Rule> {
    answer
        .each(entry)
        .filter_map(|rule| {
            let kind = rule.attribute("Type")?;
            Some(Rule {
                name: rule.attribute("Name").unwrap_or("").to_owned(),
                kind: kind.rsplit(':').next().unwrap_or(kind).to_owned(),
                values: rule
                    .each("Parameters")
                    .flat_map(|all| all.each("SimpleItem"))
                    .filter_map(|item| {
                        Some((
                            item.attribute("Name")?.to_owned(),
                            item.attribute("Value")?.to_owned(),
                        ))
                    })
                    .collect(),
            })
        })
        .collect()
}

/// With stars where the device wrote one of our secrets among its values.
fn cleaned(mut rules: Vec<Rule>, answer: &Answer) -> Vec<Rule> {
    for value in rules.iter_mut().flat_map(|rule| rule.values.values_mut()) {
        *value = answer.without_secrets(value);
    }
    rules
}

impl Device {
    /// The rules behind one picture; `analytics` is what a
    /// [`Profile`](crate::Profile) calls it.
    pub async fn rules(&self, analytics: &str) -> Result<Vec<Rule>, Failure> {
        let args = Args::none().with("configuration", analytics);
        let answer = self.answer(Op::GetRules, args, Purpose::Read).await?;
        Ok(cleaned(rules(&answer, "Rule"), &answer))
    }

    pub async fn modules(&self, analytics: &str) -> Result<Vec<Rule>, Failure> {
        let args = Args::none().with("configuration", analytics);
        let answer = self
            .answer(Op::GetAnalyticsModules, args, Purpose::Read)
            .await?;
        Ok(cleaned(rules(&answer, "AnalyticsModule"), &answer))
    }
}
