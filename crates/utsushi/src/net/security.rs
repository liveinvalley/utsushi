//! How the clients of a listener authenticate (ADR-012, ADR-022).

use std::fmt;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use utsushi_rfb::handshake::x509plain::MAX_CREDENTIAL;

/// A listener offers one security type only: a client that could choose could
/// also be led to the weaker one.
#[derive(Clone)]
pub enum Security {
    /// VNC Authentication, without encryption.
    Vnc {
        /// Only its first 8 bytes count.
        password: Vec<u8>,
    },
    /// TLS with a certificate, and in it a user name and a password.
    X509Plain(X509Plain),
}

#[derive(Clone)]
pub struct X509Plain {
    pub(crate) username: Vec<u8>,
    pub(crate) password: Vec<u8>,
    pub(crate) tls: Arc<rustls::ServerConfig>,
}

impl X509Plain {
    /// `certificate` holds the certificate of the server and those that lead to
    /// its CA, in this order, and `private_key` its key: both PEM. `Err` names the
    /// key of the configuration file, and holds nothing of the contents.
    pub fn new(
        username: Vec<u8>,
        password: Vec<u8>,
        certificate: &[u8],
        private_key: &[u8],
    ) -> Result<Self, String> {
        for (key, text) in [("username", &username), ("password_file", &password)] {
            if text.is_empty() {
                return Err(format!("{key}: must not be empty"));
            }
            if text.len() > MAX_CREDENTIAL {
                return Err(format!("{key}: more than {MAX_CREDENTIAL} bytes"));
            }
        }
        let certificates = CertificateDer::pem_slice_iter(certificate)
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .filter(|list| !list.is_empty())
            .ok_or("certificate_file: holds no certificate in PEM form")?;
        let private_key = PrivateKeyDer::from_pem_slice(private_key)
            .map_err(|_| "private_key_file: holds no unencrypted private key in PEM form")?;
        // Named here: a default for the process could be set by other code.
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS: {e}"))?
            .with_no_client_auth()
            .with_single_cert(certificates, private_key)
            .map_err(|e| match e {
                rustls::Error::InconsistentKeys(_) => {
                    "private_key_file: not the key of the certificate"
                }
                _ => "certificate_file, private_key_file: cannot be used for TLS",
            })?;
        Ok(Self {
            username,
            password,
            tls: Arc::new(tls),
        })
    }
}

/// Without the user name and the password.
impl fmt::Debug for Security {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Vnc { .. } => "Vnc",
            Self::X509Plain(_) => "X509Plain",
        })
    }
}
