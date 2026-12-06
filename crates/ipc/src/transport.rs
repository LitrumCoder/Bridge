use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::broadcast;
use tracing::debug;

use crate::{Frame, IPC_VERSION, MAX_IPC_FRAME, Request, Response, UiEvent};

#[cfg(windows)]
use interprocess::local_socket::{
    ListenerOptions, Name,
    tokio::{Listener, Stream},
    traits::tokio::{Listener as _, Stream as _},
};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("malformed message: {0}")]
    Codec(String),
    #[error("ipc version {theirs} is not supported (expected {IPC_VERSION}); update Bridge")]
    Version { theirs: u16 },
    #[error("message of {0} bytes is too large")]
    TooLarge(usize),
}

/// Platform default endpoint for the current user (ARCHITECTURE §2.3).
pub fn default_endpoint() -> String {
    if cfg!(windows) {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        format!("bridge-{}", sanitize(&user))
    } else if cfg!(target_os = "macos") {
        let base = std::env::var_os("HOME")
            .map(|h| {
                std::path::PathBuf::from(h)
                    .join("Library")
                    .join("Application Support")
                    .join("Bridge")
            })
            .unwrap_or_else(|| std::env::temp_dir().join("bridge"));
        base.join("ipc.sock").to_string_lossy().into_owned()
    } else {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("bridge")
            .join("ipc.sock")
            .to_string_lossy()
            .into_owned()
    }
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(windows)]
fn name(endpoint: &str) -> io::Result<Name<'_>> {
    use interprocess::local_socket::{GenericNamespaced, ToNsName};
    endpoint.to_ns_name::<GenericNamespaced>()
}

async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(
    w: &mut W,
    id: u64,
    body: T,
) -> Result<(), IpcError> {
    let bytes = postcard::to_allocvec(&Frame {
        version: IPC_VERSION,
        id,
        body,
    })
    .map_err(|e| IpcError::Codec(e.to_string()))?;
    let len = u32::try_from(bytes.len()).map_err(|_| IpcError::TooLarge(bytes.len()))?;
    w.write_all(&len.to_le_bytes()).await?;
    w.write_all(&bytes).await?;
    w.flush().await?;
    Ok(())
}

/// `Ok(None)` on a clean end of stream.
async fn read_frame<R: AsyncRead + Unpin, T: DeserializeOwned>(
    r: &mut R,
) -> Result<Option<Frame<T>>, IpcError> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_IPC_FRAME {
        return Err(IpcError::TooLarge(len));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    // Peek at the version before decoding the body, so old clients get a clear error.
    let version: u16 = postcard::take_from_bytes(&buf)
        .map(|(v, _)| v)
        .map_err(|e| IpcError::Codec(e.to_string()))?;
    if version != IPC_VERSION {
        return Err(IpcError::Version { theirs: version });
    }
    postcard::from_bytes(&buf)
        .map(Some)
        .map_err(|e| IpcError::Codec(e.to_string()))
}

pub type IpcHandler =
    Arc<dyn Fn(Request) -> Pin<Box<dyn Future<Output = Response> + Send>> + Send + Sync>;

pub struct IpcServer {
    #[cfg(windows)]
    listener: Listener,
    #[cfg(unix)]
    listener: UnixListener,
}

