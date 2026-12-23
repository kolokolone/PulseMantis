use super::*;
use domain::{Decimal as D, ToPrimitive};

fn decimal(value: &Value) -> Result<D> {
    value
        .as_str()
        .and_then(|v| D::from_str_exact(v).ok())
        .ok_or("INVALID_METRIC")
}
fn ratio(numerator: f64, denominator: f64) -> Option<f64> {
    let v = numerator / denominator;
    (denominator > 0. && v.is_finite()).then(|| {
        let rounded = (v * 1e10).round() / 1e10;
        if rounded == 0. { 0. } else { rounded }
    })
}

// Only completed valuation intervals count. No warmup or artificial closing fill.
pub fn append(metrics: &mut Value, events: &[Value], capital: D, step: i64) -> Result<()> {
    let mut previous = capital;
    let mut returns = vec![];
    let mut exposed = 0i64;
    let mut drawdown = 0i64;
    let mut longest = 0;
    let mut recovery = None;
    let mut duration = D::ZERO;
    let mut wins = 0;
    let mut losses = 0;
    let mut win_streak = 0;
    let mut loss_streak = 0;
    let mut gains = D::ZERO;
    let mut lost = D::ZERO;
    let mut positive = 0;
    let mut negative = 0;
    for event in events {
        let p = &event["payload"];
        match event["type"].as_str() {
            Some("equity") => {
                let equity = decimal(&p["equity"])?;
                let ret = (equity - previous)
                    .checked_div(previous)
                    .ok_or("INVALID_METRIC")?;
                returns.push(ret.to_f64().ok_or("INVALID_METRIC")?);
                previous = equity;
                if equity != decimal(&p["cash"])? {
                    exposed += step;
                }
                if decimal(&p["drawdown"])? > D::ZERO {
                    drawdown += step;
                    longest = longest.max(drawdown);
                } else if drawdown > 0 {
                    recovery = Some(recovery.unwrap_or(0).max(drawdown + step));
                    drawdown = 0;
                }
            }
            Some("trades") => {
                duration += decimal(&p["duration_ms"])?;
                let pnl = decimal(&p["net_pnl"])?;
                wins = if pnl > D::ZERO {
                    gains += pnl;
                    positive += 1;
                    wins + 1
                } else {
                    0
                };
                losses = if pnl < D::ZERO {
                    lost -= pnl;
                    negative += 1;
                    losses + 1
                } else {
                    0
                };
                win_streak = win_streak.max(wins);
                loss_streak = loss_streak.max(losses);
            }
            _ => {}
        }
    }
    let count = D::from(metrics["trades"].as_u64().ok_or("INVALID_METRIC")?);
    let elapsed = step * returns.len() as i64;
    metrics["exposure_ms"] = json!(exposed);
    metrics["exposure_fraction"] = json!(D::from(exposed).checked_div(D::from(elapsed)));
    metrics["max_drawdown_ms"] = json!(longest);
    metrics["max_recovery_ms"] = json!(recovery);
    metrics["average_duration_ms"] = json!(duration.checked_div(count));
    metrics["expectancy"] = json!(decimal(&metrics["realized"])?.checked_div(count));
    metrics["max_winning_streak"] = json!(win_streak);
    metrics["max_losing_streak"] = json!(loss_streak);
    metrics["payoff_ratio"] = json!(
        gains
            .checked_div(D::from(positive))
            .zip(lost.checked_div(D::from(negative)))
            .and_then(|(g, l)| g.checked_div(l))
    );
    let max_dd = decimal(&metrics["max_drawdown"])?;
    metrics["recovery_factor"] = json!(decimal(&metrics["return"])?.checked_div(max_dd));
    let year = 365. * 86400000.;
    let n = returns.len() as f64;
    let annual = (year / step as f64).sqrt();
    metrics["sharpe"] = Value::Null;
    metrics["sortino"] = Value::Null;
    if n >= 30. {
        let mean = returns.iter().sum::<f64>() / n;
        let variance = returns.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.);
        let downside = returns.iter().map(|x| x.min(0.).powi(2)).sum::<f64>() / n;
        if returns.iter().any(|r| *r != returns[0]) {
            metrics["sharpe"] = json!(ratio(mean * annual, variance.sqrt()));
        }
        metrics["sortino"] = json!(ratio(mean * annual, downside.sqrt()));
    }
    metrics["cagr"] = Value::Null;
    metrics["calmar"] = Value::Null;
    if elapsed as f64 >= year {
        let growth = previous
            .checked_div(capital)
            .and_then(|v| v.to_f64())
            .ok_or("INVALID_METRIC")?;
        let cagr = growth.powf(year / elapsed as f64) - 1.;
        metrics["cagr"] = json!(ratio(cagr, 1.));
        metrics["calmar"] = json!(ratio(cagr, max_dd.to_f64().ok_or("INVALID_METRIC")?));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annual_ratios_and_drawdown() {
        let mut metrics = json!({"trades":0,"realized":"0","return":"0","max_drawdown":"0.1"});
        let events:Vec<_>=(0..365).map(|i| {
            let down=i==10;
            json!({"type":"equity","payload":{"cash":"0","equity":if down{"90"}else{"100"},"drawdown":if down{"0.1"}else{"0"}}})
        }).collect();
        append(&mut metrics, &events, 100.into(), 86400000).unwrap();
        assert_eq!(metrics["max_drawdown_ms"], 86400000);
        assert_eq!(metrics["max_recovery_ms"], 172800000);
        assert_eq!(metrics["exposure_ms"], 365i64 * 86400000);
        assert_eq!(metrics["cagr"], 0.0);
        assert!(metrics["sharpe"].is_number() && metrics["sortino"].is_number());
        assert!(metrics["expectancy"].is_null());
    }
}
