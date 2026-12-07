#[tokio::test]
#[ignore]
async fn signed_roundtrip() {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());

    let job = br#"{"id":"job-6a245413-8712-4c93-9210-24bda6a32e01","agent":"backend-project","description":"Collaudo firma ZINGA"}"#;

    let envelope = swarm::lab_client::issue_envelope(&home, job).await.unwrap();

    let result = swarm::lab_transport::execute(&home, &envelope)
        .await
        .unwrap();

    println!("{}", result);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&result).unwrap()["status"],
        "duplicate_or_conflict"
    );
}
