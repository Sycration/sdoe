//! sdoe: design-of-experiments mathematics and project engine.
//!
//! The crate contains all calculations and project data handling. Frontends
//! use [`api::Engine`] directly (Rust) or through the C ABI in [`ffi`], which
//! `js/sdoe.js` also uses in the WebAssembly build; all exchange JSON. File system access is left to the frontend: the engine
//! produces and consumes text (project files, CSV, HTML reports).

pub mod analysis;
pub mod api;
pub mod bayesopt;
pub mod cancel;
pub mod canvas;
pub mod condition;
pub mod constraint;
pub mod design;
pub mod data;
pub mod examples;
pub mod explore;
pub mod expr;
pub mod ffi;
pub mod font;
pub mod format;
pub mod io;
pub mod linalg;
pub mod log;
pub mod model;
pub mod multivar;
pub mod optimize;
pub mod pdf;
pub mod plot;
pub mod project;
pub mod pyscript;
pub mod quality;
pub mod report;
pub mod report_docx;
pub mod report_pdf;
pub mod rscript;
pub mod results;
pub mod rng;
pub mod sheet;
pub mod stats;
pub mod table;
pub mod uncertainty;
pub mod xlsx;
pub mod zipw;

pub use api::Engine;
