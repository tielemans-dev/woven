mod command;
mod companion;
mod link;
pub mod message;
mod pairing;
mod registry;
pub mod tls;
mod wire;
mod worker;
mod worker_model;
pub use worker_model::output_budget as worker_output_budget;
pub fn valid_prompt(text: &str) -> bool {
    !text.trim().is_empty() && worker_model::clean(text, worker_model::INPUT)
}
fn configure(socket: &tokio::net::TcpStream) -> std::io::Result<()> {
    use std::time::Duration;
    socket.set_nodelay(true)?;
    let policy = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(90))
        .with_interval(Duration::from_secs(15));
    socket2::SockRef::from(socket).set_tcp_keepalive(&policy)
}

pub use command::run;
pub use link::{Event, Link};
pub use pairing::{Offer, Pairing, Purpose, Role, SESSION_SECONDS, now};
pub use wire::{Host, Notice, Status};
pub use worker::{Availability, Permit};
#[cfg(test)]
mod tests;
