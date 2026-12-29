pub mod app;
pub mod archive;
pub mod backup;
pub mod bitmap;
pub mod catalog;
#[cfg(not(target_os = "android"))]
pub mod desktop;
pub mod icon;
#[cfg(target_os = "android")]
mod ime;
pub mod lang;
pub mod library;
pub mod loader;
pub mod names;
pub mod paint;
#[cfg(not(target_os = "android"))]
pub mod pinch;
pub mod reader;
pub mod shelf;
pub mod source;
pub mod stats;
pub mod store;
pub mod update;
pub mod web;
#[cfg(target_os = "android")]
mod ui;
