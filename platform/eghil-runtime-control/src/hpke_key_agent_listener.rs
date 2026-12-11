//! KF23 mandatory-mTLS HTTP/1.1 listener for the protected key-agent service.
//!
//! The listener owns the TLS accept boundary. It obtains the authenticated
//! client leaf certificate from rustls (never from HTTP headers), hashes its
//! DER bytes, resolves that digest to an enrolled host identity, and only then
//! constructs `AuthenticatedKeyAgentPeer`. The resolver must use the live
//! credential lifecycle state; a revoked/retired certificate must not resolve.
//!
//! This is a transport adapter, not an HPKE implementation or HSM provider.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{ACCEPT, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use eghil_foundation::BoxFuture;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_rustls::{server::TlsStream, TlsAcceptor};

use crate::hpke_key_agent_server::{
    ArtifactKeyAgentService, AuthenticatedKeyAgentPeer, KeyAgentOpenRequestV1,
    KeyAgentPeerIdentityResolver, KeyAgentServiceError, KF23_KEY_AGENT_DEK_BYTES,
};

const ROUTE: &str = "/v1/hpke/open";
const REQUEST_MEDIA_TYPE: &str = "application/json";
const RESPONSE_MEDIA_TYPE: &str = "application/vnd.kelson.kf23.dek";
const MAX_REQUEST_BYTES: usize = 32 * 1024;
const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_HEADER_COUNT: usize = 32;
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_BODY_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(30);

/// DER-only TLS configuration. Certificate/key material must be obtained from
/// the deployment certificate manager. `PrivateKeyDer` is consumed by rustls;
/// production deployments should use an HSM-backed signing implementation
/// where supported rather than loading long-lived private keys into process RAM.
pub struct KeyAgentMtlsTlsConfig {
    pub server_certificate_chain: Vec<CertificateDer<'static>>,
    pub server_private_key: PrivateKeyDer<'static>,
    pub client_ca_roots: Vec<CertificateDer<'static>>,
}

impl std::fmt::Debug for KeyAgentMtlsTlsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyAgentMtlsTlsConfig")
            .field(
                "server_certificate_count",
                &self.server_certificate_chain.len(),
            )
            .field("server_private_key", &"[REDACTED]")
            .field("client_ca_root_count", &self.client_ca_roots.len())
            .finish()
    }
}

/// Resource limits for the listener. There is deliberately no configurable
/// request-size increase: the wire contract is fixed at 32 KiB.
#[derive(Clone, Debug)]
pub struct KeyAgentMtlsListenerConfig {
    pub max_concurrent_connections: usize,
}

impl Default for KeyAgentMtlsListenerConfig {
    fn default() -> Self {
        Self {
            max_concurrent_connections: 128,
        }
    }
}

impl KeyAgentMtlsListenerConfig {
    fn validate(&self) -> Result<(), KeyAgentServiceError> {
        if !(1..=4096).contains(&self.max_concurrent_connections) {
            return Err(KeyAgentServiceError::ConfigurationInvalid);
        }
        Ok(())
    }
}

/// Bind the mandatory-mTLS listener and return its actual address plus a
/// supervised task. The shutdown future stops acceptance, then waits for
/// in-flight connection tasks to finish (bounded by each connection timeout).
pub async fn spawn_key_agent_mtls_listener<F>(
    address: SocketAddr,
    tls: KeyAgentMtlsTlsConfig,
    config: KeyAgentMtlsListenerConfig,
    service: Arc<ArtifactKeyAgentService>,
    peer_resolver: Arc<dyn KeyAgentPeerIdentityResolver>,
    shutdown: F,
) -> Result<
    (
        SocketAddr,
        tokio::task::JoinHandle<Result<(), KeyAgentServiceError>>,
    ),
    KeyAgentServiceError,
>
where
    F: Future<Output = ()> + Send + 'static,
{
    config.validate()?;
    let tls_config = build_mandatory_mtls_server_config(tls)?;
    let acceptor = TlsAcceptor::from(Arc::new(tls_config));
    let listener = TcpListener::bind(address)
        .await
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
    let bound_address = listener
        .local_addr()
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
    let permits = Arc::new(Semaphore::new(config.max_concurrent_connections));

    let task = tokio::spawn(async move {
        let mut connections = JoinSet::new();
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                _ = &mut shutdown => break,
                accepted = listener.accept() => {
                    let (socket, _) = accepted
                        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
                    let permit = match permits.clone().try_acquire_owned() {
                        Ok(permit) => permit,
                        Err(_) => {
                            // Saturation is fail-closed: close the new socket.
                            drop(socket);
                            continue;
                        }
                    };
                    let acceptor = acceptor.clone();
                    let service = service.clone();
                    let peer_resolver = peer_resolver.clone();
                    connections.spawn(async move {
                        let _permit = permit;
                        serve_connection(socket, acceptor, service, peer_resolver).await
                    });
                }
                Some(joined) = connections.join_next(), if !connections.is_empty() => {
                    match joined {
                        Ok(Ok(())) => {}
                        Ok(Err(_)) => {}
                        Err(_) => {}
                    }
                }
            }
        }

        while let Some(joined) = connections.join_next().await {
            match joined {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {}
                Err(_) => {}
            }
        }
        Ok(())
    });

    Ok((bound_address, task))
}