impl IpcServer {
    pub fn bind(endpoint: &str) -> Result<Self, IpcError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = std::path::Path::new(endpoint);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            }
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            let listener = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self { listener })
        }
        #[cfg(windows)]
        {
            use interprocess::os::windows::local_socket::ListenerOptionsExt;
            use interprocess::os::windows::security_descriptor::SecurityDescriptor;
            let options = ListenerOptions::new()
                .name(name(endpoint)?)
                .reclaim_name(true)
                .try_overwrite(true);
            // Protected DACL: full access for SYSTEM and the pipe's owner only.
            let sddl = widestring::U16CString::from_str("D:P(A;;GA;;;SY)(A;;GA;;;OW)")
                .map_err(|e| IpcError::Codec(e.to_string()))?;
            let options = options.security_descriptor(SecurityDescriptor::deserialize(&sddl)?);
            Ok(Self {
                listener: options.create_tokio()?,
            })
        }
    }

    /// Serves clients until the task is dropped; each client gets its own task.
    pub async fn serve(self, handler: IpcHandler) {
        let (tx, _) = broadcast::channel(1);
        self.serve_with_events(handler, tx).await;
    }

    /// Serves clients and pushes live [`UiEvent`]s to clients that issue [`Request::Subscribe`].
    pub async fn serve_with_events(self, handler: IpcHandler, events: broadcast::Sender<UiEvent>) {
        loop {
            match self.listener.accept().await {
                #[cfg(unix)]
                Ok((stream, _addr)) => {
                    if let Err(reason) = verify_peer_uid(&stream) {
                        tracing::warn!("rejected unix ipc client: {reason}");
                        continue;
                    }
                    let handler = handler.clone();
                    let events = events.clone();
                    tokio::spawn(async move {
                        if let Err(e) = serve_client(stream, handler, events).await {
                            debug!("ipc client: {e}");
                        }
                    });
                }
                #[cfg(windows)]
                Ok(stream) => {
                    let handler = handler.clone();
                    let events = events.clone();
                    tokio::spawn(async move {
                        if let Err(e) = serve_client(stream, handler, events).await {
                            debug!("ipc client: {e}");
                        }
                    });
                }
                Err(e) => {
                    debug!("ipc accept failed: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    }
}

#[cfg(unix)]
fn verify_peer_uid(stream: &UnixStream) -> io::Result<()> {
    let cred = stream.peer_cred()?;
    // SAFETY: `geteuid()` has no preconditions and always succeeds.
    let my_uid = unsafe { libc::geteuid() };
    if cred.uid() != my_uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("peer uid {} != current uid {my_uid}", cred.uid()),
        ));
    }
    Ok(())
}

async fn serve_client<S>(
    mut stream: S,
    handler: IpcHandler,
    events: broadcast::Sender<UiEvent>,
) -> Result<(), IpcError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    loop {
        let frame = match read_frame::<_, Request>(&mut stream).await {
            Ok(Some(f)) => f,
            Ok(None) => return Ok(()),
            Err(IpcError::Version { theirs }) => {
                let msg =
                    format!("ipc version {theirs} is not supported; daemon speaks {IPC_VERSION}");
                write_frame(&mut stream, 0, Response::Error(msg)).await?;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        if frame.body == Request::Subscribe {
            write_frame(&mut stream, frame.id, Response::Subscribed).await?;
            let mut rx = events.subscribe();
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        write_frame(&mut stream, 0, Response::Event(ev)).await?;
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        debug!(skipped, "ipc subscriber lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
        let response = handler(frame.body).await;
        write_frame(&mut stream, frame.id, response).await?;
    }
}

#[cfg(windows)]
type ClientStream = Stream;
#[cfg(unix)]
type ClientStream = UnixStream;

pub struct IpcClient {
    stream: ClientStream,
    next_id: u64,
}

pub struct IpcSubscription {
    stream: ClientStream,
}

impl IpcClient {
    pub async fn connect(endpoint: &str) -> Result<Self, IpcError> {
        #[cfg(windows)]
        let stream = Stream::connect(name(endpoint)?).await?;
        #[cfg(unix)]
        let stream = UnixStream::connect(endpoint).await?;
        Ok(Self { stream, next_id: 1 })
    }

    pub async fn request(&mut self, request: Request) -> Result<Response, IpcError> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(&mut self.stream, id, request).await?;
        match read_frame::<_, Response>(&mut self.stream).await? {
            Some(f) if f.id == id || f.id == 0 => Ok(f.body),
            Some(_) => Err(IpcError::Codec("response id mismatch".into())),
            None => Err(IpcError::Io(io::ErrorKind::UnexpectedEof.into())),
        }
    }

    /// Turns this connection into a live event stream.
    pub async fn subscribe(mut self) -> Result<IpcSubscription, IpcError> {
        let reply = self.request(Request::Subscribe).await?;
        match reply {
            Response::Subscribed => Ok(IpcSubscription {
                stream: self.stream,
            }),
            Response::Error(e) => Err(IpcError::Codec(e)),
            other => Err(IpcError::Codec(format!(
                "unexpected subscribe reply: {other:?}"
            ))),
        }
    }
}

impl IpcSubscription {
    pub async fn next(&mut self) -> Result<Option<UiEvent>, IpcError> {
        match read_frame::<_, Response>(&mut self.stream).await? {
            Some(f) => match f.body {
                Response::Event(ev) => Ok(Some(ev)),
                Response::Error(e) => Err(IpcError::Codec(e)),
                other => Err(IpcError::Codec(format!(
                    "unexpected event frame: {other:?}"
                ))),
            },
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_roundtrip_and_reject_oversize_and_foreign_version() {
        let (mut a, mut b) = tokio::io::duplex(1 << 16);
        write_frame(&mut a, 7, Request::Status).await.unwrap();
        let f: Frame<Request> = read_frame(&mut b).await.unwrap().unwrap();
        assert_eq!((f.id, f.body), (7, Request::Status));

        a.write_all(&(MAX_IPC_FRAME as u32 + 1).to_le_bytes())
            .await
            .unwrap();
        assert!(matches!(
            read_frame::<_, Request>(&mut b).await,
            Err(IpcError::TooLarge(_))
        ));

        let (mut a, mut b) = tokio::io::duplex(1 << 16);
        let bytes = postcard::to_allocvec(&Frame {
            version: 99u16,
            id: 1,
            body: Request::Status,
        })
        .unwrap();
        a.write_all(&(bytes.len() as u32).to_le_bytes())
            .await
            .unwrap();
        a.write_all(&bytes).await.unwrap();
        assert!(matches!(
            read_frame::<_, Request>(&mut b).await,
            Err(IpcError::Version { theirs: 99 })
        ));

        drop(a);
        let (a, mut b) = tokio::io::duplex(16);
        drop(a);
        assert!(read_frame::<_, Request>(&mut b).await.unwrap().is_none());
    }

    #[test]
    fn endpoint_names_are_sanitised() {
        assert_eq!(sanitize("Ив ан\\x"), "______x");
        assert_eq!(sanitize("alice-pc_1"), "alice-pc_1");
        assert!(!default_endpoint().is_empty());
    }
}
