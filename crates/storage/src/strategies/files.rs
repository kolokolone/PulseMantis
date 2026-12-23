use super::*;
use tokio::{fs, io::AsyncWriteExt};

impl Storage {
    pub(super) async fn save_source(
        &self,
        id: &str,
        version: &str,
        source: &str,
    ) -> sqlx::Result<()> {
        let dir = self.sources.join(id).join(version);
        fs::create_dir_all(dir.parent().unwrap()).await?;
        fs::create_dir(&dir).await?;
        let temp = dir.join("pending");
        let mut file = fs::File::create_new(&temp).await?;
        file.write_all(source.as_bytes()).await?;
        file.sync_all().await?;
        drop(file);
        fs::rename(temp, dir.join("strategy.py")).await?;
        #[cfg(unix)]
        for path in [&dir, dir.parent().unwrap(), self.sources.as_path()] {
            fs::File::open(path).await?.sync_all().await?;
        }
        Ok(())
    }
    pub async fn strategy_version(&self, id: &str, version: &str) -> Result<Value, Failure> {
        let (mut value, expected): (Value, String) = sqlx::query_as(
            "SELECT metadata,source_hash FROM strategy_versions WHERE strategy_id=? AND id=?",
        )
        .bind(id)
        .bind(version)
        .fetch_one(&self.app.read)
        .await?;
        if !safe_id(id) || !safe_id(version) {
            return Err(Failure::Integrity);
        }
        let source = fs::read_to_string(self.sources.join(id).join(version).join("strategy.py"))
            .await
            .map_err(|_| Failure::Integrity)?;
        value["source"] = json!(source);
        let content =
            json!({"source":source,"manifest":value["manifest"],"parameters":value["parameters"]});
        if digest(&source) != expected || value["hash"] != digest(&content.to_string()) {
            return Err(Failure::Integrity);
        }
        Ok(value)
    }
    /// Only quarantine server-generated directories. Never remove a published source.
    pub async fn recover_strategies(&self) -> sqlx::Result<(usize, usize)> {
        fs::create_dir_all(&self.sources).await?;
        let mut orphaned = 0;
        let mut broken = 0;
        let mut folders = fs::read_dir(&self.sources).await?;
        while let Some(folder) = folders.next_entry().await? {
            let id = folder.file_name().to_string_lossy().to_string();
            if !safe_id(&id) || !folder.file_type().await?.is_dir() {
                continue;
            }
            let mut versions = fs::read_dir(folder.path()).await?;
            while let Some(entry) = versions.next_entry().await? {
                let version = entry.file_name().to_string_lossy().to_string();
                if !safe_id(&version) || !entry.file_type().await?.is_dir() {
                    continue;
                }
                let found: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM strategy_versions WHERE id=? AND strategy_id=?)",
                )
                .bind(&version)
                .bind(&id)
                .fetch_one(&self.app.read)
                .await?;
                if !found {
                    fs::rename(
                        entry.path(),
                        folder.path().join(format!("orphan-{version}")),
                    )
                    .await?;
                    orphaned += 1;
                }
            }
        }
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT strategy_id,id FROM strategy_versions")
                .fetch_all(&self.app.read)
                .await?;
        for (id, v) in rows {
            if self.strategy_version(&id, &v).await.is_err() {
                broken += 1
            }
        }
        Ok((orphaned, broken))
    }
}
fn safe_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id)
}
