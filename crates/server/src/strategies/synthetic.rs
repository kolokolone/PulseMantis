use super::*;
use domain::{Candle, Decimal};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Issue {
    pub field: String,
    pub message: String,
}

impl Issue {
    fn new(field: &str, message: &str) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    sdk: u8,
    instruments: Vec<String>,
    timeframe: String,
    history: usize,
    indicators: Vec<Dependency>,
    schema: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    name: String,
    period: usize,
}

pub fn positive(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 30
        && v.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        && Decimal::from_str_exact(v).is_ok_and(|d| d > Decimal::ZERO)
}
pub fn request(content: &Value, run: &str) -> Result<Value, Issue> {
    let m: Manifest = serde_json::from_value(content["manifest"].clone()).map_err(|_| {
        Issue::new(
            "manifest",
            "Manifeste JSON invalide, incomplet ou champ inconnu",
        )
    })?;
    let params = content["parameters"]
        .as_object()
        .ok_or_else(|| Issue::new("parameters", "Les paramètres doivent être un objet JSON"))?;
    if m.sdk != 1 {
        return Err(Issue::new("sdk", "Le SDK 1 est requis"));
    }
    if !(1..=4).contains(&m.instruments.len()) {
        return Err(Issue::new(
            "instruments",
            "Déclarer entre 1 et 4 instruments",
        ));
    }
    for (i, s) in m.instruments.iter().enumerate() {
        if s.is_empty()
            || s.len() > 64
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":/_-".contains(&b))
            || m.instruments[..i].contains(s)
        {
            return Err(Issue::new(
                "instruments",
                "Identifiant d’instrument invalide ou dupliqué",
            ));
        }
    }
    let step = domain::interval_ms(&m.timeframe)
        .ok_or_else(|| Issue::new("timeframe", "Unité de temps inconnue"))?;
    if !(1..=200).contains(&m.history) {
        return Err(Issue::new(
            "history",
            "L’historique doit contenir 1 à 200 bougies",
        ));
    }
    if m.indicators.len() > 8 {
        return Err(Issue::new("indicators", "8 indicateurs au maximum"));
    }
    if m.schema.len() > 32 {
        return Err(Issue::new("schema", "32 paramètres au maximum"));
    }
    for (name, kind) in &m.schema {
        if name.is_empty() || name.len() > 48 {
            return Err(Issue::new(
                "schema",
                "Nom de paramètre vide ou supérieur à 48 octets",
            ));
        }
        if !matches!(
            kind.as_str(),
            "integer" | "number" | "boolean" | "decimal" | "string"
        ) {
            return Err(Issue::new(
                &format!("schema.{name}"),
                "Type de paramètre inconnu",
            ));
        }
    }
    if params.len() != m.schema.len() {
        return Err(Issue::new(
            "parameters",
            "Les paramètres doivent correspondre exactement au schéma",
        ));
    }
    for (name, kind) in &m.schema {
        let p = params.get(name).ok_or_else(|| {
            Issue::new(&format!("parameters.{name}"), "Paramètre requis manquant")
        })?;
        let valid = match kind.as_str() {
            "integer" => p.is_i64(),
            "number" => p.is_number(),
            "boolean" => p.is_boolean(),
            "string" => p.as_str().is_some_and(|s| s.len() <= 256),
            "decimal" => p.as_str().is_some_and(positive),
            _ => false,
        };
        if !valid {
            return Err(Issue::new(
                &format!("parameters.{name}"),
                &format!("Valeur invalide pour le type {kind}"),
            ));
        }
    }
    let mut bars = vec![];
    for i in 0..m.history as i64 {
        let price = Decimal::new(100 + i, 0);
        bars.push(Candle {
            open_ms: i * step,
            close_ms: (i + 1) * step - 1,
            open: price,
            close: price,
            high: price,
            low: price,
            volume: Decimal::ONE,
            quote_volume: None,
            trades: None,
            taker_base: None,
            taker_quote: None,
        });
    }
    let now = bars
        .last()
        .ok_or_else(|| Issue::new("history", "L’historique est vide"))?
        .close_ms;
    let mut series = vec![];
    for dep in &m.indicators {
        if !matches!(
            dep.name.as_str(),
            "sma" | "volume_sma" | "lower" | "middle" | "upper"
        ) {
            return Err(Issue::new("indicators", "Indicateur inconnu"));
        }
        let k = dep.period;
        let mut profile = indicators::Profile::new(indicators::Config {
            sma_period: k,
            volume_period: k,
            bollinger_period: k,
            ..Default::default()
        })
        .ok_or_else(|| Issue::new("indicators", "Période d’indicateur hors bornes (2 à 200)"))?;
        let values = json!(
            bars.iter()
                .filter_map(|b| profile.push(b))
                .last()
                .ok_or_else(|| {
                    Issue::new("indicators", "Impossible de calculer l’indicateur demandé")
                })?
        );
        let value = &values[&dep.name];
        for instrument in &m.instruments {
            series.push(json!({"name":dep.name,"instrument":instrument,"timeframe":m.timeframe,"period":k,"value":value,"timestamp_ms":now,"status":if value.is_null(){"WARMING_UP"}else{"READY"}}));
        }
    }
    let symbol = &m.instruments[0];
    let history: Vec<_> = bars
        .iter()
        .map(|b| {
            let mut bar = json!(b);
            bar["instrument"] = json!(symbol);
            bar["timeframe"] = json!(m.timeframe);
            bar
        })
        .collect();
    let initial_series: Vec<_> = series
        .iter()
        .map(|row| {
            let mut reading = row.clone();
            reading["value"] = Value::Null;
            reading["status"] = json!("WARMING_UP");
            reading["timestamp_ms"] = json!(0);
            reading
        })
        .collect();
    let mut events = vec![
        json!({"callback":"on_start","now_ms":0,"history":[],"data":null,"series":initial_series,"positions":{},"budget":"1000"}),
    ];
    for (callback, data) in [
        (
            "on_bar",
            history
                .last()
                .cloned()
                .ok_or_else(|| Issue::new("history", "L’historique est vide"))?,
        ),
        (
            "on_fill",
            json!({"instrument":symbol,"side":"BUY","quantity":"1","price":bars.last().ok_or_else(|| Issue::new("history", "L’historique est vide"))?.close}),
        ),
        ("on_stop", Value::Null),
    ] {
        let filled = callback != "on_bar";
        events.push(json!({"callback":callback,"data":data,"history":history,"series":series,"positions":if filled{json!({(symbol):"1"})}else{json!({})},"budget":if filled{(Decimal::new(1000,0)-bars.last().ok_or_else(|| Issue::new("history", "L’historique est vide"))?.close).to_string()}else{"1000".into()},"now_ms":now}));
    }
    Ok(
        json!({"protocol":1,"run_id":run,"seed":42,"parameters":params,"instruments":m.instruments,"source":content["source"],"events":events}),
    )
}
