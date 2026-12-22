use super::*;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[derive(Deserialize)]
struct Packet {
    e: String,
    #[serde(rename = "E")]
    event_ms: i64,
    s: String,
    k: Kline,
}
#[derive(Deserialize)]
struct Kline {
    s: String,
    i: String,
    t: i64,
    #[serde(rename = "T")]
    end: i64,
    o: String,
    h: String,
    l: String,
    c: String,
    v: String,
    q: String,
    n: u64,
    x: bool,
    #[serde(rename = "V")]
    buy: String,
    #[serde(rename = "Q")]
    buy_quote: String,
}
fn decode(raw: &str, symbol: &str, frame: &str) -> Result<MarketEvent> {
    let packet: Packet = serde_json::from_str(raw).map_err(|_| Error::InvalidResponse)?;
    let k = packet.k;
    if packet.e != "kline"
        || packet.s != symbol
        || k.s != symbol
        || k.i != frame
        || packet.event_ms < k.t
    {
        return Err(Error::InvalidResponse);
    }
    let dec = |s: &str| Decimal::from_str_exact(s).map_err(|_| Error::InvalidResponse);
    let bar = Candle {
        open_ms: k.t,
        close_ms: k.end,
        open: dec(&k.o)?,
        close: dec(&k.c)?,
        high: dec(&k.h)?,
        low: dec(&k.l)?,
        volume: dec(&k.v)?,
        quote_volume: Some(dec(&k.q)?),
        trades: Some(k.n),
        taker_base: Some(dec(&k.buy)?),
        taker_quote: Some(dec(&k.buy_quote)?),
    };
    if !bar.valid(interval_ms(frame).ok_or(Error::Unsupported)?) || k.x && packet.event_ms < k.end {
        return Err(Error::InvalidResponse);
    }
    Ok(MarketEvent::Bar {
        bar,
        closed: k.x,
        event_ms: packet.event_ms,
    })
}

struct Stream {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    symbol: String,
    frame: String,
}
#[async_trait]
impl Subscription for Stream {
    async fn next(&mut self) -> Result<MarketEvent> {
        loop {
            match self.socket.next().await {
                Some(Ok(Message::Text(t))) => return decode(&t, &self.symbol, &self.frame),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Err(Error::Unavailable),
            }
        }
    }
}
#[async_trait]
impl MarketDataProvider for Spot {
    async fn server_time_ms(&self) -> Result<i64> {
        HistoricalDataProvider::server_time_ms(self).await
    }
    async fn subscribe(
        &self,
        instrument: &Instrument,
        timeframe: &str,
    ) -> Result<Box<dyn Subscription>> {
        if instrument.venue.0 != VENUE
            || instrument.environment != Environment::Public
            || interval_ms(timeframe).is_none()
            || instrument.symbol.is_empty()
            || !instrument
                .symbol
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_')
        {
            return Err(Error::Unsupported);
        }
        let stream = format!(
            "wss://data-stream.binance.vision:443/ws/{}@kline_{}",
            instrument.symbol.to_ascii_lowercase(),
            timeframe
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(16384))
            .max_frame_size(Some(16384));
        self.quota.lock().unwrap().socket(quota::clock())?;
        let (socket, _) = connect_async_with_config(stream, Some(config), false)
            .await
            .map_err(|err| {
                if let tokio_tungstenite::tungstenite::Error::Http(response) = err
                    && let Err(limit) = self.quota.lock().unwrap().observe(
                        response.status().as_u16(),
                        response.headers(),
                        quota::clock(),
                    )
                {
                    return limit;
                }
                Error::Unavailable
            })?;
        Ok(Box::new(Stream {
            socket,
            symbol: instrument.symbol.clone(),
            frame: timeframe.into(),
        }))
    }
}
#[test]
fn rejects_cross_stream_and_unconfirmed_close() {
    let mut packet = json!({"e":"kline","s":"ABC","E":1000,"k":{"s":"ABC","t":0,"T":59999,"x":false,"i":"1m","o":"1","l":"1","h":"2","c":"2","n":1,"v":"2","q":"3","V":"1","Q":"1"}});
    assert!(matches!(
        decode(&packet.to_string(), "ABC", "1m"),
        Ok(MarketEvent::Bar { closed: false, .. })
    ));
    assert!(decode(&packet.to_string(), "XYZ", "1m").is_err());
    packet["k"]["x"] = json!(true);
    assert!(decode(&packet.to_string(), "ABC", "1m").is_err());
    packet["E"] = json!(60001);
    assert!(matches!(
        decode(&packet.to_string(), "ABC", "1m"),
        Ok(MarketEvent::Bar { closed: true, .. })
    ));
}

#[tokio::test]
#[ignore = "explicit public network test"]
async fn public_stream() {
    let spot = Binance::new().unwrap().spot;
    let instrument = Instrument {
        venue: VenueId(VENUE.into()),
        environment: Environment::Public,
        symbol: "BTCEUR".into(),
        base: "BTC".into(),
        quote: "EUR".into(),
    };
    let event = tokio::time::timeout(Duration::from_secs(20), async {
        let mut stream = spot.subscribe(&instrument, "1m").await?;
        stream.next().await
    })
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(event, MarketEvent::Bar { .. }));
}
