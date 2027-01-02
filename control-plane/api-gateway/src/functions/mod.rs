pub mod dispatch;
pub mod history;
pub mod jobs;
pub mod listener;
pub mod metrics;
pub mod nodes;
pub mod quota;
pub mod request;
pub mod rotation;
pub mod schedules;
pub mod source;
mod spec;
mod warm;

pub use warm::spawn as spawn_warmer;

const INVOKER_VARIABLE: &str = "CSFX_FUNCTION_INVOKER_URL";

pub fn invoker_url() -> Option<String> {
    std::env::var(INVOKER_VARIABLE)
        .ok()
        .filter(|value| !value.is_empty())
}

pub fn invoker_port() -> Option<u16> {
    reqwest::Url::parse(&invoker_url()?)
        .ok()?
        .port_or_known_default()
}
