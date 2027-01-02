//! Speech to text on this device, with transcribe.cpp.

#[cfg(feature = "native")]
mod local;
#[cfg(feature = "native")]
mod native;
pub mod segments;

#[cfg(feature = "native")]
pub use local::LocalEngine;
#[cfg(feature = "native")]
pub use native::*;

pub use yappr_link::request::CancelToken;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("cancelled")]
    Cancelled,
    #[error("there isn't enough memory for this model")]
    OutOfMemory,
    #[error("the model file can't be used: {0}")]
    BadModel(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Processor {
    Cpu,
    Gpu,
}
