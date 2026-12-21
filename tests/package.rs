use magicmtn_provider_framework::host::Registry;
#[tokio::test]
#[ignore = "build with ./package.sh first"]
async fn install_and_discover() {
    let dir = tempfile::tempdir().unwrap();
    let host = Registry::new(dir.path().to_owned()).unwrap();
    let file = format!(
        "dist/createos-{}-{}-{}.tar.gz",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let package = host.install(&std::fs::read(file).unwrap()).await.unwrap();
    assert_eq!(
        package.manifest.credential.unwrap().fields,
        ["CREATEOS_API_KEY"]
    );
    assert_eq!(package.manifest.capabilities.computer_offerings.len(), 1);
    let setup = package.manifest.capabilities.setup.unwrap();
    setup.validate_options(&Default::default()).unwrap();
    assert!(!setup.options.contains_key("devbox"));
    assert_eq!(host.list().unwrap().len(), 1);
    host.shutdown().await;
}
