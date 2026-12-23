use super::*;
#[tokio::test]
async fn migration_restart_and_credentials() -> sqlx::Result<()> {
    let root = std::env::temp_dir().join(format!(
        "pulsemantis-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let db = Storage::open(&root).await?;
    for pool in [&db.app.read, &db.market.read] {
        assert_eq!(
            sqlx::query_scalar::<_, String>("PRAGMA journal_mode")
                .fetch_one(pool)
                .await?,
            "wal"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys")
                .fetch_one(pool)
                .await?,
            1
        );
    }
    assert!(
        db.issue("one", &[1; 32], "p", 100, Issuance::System)
            .await?
    );
    assert!(
        db.issue("two", &[1; 32], "p", 100, Issuance::System)
            .await
            .is_err()
    );
    assert_eq!(db.clients().await?.len(), 1);
    let app_migrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&db.app.read)
        .await?;
    let market_migrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&db.market.read)
        .await?;
    db.app.close().await;
    db.market.close().await;
    let db = Storage::open(&root).await?;
    assert_eq!(db.health().await, (true, true));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&db.app.read)
            .await?,
        app_migrations
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&db.market.read)
            .await?,
        market_migrations
    );
    assert_eq!(
        db.identify(&[1; 32], 99).await?,
        Some(("one".into(), "system:read".into(), false, false, 0, 0))
    );
    assert!(db.identify(&[1; 32], 100).await?.is_none());
    assert!(db.revoke("one").await?);
    assert!(
        !db.issue("one", &[2; 32], "p", 200, Issuance::Rotate)
            .await?
    );
    assert!(db.identify(&[1; 32], 50).await?.is_none());
    db.app.close().await;
    db.market.close().await;
    std::fs::remove_dir_all(root)?;
    Ok(())
}
