use std::io::{Read, Write};

use base64::engine::general_purpose::STANDARD_NO_PAD;
use rustls::{
    AlertDescription, ClientConnection, Connection, HandshakeKind, PeerIncompatible,
    ProtocolVersion, RootCertStore, ServerConnection,
};

use super::*;

struct Outcome {
    client: Connection,
    server: Connection,
    client_error: Option<Error>,
    server_error: Option<Error>,
}

fn send(from: &mut Connection, to: &mut Connection) -> bool {
    let mut bytes = Vec::new();
    while from.wants_write() {
        if from.write_tls(&mut bytes).unwrap_or(0) == 0 {
            break;
        }
    }
    let mut rest = bytes.as_slice();
    while !rest.is_empty() {
        if to.read_tls(&mut rest).unwrap_or(0) == 0 {
            break;
        }
    }
    !bytes.is_empty()
}

fn shake(client: Arc<ClientConfig>, server: Arc<ServerConfig>) -> Outcome {
    let name = ServerName::try_from(SERVER_NAME).unwrap();
    let mut out = Outcome {
        client: Connection::Client(ClientConnection::new(client, name).unwrap()),
        server: Connection::Server(ServerConnection::new(server).unwrap()),
        client_error: None,
        server_error: None,
    };
    for _ in 0..16 {
        let up = send(&mut out.client, &mut out.server);
        if out.server_error.is_none() {
            out.server_error = out.server.process_new_packets().err();
        }
        let down = send(&mut out.server, &mut out.client);
        if out.client_error.is_none() {
            out.client_error = out.client.process_new_packets().err();
        }
        if !up && !down {
            break;
        }
    }
    out
}

fn pair() -> (Identity, Identity) {
    (Identity::generate().unwrap(), Identity::generate().unwrap())
}

fn rejected_alert(error: &Option<Error>) -> bool {
    matches!(error, Some(Error::AlertReceived(_)))
}

#[test]
fn pins_are_canonical_url_safe_ed25519_keys() {
    let (a, b) = pair();
    assert_eq!(a.pin().len(), 43);
    assert!(valid_pin(&a.pin()));
    assert_ne!(a.pin(), b.pin());
    assert_eq!(a.clone().pin(), a.pin());
    assert_eq!(
        a.0.key.cert[0].as_ref(),
        pinned_spki(&a.pin()).unwrap().as_slice()
    );
}

#[test]
fn debug_shows_only_the_pin() {
    let a = Identity::generate().unwrap();
    assert_eq!(
        format!("{a:?}"),
        format!("Identity {{ pin: {:?}, .. }}", a.pin())
    );
}

#[test]
fn malformed_pins_are_rejected() {
    let a = Identity::generate().unwrap();
    let pin = a.pin();
    let zero = "A".repeat(43);
    assert!(valid_pin(&zero));
    let bad = [
        String::new(),
        format!("{pin}="),
        format!("{pin} "),
        pin[..42].to_string(),
        format!("{pin}A"),
        "A".repeat(44),
        format!("{}B", "A".repeat(42)),
        STANDARD_NO_PAD.encode([0xfb; 32]),
        URL_SAFE_NO_PAD.encode([7u8; 31]),
        URL_SAFE_NO_PAD.encode([7u8; 33]),
        URL_SAFE_NO_PAD.encode(pinned_spki(&pin).unwrap()),
        "not a pin".to_string(),
    ];
    for pin in &bad {
        assert!(!valid_pin(pin), "{pin:?}");
        assert_eq!(
            client(&a, pin).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            server(&a, pin).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

#[test]
fn own_pin_is_not_a_peer() {
    let a = Identity::generate().unwrap();
    assert_eq!(
        client(&a, &a.pin()).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        server(&a, &a.pin()).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}

#[test]
fn matching_pins_authenticate_both_sides() {
    let (a, b) = pair();
    let mut out = shake(client(&a, &b.pin()).unwrap(), server(&b, &a.pin()).unwrap());
    assert!(out.client_error.is_none(), "{:?}", out.client_error);
    assert!(out.server_error.is_none(), "{:?}", out.server_error);
    for side in [&out.client, &out.server] {
        assert!(!side.is_handshaking());
        assert_eq!(side.alpn_protocol(), Some(ALPN));
        assert_eq!(side.protocol_version(), Some(ProtocolVersion::TLSv1_3));
        assert_eq!(side.handshake_kind(), Some(HandshakeKind::Full));
    }
    let seen = |side: &Connection| side.peer_certificates().unwrap().to_vec();
    assert_eq!(
        seen(&out.server),
        vec![CertificateDer::from(pinned_spki(&a.pin()).unwrap())]
    );
    assert_eq!(
        seen(&out.client),
        vec![CertificateDer::from(pinned_spki(&b.pin()).unwrap())]
    );

    out.client.writer().write_all(b"hello").unwrap();
    send(&mut out.client, &mut out.server);
    out.server.process_new_packets().unwrap();
    let mut got = [0; 5];
    out.server.reader().read_exact(&mut got).unwrap();
    assert_eq!(&got, b"hello");
}

#[test]
fn client_rejects_unexpected_server_key() {
    let (a, b) = pair();
    let stranger = Identity::generate().unwrap();
    let out = shake(
        client(&a, &b.pin()).unwrap(),
        server(&stranger, &a.pin()).unwrap(),
    );
    assert_eq!(
        out.client_error,
        Some(Error::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure
        ))
    );
    assert!(rejected_alert(&out.server_error), "{:?}", out.server_error);
}

#[test]
fn server_rejects_unexpected_client_key() {
    let (a, b) = pair();
    let stranger = Identity::generate().unwrap();
    let out = shake(
        client(&stranger, &b.pin()).unwrap(),
        server(&b, &a.pin()).unwrap(),
    );
    assert_eq!(
        out.server_error,
        Some(Error::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure
        ))
    );
    assert!(rejected_alert(&out.client_error), "{:?}", out.client_error);
    assert!(out.server.is_handshaking());
}

#[test]
fn server_rejects_client_without_identity() {
    let (a, b) = pair();
    let anonymous = ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned::new(&a, &b.pin()).unwrap()))
        .with_no_client_auth();
    let out = shake(Arc::new(anonymous), server(&b, &a.pin()).unwrap());
    assert_eq!(
        out.server_error,
        Some(Error::PeerIncompatible(
            PeerIncompatible::IncorrectCertificateTypeExtension
        ))
    );
    assert_eq!(
        out.client_error,
        Some(Error::AlertReceived(AlertDescription::HandshakeFailure))
    );
}

#[test]
fn server_refuses_x509_clients() {
    let (a, b) = pair();
    let x509 = ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    let out = shake(Arc::new(x509), server(&b, &a.pin()).unwrap());
    assert_eq!(
        out.server_error,
        Some(Error::PeerIncompatible(
            PeerIncompatible::IncorrectCertificateTypeExtension
        ))
    );
    assert!(out.client_error.is_some());
}

#[test]
fn sessions_never_resume() {
    let (a, b) = pair();
    let config = client(&a, &b.pin()).unwrap();
    let listener = server(&b, &a.pin()).unwrap();
    assert_eq!(listener.send_tls13_tickets, 0);
    assert_eq!(listener.max_early_data_size, 0);
    assert!(!config.enable_early_data);
    for _ in 0..2 {
        let out = shake(config.clone(), listener.clone());
        assert!(out.client_error.is_none() && out.server_error.is_none());
        assert_eq!(out.client.handshake_kind(), Some(HandshakeKind::Full));
    }
}
