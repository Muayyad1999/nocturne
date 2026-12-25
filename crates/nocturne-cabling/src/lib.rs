//! Buildings, racks, ports and cables, as plain data and plain functions.
//!
//! An engine: it reads no device, no database, no clock and nothing of the
//! application. What it is told it takes as arguments, so every rule can be
//! tried on a handful of rows, and the feature crate `nocturne-places` is the
//! only place where time passes and something is written.
//!
//! Specification: `docs/dev/spec-physical.md`. The records and the operations
//! ([`model`], [`op`]) are its contract; every other module is one line of its
//! build plan, a folder of its own, and is filled by the delivery named
//! beside it. All of them exist from the start, so a delivery fills folders
//! and nobody touches this list.

#![forbid(unsafe_code)]

// What everything else is written in.
pub mod model;
pub mod op;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

// D1: references, names, ranges, rules, escaping, text that becomes operations
pub mod escape;
pub mod ident;
pub mod range;
pub mod read;
pub mod rules;

// D3: the words of "where is it", the sentence, the way of a cable
pub mod path;
pub mod say;
pub mod words;
// D4: which port is whose, by pulling
pub mod porttest;
// D5: what goes dark
pub mod dark;
// D6: faces, their drawing, the library of models
pub mod draw;
pub mod face;
pub mod library;
// D8: written beside seen, free ports, samples
pub mod free;
pub mod judge;
pub mod sample;
// D9: codes, labels, naming schemes
pub mod code;
pub mod label;
pub mod scheme;
// D10: workbooks, a site as one file, documents
pub mod document;
pub mod sheets;
pub mod sitefile;
// D11: the steps of a ticket
pub mod steps;
// D16: power, and what still fits
pub mod fit;
pub mod power;
// D17: strands, splices, losses
pub mod fibre;
