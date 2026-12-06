//! PEM decoding for the NUL0 mutual TLS configuration.
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use std::io;

pub(super) fn parse_pem_cert(pem: &[u8]) -> io::Result<CertificateDer<'static>> {
    parse_pem_cert_chain(pem)?
        .into_iter()
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "empty PEM cert"))
}

pub(super) fn parse_pem_cert_chain(pem: &[u8]) -> io::Result<Vec<CertificateDer<'static>>> {
    let certs = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("PEM cert chain: {e}")))?;
    if certs.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "empty PEM cert chain",
        ));
    }
    Ok(certs)
}

pub(super) fn parse_pem_key(pem: &[u8]) -> io::Result<PrivateKeyDer<'static>> {
    PrivateKeyDer::from_pem_slice(pem)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("PEM key: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    // These are decoder-level fixtures, not valid X.509 identities or keys.
    // TLS certificate/key verification remains in rustls.
    const CERTS: &[u8] = b"-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\nBAUG\n-----END CERTIFICATE-----\n";
    const BAD: &[u8] = b"-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----\n";

    #[test]
    fn certificate_chain_preserves_order_and_first_certificate_identity() {
        let certs = parse_pem_cert_chain(CERTS).unwrap();
        assert_eq!(certs.len(), 2);
        assert_eq!(certs[0].as_ref(), &[1, 2, 3]);
        assert_eq!(certs[1].as_ref(), &[4, 5, 6]);
        assert_eq!(parse_pem_cert(CERTS).unwrap(), certs[0]);
    }

    #[test]
    fn malformed_or_empty_certificate_material_fails_closed() {
        assert!(parse_pem_cert_chain(b"").is_err());
        assert!(parse_pem_cert(BAD).is_err());
        let mut mixed = CERTS.to_vec();
        mixed.extend_from_slice(BAD);
        assert!(parse_pem_cert(&mixed).is_err());
    }

    #[test]
    fn supported_key_encodings_and_missing_keys() {
        for label in ["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"] {
            let pem = format!("-----BEGIN {label}-----\nAQID\n-----END {label}-----\n");
            let key = parse_pem_key(pem.as_bytes()).unwrap();
            assert_eq!(key.secret_der(), &[1, 2, 3]);
            assert!(matches!(
                (label, key),
                ("PRIVATE KEY", PrivateKeyDer::Pkcs8(_))
                    | ("RSA PRIVATE KEY", PrivateKeyDer::Pkcs1(_))
                    | ("EC PRIVATE KEY", PrivateKeyDer::Sec1(_))
            ));
        }
        assert!(parse_pem_key(CERTS).is_err());
        assert!(parse_pem_key(b"").is_err());
    }
}
