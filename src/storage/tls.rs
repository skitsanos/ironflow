pub(crate) fn initialize_provider() {
    // The dependency graph enables both ring and AWS-LC. SQLx certificate
    // verification and Redis use Rustls' process default; preserve any provider
    // already selected by an embedding application. AWS-LC is the provider
    // Rustls supports going forward (0.23.48 deprecated the ring one, which
    // has no post-quantum key exchange) and the AWS SDK already compiles it
    // into every build (IF-269). Called from `main`, from every public storage
    // constructor and from the SQL nodes, so it must stay idempotent and cheap.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    #[test]
    fn provider_initialization_is_idempotent() {
        super::initialize_provider();
        let original = rustls::crypto::CryptoProvider::get_default().unwrap();
        super::initialize_provider();
        assert!(std::sync::Arc::ptr_eq(
            original,
            rustls::crypto::CryptoProvider::get_default().unwrap()
        ));
    }

    #[test]
    fn installed_provider_offers_post_quantum_key_exchange() {
        super::initialize_provider();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        assert!(
            provider
                .kx_groups
                .iter()
                .any(|group| group.name() == rustls::NamedGroup::X25519MLKEM768)
        );
    }
}