fn build_mandatory_mtls_server_config(
    tls: KeyAgentMtlsTlsConfig,
) -> Result<ServerConfig, KeyAgentServiceError> {
    if tls.server_certificate_chain.is_empty()
        || tls.server_certificate_chain.len() > 8
        || tls.client_ca_roots.is_empty()
        || tls.client_ca_roots.len() > 32
    {
        return Err(KeyAgentServiceError::ConfigurationInvalid);
    }

    let mut roots = RootCertStore::empty();
    for root in tls.client_ca_roots {
        roots
            .add(root)
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
    }
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;

    ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_client_cert_verifier(verifier)
        .with_single_cert(tls.server_certificate_chain, tls.server_private_key)
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)
}

async fn serve_connection(
    socket: TcpStream,
    acceptor: TlsAcceptor,
    service: Arc<ArtifactKeyAgentService>,
    peer_resolver: Arc<dyn KeyAgentPeerIdentityResolver>,
) -> Result<(), KeyAgentServiceError> {
    let tls_stream = timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(socket))
        .await
        .map_err(|_| KeyAgentServiceError::UnauthenticatedPeer)?
        .map_err(|_| KeyAgentServiceError::UnauthenticatedPeer)?;

    let peer = authenticated_peer(&tls_stream, peer_resolver.as_ref()).await?;
    let handler = service_fn(move |request| {
        let service = service.clone();
        let peer = peer.clone();
        async move { handle_request(request, service, peer).await }
    });

    let mut http_builder = hyper::server::conn::http1::Builder::new();
    http_builder.keep_alive(false);
    let connection = http_builder.serve_connection(TokioIo::new(tls_stream), handler);

    timeout(CONNECTION_TIMEOUT, connection)
        .await
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?
        .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)
}

async fn authenticated_peer(
    tls_stream: &TlsStream<TcpStream>,
    resolver: &dyn KeyAgentPeerIdentityResolver,
) -> Result<AuthenticatedKeyAgentPeer, KeyAgentServiceError> {
    let (_, connection) = tls_stream.get_ref();
    let certificates = connection
        .peer_certificates()
        .ok_or(KeyAgentServiceError::UnauthenticatedPeer)?;
    let leaf = certificates
        .first()
        .ok_or(KeyAgentServiceError::UnauthenticatedPeer)?;
    let certificate_digest = hex_sha256(leaf.as_ref());
    let identity = resolver.resolve_active_host(&certificate_digest).await?;
    AuthenticatedKeyAgentPeer::from_verified_mtls(certificate_digest, identity)
}

async fn handle_request(
    request: Request<Incoming>,
    service: Arc<ArtifactKeyAgentService>,
    peer: AuthenticatedKeyAgentPeer,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let result = handle_request_inner(request, service, peer).await;
    Ok(match result {
        Ok(response) => response,
        Err(status) => empty_response(status),
    })
}

