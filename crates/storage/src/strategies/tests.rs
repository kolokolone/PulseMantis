use super::*;
fn request() -> Request {
    Request {
        actor: "operator".into(),
        operation: "test".into(),
        key: Uuid::new_v4().to_string(),
        digest: "test".into(),
        now: 1,
    }
}
#[tokio::test]
async fn proof_publication_replay_and_recovery() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let db = Storage::open(&root).await.unwrap();
    let content = json!({"source":"test","manifest":{},"parameters":{}});
    let created = db
        .change_strategy(
            &request(),
            "",
            0,
            Change::Create {
                name: "a".into(),
                description: String::new(),
                content: content.clone(),
                parent_version: None,
            },
        )
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    let hash = created["hash"].as_str().unwrap();
    let report = json!({"validation_id":"a","valid":true,"revision":1,"hash":hash,"sdk":1,"runtime":"3.13.18","indicator_version":1});
    db.change_strategy(&request(), id, 1, Change::Validate(report.clone()))
        .await
        .unwrap();
    assert_eq!(db.strategy(id).await.unwrap()["validation"], report);
    let publish = || Change::Publish {
        hash: hash.into(),
        validation_id: "a".into(),
        comment: "".into(),
    };
    let key = request();
    let version = db.change_strategy(&key, id, 1, publish()).await.unwrap();
    assert_eq!(
        version,
        db.change_strategy(&key, id, 1, publish()).await.unwrap()
    );
    let v = version["id"].as_str().unwrap();
    assert_eq!(version["dependencies"]["sdk"], 1);
    assert_eq!(version["dependencies"]["runtime"], "3.13.18");
    assert_eq!(version["dependencies"]["indicators"], 1);
    {
        let mut writer = db.app.write().await.unwrap();
        assert!(
            sqlx::query("DELETE FROM strategy_versions WHERE id=?")
                .bind(v)
                .execute(&mut *writer)
                .await
                .is_err()
        );
    }
    db.change_strategy(
        &request(),
        id,
        1,
        Change::Metadata {
            name: "b".into(),
            description: "".into(),
            favorite: true,
            active_version: Some(v.into()),
        },
    )
    .await
    .unwrap();
    db.change_strategy(&request(), id, 1, Change::Draft(content))
        .await
        .unwrap();
    assert!(matches!(
        db.change_strategy(&request(), id, 1, publish()).await,
        Err(Failure::Stale)
    ));
    assert!(matches!(
        db.change_strategy(&request(), id, 2, publish()).await,
        Err(Failure::Proof)
    ));
    assert_eq!(db.strategy(id).await.unwrap()["active_version"], v);
    assert_eq!(db.strategy_version(id, v).await.unwrap()["source"], "test");
    db.save_source(id, &Uuid::new_v4().to_string(), "orphan")
        .await
        .unwrap();
    std::fs::remove_file(db.sources.join(id).join(v).join("strategy.py")).unwrap();
    assert_eq!(db.recover_strategies().await.unwrap(), (1, 1));
    db.app.close().await;
    db.market.close().await;
    std::fs::remove_dir_all(root).unwrap();
}
