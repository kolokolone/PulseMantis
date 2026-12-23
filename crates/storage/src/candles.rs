use crate::Storage;
use domain::{Candle, Environment, Instrument, VenueId, Window};
use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite};

#[derive(Debug, Serialize)]
pub struct Gap {
    pub from_ms: i64,
    pub to_ms: i64,
}

#[derive(Serialize)]
pub struct Coverage {
    pub expected: i64,
    pub received: i64,
    pub gaps: Vec<Gap>,
    pub latest_close_ms: Option<i64>,
}
impl Storage {
    pub async fn instrument(
        &self,
        w: &Window,
        active: bool,
    ) -> sqlx::Result<Option<(i64, Instrument)>> {
        let row:Option<(i64,String,String)>=sqlx::query_as("SELECT id,base,quote FROM instruments WHERE venue=? AND symbol=? AND environment='public' AND market_type='spot' AND present>=?")
.bind(&w.venue).bind(&w.symbol).bind(active).fetch_optional(&self.market.read).await?;
        Ok(row.map(|(id, base, quote)| {
            (
                id,
                Instrument {
                    venue: VenueId(w.venue.clone()),
                    environment: Environment::Public,
                    symbol: w.symbol.clone(),
                    base,
                    quote,
                },
            )
        }))
    }
    pub async fn coverage(&self, id: i64, w: &Window, step: i64) -> sqlx::Result<Coverage> {
        let times:Vec<i64>=sqlx::query_scalar("SELECT open_ms FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms>=? AND open_ms<? ORDER BY open_ms")
.bind(id).bind(&w.timeframe).bind(w.from_ms).bind(w.to_ms).fetch_all(&self.market.read).await?;
        Coverage::from_times(w, step, &times)
    }
}
impl Coverage {
    pub fn from_times(w: &Window, step: i64, times: &[i64]) -> sqlx::Result<Self> {
        if w.step(i64::MAX, 50000) != Some(step) {
            return Err(sqlx::Error::Protocol("invalid window".into()));
        }
        let mut gaps = Vec::new();
        let mut cursor = w.from_ms;
        for &t in times {
            if t >= w.to_ms || t < cursor || t % step != 0 {
                return Err(sqlx::Error::Protocol("invalid candle timestamp".into()));
            }
            if t > cursor {
                gaps.push(Gap {
                    from_ms: cursor,
                    to_ms: t,
                })
            }
            cursor = t + step;
        }
        if cursor < w.to_ms {
            gaps.push(Gap {
                from_ms: cursor,
                to_ms: w.to_ms,
            })
        }
        Ok(Coverage {
            expected: (w.to_ms - w.from_ms) / step,
            received: times.len() as i64,
            gaps,
            latest_close_ms: times.last().map(|t| t + step - 1),
        })
    }
}
impl Storage {
    pub async fn bars(&self, id: i64, w: &Window) -> sqlx::Result<Vec<Candle>> {
        Ok(self.series(id, w).await?.0)
    }
    pub async fn save_page(
        &self,
        id: i64,
        w: &Window,
        rows: &[Candle],
        now: i64,
    ) -> sqlx::Result<()> {
        self.store_bars(id, w, rows, now, "REST").await.map(drop)
    }
    pub async fn save_close(
        &self,
        id: i64,
        w: &Window,
        bar: &Candle,
        now: i64,
    ) -> sqlx::Result<indicators::Values> {
        self.store_bars(id, w, std::slice::from_ref(bar), now, "WS")
            .await
    }
    async fn store_bars(
        &self,
        id: i64,
        w: &Window,
        rows: &[Candle],
        now: i64,
        source: &str,
    ) -> sqlx::Result<indicators::Values> {
        let step = w
            .step(now, 50000)
            .ok_or_else(|| sqlx::Error::Protocol("invalid window".into()))?;
        let mut cursor = w.from_ms;
        for row in rows {
            if !row.valid(step) || row.open_ms < cursor || row.close_ms >= w.to_ms {
                return Err(sqlx::Error::Protocol("invalid page".into()));
            }
            cursor = row.close_ms + 1;
        }
        let mut writer = self.market.write().await?;
        use sqlx::Connection;
        let mut tx = writer.begin().await?;
        let matches:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM instruments WHERE id=? AND venue=? AND symbol=? AND environment='public' AND market_type='spot')").bind(id).bind(&w.venue).bind(&w.symbol).fetch_one(&mut *tx).await?;
        if !matches {
            return Err(sqlx::Error::Protocol("wrong instrument".into()));
        }
        for chunk in rows.chunks(150) {
            let mut q = QueryBuilder::<Sqlite>::new(
                "INSERT INTO candles(instrument_id,timeframe,open_ms,payload,source,imported_ms) ",
            );
            q.push_values(chunk, |mut b, r| {
                b.push_bind(id)
                    .push_bind(&w.timeframe)
                    .push_bind(r.open_ms)
                    .push_bind(sqlx::types::Json(r))
                    .push_bind(source)
                    .push_bind(now);
            });
            q.push(" ON CONFLICT(instrument_id,timeframe,open_ms) DO UPDATE SET payload=excluded.payload WHERE candles.payload=excluded.payload");
            if q.build().execute(&mut *tx).await?.rows_affected() != chunk.len() as u64 {
                return Err(sqlx::Error::Protocol("conflicting candle".into()));
            }
        }
        let values = crate::derived::checkpoint(&mut tx, id, &w.timeframe, rows).await?;
        tx.commit().await?;
        self.series_cache.lock().unwrap().invalidate();
        Ok(values)
    }
}