async fn handle_request_inner(
    request: Request<Incoming>,
    service: Arc<ArtifactKeyAgentService>,
    peer: AuthenticatedKeyAgentPeer,
) -> Result<Response<Full<Bytes>>, StatusCode> {
    if request.method() != Method::POST
        || request.uri().path() != ROUTE
        || request.uri().query().is_some()
        || request.version() != hyper::Version::HTTP_11
    {
        return Err(StatusCode::NOT_FOUND);
    }

    let headers = request.headers();
    let header_bytes = headers.iter().fold(0usize, |total, (name, value)| {
        total
            .saturating_add(name.as_str().len())
            .saturating_add(value.as_bytes().len())
            .saturating_add(4)
    });
    if headers.len() > MAX_HEADER_COUNT || header_bytes > MAX_HEADER_BYTES {
        return Err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
    }
    if headers.get_all("x-kf23-grant-id").iter().count() != 1
        || headers.get_all(CONTENT_LENGTH).iter().count() != 1
        || headers.get_all(CONTENT_TYPE).iter().count() != 1
        || headers.get_all(ACCEPT).iter().count() != 1
        || headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()) != Some(REQUEST_MEDIA_TYPE)
        || headers.get(ACCEPT).and_then(|v| v.to_str().ok()) != Some(RESPONSE_MEDIA_TYPE)
        || headers.contains_key(hyper::header::CONTENT_ENCODING)
        || headers.contains_key(hyper::header::TRANSFER_ENCODING)
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let declared_length = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        .ok_or(StatusCode::LENGTH_REQUIRED)?;
    if declared_length == 0 || declared_length > MAX_REQUEST_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let grant_id = headers
        .get("x-kf23-grant-id")
        .and_then(|value| value.to_str().ok())
        .ok_or(StatusCode::BAD_REQUEST)?
        .to_owned();

    let body = timeout(
        REQUEST_BODY_TIMEOUT,
        Limited::new(request.into_body(), MAX_REQUEST_BYTES).collect(),
    )
    .await
    .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?
    .to_bytes();
    if body.len() != declared_length {
        return Err(StatusCode::BAD_REQUEST);
    }

    let request_dto: KeyAgentOpenRequestV1 =
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let envelope_digest = request_dto.envelope_sha256.clone();
    let opened = service
        .open_json(&peer, &grant_id, &body)
        .await
        .map_err(map_service_error)?;

    // Hyper's Bytes body necessarily owns a transport copy until the write
    // completes. The source KeyAgentOpenResult is zeroized on drop; this
    // transient response buffer is never formatted, logged or cloned.
    let response_bytes = Bytes::copy_from_slice(opened.as_bytes());
    let mut response = Response::new(Full::new(response_bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        RESPONSE_MEDIA_TYPE.parse().expect("static header"),
    );
    headers.insert(
        CONTENT_LENGTH,
        KF23_KEY_AGENT_DEK_BYTES
            .to_string()
            .parse()
            .expect("static length"),
    );
    headers.insert(CONNECTION, "close".parse().expect("static header"));
    headers.insert("cache-control", "no-store".parse().expect("static header"));
    headers.insert("pragma", "no-cache".parse().expect("static header"));
    headers.insert(
        "x-kf23-grant-id",
        grant_id.parse().map_err(|_| StatusCode::BAD_REQUEST)?,
    );
    headers.insert(
        "x-kf23-envelope-sha256",
        envelope_digest
            .parse()
            .map_err(|_| StatusCode::BAD_REQUEST)?,
    );
    Ok(response)
}

fn map_service_error(error: KeyAgentServiceError) -> StatusCode {
    match error {
        KeyAgentServiceError::MalformedRequest => StatusCode::BAD_REQUEST,
        KeyAgentServiceError::UnauthenticatedPeer => StatusCode::UNAUTHORIZED,
        KeyAgentServiceError::CapabilityRejected
        | KeyAgentServiceError::BindingRejected
        | KeyAgentServiceError::ReplayOrFenceRejected
        | KeyAgentServiceError::HpkeRejected => StatusCode::FORBIDDEN,
        KeyAgentServiceError::ConfigurationInvalid
        | KeyAgentServiceError::ClockUnavailable
        | KeyAgentServiceError::AuditUnavailable
        | KeyAgentServiceError::InvalidLifecycleCommand
        | KeyAgentServiceError::LifecycleConflict => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn empty_response(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONNECTION, "close".parse().expect("static header"));
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().expect("static header"));
    response
        .headers_mut()
        .insert("pragma", "no-cache".parse().expect("static header"));
    response
}

fn hex_sha256(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listener_rejects_zero_or_excessive_connection_budgets() {
        assert_eq!(
            KeyAgentMtlsListenerConfig {
                max_concurrent_connections: 0
            }
            .validate(),
            Err(KeyAgentServiceError::ConfigurationInvalid)
        );
        assert_eq!(
            KeyAgentMtlsListenerConfig {
                max_concurrent_connections: 4097
            }
            .validate(),
            Err(KeyAgentServiceError::ConfigurationInvalid)
        );
        assert!(KeyAgentMtlsListenerConfig {
            max_concurrent_connections: 128
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn listener_rejects_missing_server_identity_or_client_ca() {
        let key =
            PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(Vec::<u8>::new()));
        let missing_server = KeyAgentMtlsTlsConfig {
            server_certificate_chain: Vec::new(),
            server_private_key: key,
            client_ca_roots: vec![CertificateDer::from(vec![1, 2, 3])],
        };
        assert_eq!(
            build_mandatory_mtls_server_config(missing_server).err(),
            Some(KeyAgentServiceError::ConfigurationInvalid)
        );

        let key =
            PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(Vec::<u8>::new()));
        let missing_client_ca = KeyAgentMtlsTlsConfig {
            server_certificate_chain: vec![CertificateDer::from(vec![1, 2, 3])],
            server_private_key: key,
            client_ca_roots: Vec::new(),
        };
        assert_eq!(
            build_mandatory_mtls_server_config(missing_client_ca).err(),
            Some(KeyAgentServiceError::ConfigurationInvalid)
        );
    }

    #[test]
    fn certificate_fingerprint_is_lowercase_sha256() {
        assert_eq!(
            hex_sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
