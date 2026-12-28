mod catalog;
#[cfg(unix)]
pub(crate) mod credentials;
mod deletion;
mod details;
pub mod discovery;
mod health;
pub mod http;
mod imports;
mod library;
pub mod model;
mod native;
mod plex;
mod requests;
mod scans;
pub mod service;
pub mod store;
mod supervisor;
pub mod upstream;

#[cfg(test)]
mod tests;
