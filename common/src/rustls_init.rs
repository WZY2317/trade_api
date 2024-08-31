use once_cell::sync::Lazy;

pub static RUSTLS_INIT: Lazy<i32> = Lazy::new(|| {
    init_crypto_provider();
    0
});

fn init_crypto_provider() {
    log::debug!("Installing rustls crypto provider");
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");
}

pub fn init_rustls() {
    log::debug!("Initializing rustls");
    let _ = *RUSTLS_INIT;
}
