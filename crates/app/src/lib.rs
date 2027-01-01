// SPDX-License-Identifier: GPL-2.0-or-later
//! Circles (spec 001): the window in which a person adds someone and sends doodles and files. It only
//! shows what the service says (docs/service.md) and sends what the person does.
//!
//! `state` is what the service tells, `link` the socket, `model` what the person sees and does,
//! `screens` lays a page out as a scene (`ui`), `paint` draws it with the GlassineOS UI library,
//! `doodle` is the drawing itself, `ink` what an e-ink panel is told about
//! drawing, `pick` the files to choose from, `pictures` the 64 pictures two people compare, `text` the
//! words in the device's language, and `wl` is the Wayland window.

#[macro_use]
pub mod text;

pub mod doodle;
pub mod edit;
pub mod ink;
pub mod link;
pub mod model;
pub mod paint;
pub mod pick;
pub mod pictures;
pub mod pictures_data;
pub mod screens;
pub mod state;
pub mod ui;
pub mod wl;
