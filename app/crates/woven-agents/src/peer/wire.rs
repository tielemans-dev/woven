use super::pairing::{CLOCK_SKEW, Role, SESSION_SECONDS, now};
use serde::{Deserialize, Serialize};
use std::io;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;

pub(super) const MAX_IN_FLIGHT: usize = 8;
const MAX_FRAME: usize = 512 * 1024;
const DATA_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub device: String,
    pub profile: String,
    pub expires: u64,
    pub role: Role,
}
impl Host {
    pub fn valid(&self) -> bool {
        self.valid_at(now())
    }
    fn valid_at(&self, at: u64) -> bool {
        self.expires > at
            && self.expires <= at.saturating_add(SESSION_SECONDS + CLOCK_SKEW)
            && [&self.device, &self.profile].iter().all(|n| {
                !n.is_empty()
                    && n.chars().count() <= 64
                    && n.trim() == n.as_str()
                    && !n
                        .chars()
                        .any(|c| c.is_control() || crate::request::invisible(c))
            })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NeedsAttention,
    Completed,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub id: String,
    pub state: Status,
    pub at: u64,
}
impl Notice {
    pub fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.bytes().all(|c| c.is_ascii_hexdigit())
            && self.at > 0
            && self.at <= now().saturating_add(CLOCK_SKEW)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Frame {
    Hello {
        request: String,
        host: Host,
    },
    Ready {
        request: String,
    },
    Call {
        id: u64,
        connection: u64,
        tool: String,
        arguments: serde_json::Value,
    },
    Cancel {
        connection: u64,
    },
    Reply {
        id: u64,
        text: String,
        error: bool,
    },
    Access {
        role: Role,
    },
    Notice {
        notice: Notice,
    },
    Received {
        id: String,
    },
    Probe {},
    Available {
        status: super::worker::Availability,
    },
    Work {
        job: super::worker::Job,
    },
    Worked {
        id: String,
        result: super::worker::Outcome,
    },
    Halt {
        id: String,
    },
    Close {},
}

pub(super) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Woven peer message")
}
pub(super) async fn write(socket: &mut (impl AsyncWrite + Unpin), frame: &Frame) -> io::Result<()> {
    write_bounded(socket, frame, MAX_FRAME).await
}

pub(super) async fn write_bounded(
    socket: &mut (impl AsyncWrite + Unpin),
    frame: &impl Serialize,
    limit: usize,
) -> io::Result<()> {
    let data = serde_json::to_vec(frame).map_err(|_| invalid())?;
    if data.is_empty() || data.len() > limit {
        return Err(invalid());
    }
    timeout(DATA_TIMEOUT, async {
        socket.write_u32(data.len() as u32).await?;
        socket.write_all(&data).await?;
        socket.flush().await
    })
    .await?
}

pub(super) async fn read(socket: &mut (impl AsyncRead + Unpin)) -> io::Result<Frame> {
    read_bounded(socket, MAX_FRAME).await
}

pub(super) async fn read_bounded<T: serde::de::DeserializeOwned>(
    socket: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    let mut size = [0; 4];
    socket.read_exact(&mut size[..1]).await?;
    timeout(DATA_TIMEOUT, async {
        socket.read_exact(&mut size[1..]).await?;
        let n = u32::from_be_bytes(size) as usize;
        if !(1..=limit).contains(&n) {
            return Err(invalid());
        }
        let mut bytes = vec![0; n];
        socket.read_exact(&mut bytes).await?;
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    })
    .await?
}

pub(super) struct Inbox<T = Frame> {
    rx: mpsc::Receiver<T>,
    task: tokio::task::JoinHandle<()>,
}
impl Inbox {
    pub fn listen(stream: impl AsyncRead + Unpin + Send + 'static) -> Self {
        Self::bounded(stream, MAX_FRAME, MAX_IN_FLIGHT)
    }
}
impl<T: serde::de::DeserializeOwned + Send + 'static> Inbox<T> {
    pub fn bounded(
        mut stream: impl AsyncRead + Unpin + Send + 'static,
        limit: usize,
        count: usize,
    ) -> Self {
        let (tx, rx) = mpsc::channel(count);
        let task = tokio::spawn(async move {
            while let Ok(frame) = read_bounded(&mut stream, limit).await {
                if tx.send(frame).await.is_err() {
                    break;
                }
            }
        });
        Self { rx, task }
    }
    pub async fn next(&mut self) -> io::Result<T> {
        self.rx
            .recv()
            .await
            .ok_or_else(|| io::Error::from(io::ErrorKind::ConnectionAborted))
    }
}
impl<T> Drop for Inbox<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_clock_differences_work_without_extending_expired_sessions() {
        let h = Host {
            device: "My computer".into(),
            profile: "Work".into(),
            role: Role::Owner,
            expires: now() + SESSION_SECONDS,
        };
        assert!(h.valid_at(h.expires - SESSION_SECONDS - 10));
        assert!(!h.valid_at(h.expires - SESSION_SECONDS - CLOCK_SKEW - 1));
        assert!(!h.valid_at(h.expires));
    }
    #[tokio::test(flavor = "current_thread")]
    async fn malformed_truncated_and_overlong_messages_end_the_session() {
        for data in [
            vec![0, 0, 0, 0],
            vec![0, 0, 0, 5, 1],
            (MAX_FRAME as u32 + 1).to_be_bytes().to_vec(),
        ] {
            assert!(read(&mut data.as_slice()).await.is_err());
        }
        let bytes = br#"{"type":"close","extra":"data"}"#;
        let mut data = (bytes.len() as u32).to_be_bytes().to_vec();
        data.extend_from_slice(bytes);
        assert!(read(&mut data.as_slice()).await.is_err());
        let reply = Frame::Reply {
            id: 1,
            error: false,
            text: "x".repeat(MAX_FRAME),
        };
        assert!(write(&mut Vec::new(), &reply).await.is_err());
    }
}
