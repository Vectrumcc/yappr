//! Using another computer's model, and letting others use this one.
//!
//! One WebSocket over TLS per pair of computers. The server proves who it is
//! with a certificate whose fingerprint was in the pairing code, the client
//! with a token it got while pairing.

pub mod client;
pub mod code;
pub mod identity;
pub mod protocol;
pub mod server;
mod tls;

#[cfg(test)]
mod tests;

/// The threads all connections share.
pub fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("network")
        .enable_all()
        .build()
}
