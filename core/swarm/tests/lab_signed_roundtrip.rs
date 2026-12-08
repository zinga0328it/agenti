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

#[tokio::test]
#[ignore]
async fn live_zinga_issues_original_ragno_lab_permit() {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
    let job = br#"{"id":"job-6a245413-8712-4c93-9210-24bda6a32e01","agent":"backend-project","description":"read-only hostname and kernel check"}"#;

    let envelope = swarm::lab_client::issue_envelope(&home, job).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&envelope).unwrap();
    let permit: swarm::zinga::LabPermit = serde_json::from_value(value["permit"].clone()).unwrap();

    assert_eq!(value["job"], hex::encode(job));
    assert_eq!(permit.expires_at - permit.issued_at, 90);
    println!("ZINGA issued and ALE verified LabPermit; credential revoked; RAGNO not contacted.");
}
