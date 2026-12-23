use super::*;
use domain::{Candle, Window};
use sqlx::types::Json;

pub struct Input {
    pub entry: crate::Entry,
    pub bars: Vec<Candle>,
}
impl Storage {
    /// One read transaction pins a common catalogue and candle revision for all instruments.
    pub async fn backtest_inputs(
        &self,
        window: &Window,
        pairs: &[String],
    ) -> Result<(i64, Vec<Input>)> {
        let mut tx = self.market.read.begin().await?;
        let stamp=sqlx::query_scalar("SELECT synced_ms FROM catalog_snapshots WHERE venue=? AND environment='public' AND market_type='spot'").bind(&window.venue).fetch_one(&mut *tx).await?;
        let mut inputs = vec![];
        for pair in pairs {
            let mut entries:Vec<crate::Entry>=sqlx::query_as("SELECT symbol,base,quote,status,filters FROM instruments WHERE venue=?1 AND environment='public' AND market_type='spot' AND present=1 AND (base||'/'||quote=?2 OR symbol=?2) LIMIT 2")
 .bind(&window.venue).bind(pair).fetch_all(&mut *tx).await?;
            if entries.len() != 1 {
                return Err(Failure::InvalidInstrument);
            }
            let entry = entries.remove(0);
            let rows:Vec<Json<Candle>>=sqlx::query_scalar("SELECT c.payload FROM candles c JOIN instruments i ON i.id=c.instrument_id WHERE i.venue=? AND i.symbol=? AND i.environment='public' AND i.market_type='spot' AND c.timeframe=? AND c.open_ms>=? AND c.open_ms<? ORDER BY c.open_ms LIMIT 5201")
 .bind(&window.venue).bind(&entry.symbol).bind(&window.timeframe).bind(window.from_ms).bind(window.to_ms).fetch_all(&mut *tx).await?;
            inputs.push(Input {
                entry,
                bars: rows.into_iter().map(|b| b.0).collect(),
            });
        }
        tx.commit().await?;
        Ok((stamp, inputs))
    }
}
