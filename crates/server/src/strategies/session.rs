//! A single full-duplex worker lives exactly as long as its replay.
use super::*;
use execution::Intent;
const UNAVAILABLE: &str = "ISOLATED_RUNTIME_UNAVAILABLE";
type SessionResult<T> = std::result::Result<T, &'static str>;
pub type StartError = (&'static str, Option<Value>);
pub struct Session {
    #[cfg(unix)]
    _child: tokio::process::Child,
    #[cfg(unix)]
    stream: tokio::io::BufReader<tokio::net::UnixStream>,
    #[cfg(unix)]
    output: tokio::task::JoinHandle<()>,
    run: String,
    seq: u64,
    pub checkpoint: Option<Value>,
    diagnostic: Option<Value>,
}
fn runtime_diagnostic(code: &str) -> Value {
    let category = match code {
        "WORKER_TIMEOUT" => "TIMEOUT",
        "OUTPUT_LIMIT" | "OUTPUT" => "OUTPUT",
        "STATE_INVALID" => "STATE",
        "INTENT_INVALID" => "INTENT",
        "STRATEGY_ERROR" => "EXCEPTION",
        _ => "RUNTIME",
    };
    json!({"category":category,"stage":"runtime","line":1,"column":1,"code":code})
}
impl Session {
    #[cfg(unix)]
    pub async fn start(run: String, mut init: Value) -> std::result::Result<Self, StartError> {
        use tokio::io::AsyncReadExt;
        let (mut child, stream) = runtime::spawn(true).ok_or((UNAVAILABLE, None))?;
        let stdout = child.stdout.take().ok_or((UNAVAILABLE, None))?;
        let output = tokio::spawn(async move {
            let mut bytes = vec![];
            let _ = stdout.take(32769).read_to_end(&mut bytes).await;
            if bytes.len() <= 32768 {
                std::future::pending::<()>().await;
            }
        });
        let mut session = Self {
            run,
            seq: 0,
            _child: child,
            stream: tokio::io::BufReader::new(stream),
            output,
            checkpoint: None,
            diagnostic: None,
        };
        init["protocol"] = json!(1);
        init["run_id"] = json!(session.run);
        let ready = match session.exchange(init).await {
            Ok(value) => value,
            Err(code) => {
                let details = session.take_diagnostic();
                return Err((code, details));
            }
        };
        if ready != "READY" {
            return Err((UNAVAILABLE, None));
        }
        Ok(session)
    }
    #[cfg(not(unix))]
    pub async fn start(_: String, _: Value) -> std::result::Result<Self, StartError> {
        Err((UNAVAILABLE, None))
    }
    #[cfg(not(unix))]
    async fn exchange(&mut self, _: Value) -> SessionResult<Value> {
        self.diagnostic = Some(runtime_diagnostic(UNAVAILABLE));
        Err(UNAVAILABLE)
    }
    #[cfg(unix)]
    async fn exchange(&mut self, req: Value) -> SessionResult<Value> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
        let mut data = serde_json::to_vec(&req).map_err(|_| "IPC_INVALID")?;
        data.push(b'\n');
        if data.len() > 524288 {
            return Err("IPC_LIMIT");
        }
        let mut bytes = vec![];
        let mut strategy_error = None;
        let rpc = async {
            self.stream
                .get_mut()
                .write_all(&data)
                .await
                .map_err(|_| UNAVAILABLE)?;
            (&mut self.stream)
                .take(32769)
                .read_until(b'\n', &mut bytes)
                .await
                .map_err(|_| UNAVAILABLE)?;
            if bytes.is_empty() {
                return Err(UNAVAILABLE);
            }
            if bytes.len() > 32768 || bytes.last() != Some(&b'\n') {
                return Err("IPC_LIMIT");
            }
            let mut reply: Value = serde_json::from_slice(&bytes).map_err(|_| "IPC_INVALID")?;
            if reply["protocol"] != 1
                || reply["sdk"] != 1
                || reply["runtime"] != engine::PYTHON
                || reply["run_id"] != self.run
            {
                return Err("IPC_INVALID");
            }
            if reply["seq"] == -1 {
                strategy_error = Some(reply["result"].clone());
                return Err("STRATEGY_ERROR");
            }
            if reply["seq"] != self.seq {
                return Err("IPC_INVALID");
            }
            Ok(reply["result"].take())
        };
        let outcome: SessionResult<Value> = tokio::select! {
            _ = &mut self.output => Err("OUTPUT_LIMIT"),
            value = tokio::time::timeout(std::time::Duration::from_millis(1500), rpc) => match value {
                Err(_) => Err("WORKER_TIMEOUT"),
                Ok(result) => result,
            }
        };
        match outcome {
            Ok(value) => Ok(value),
            Err(code) => {
                if self.diagnostic.is_none() {
                    self.diagnostic =
                        Some(strategy_error.unwrap_or_else(|| runtime_diagnostic(code)));
                }
                Err(code)
            }
        }
    }
    fn record(&mut self, category: &str, stage: &str, code: &str) {
        if self.diagnostic.is_none() {
            self.diagnostic = Some(json!({
                "category": category,
                "stage": stage,
                "line": 1,
                "column": 1,
                "code": code
            }));
        }
    }
    pub fn take_diagnostic(&mut self) -> Option<Value> {
        self.diagnostic.take()
    }
    pub async fn callback(&mut self, mut event: Value) -> SessionResult<Vec<Intent>> {
        self.seq += 1;
        event["protocol"] = json!(1);
        event["seq"] = json!(self.seq);
        event["run_id"] = json!(self.run);
        let mut result = self.exchange(event).await?;
        let state = &result["state"];
        if state["version"] != 1
            || state["run_id"] != self.run
            || !state["data"].is_object()
            || state.to_string().len() > 8192
        {
            self.record("STATE", "callback", "STATE_INVALID");
            return Err("STATE_INVALID");
        }
        let items: Vec<Intent> = match serde_json::from_value(result["intentions"].take()) {
            Ok(items) => items,
            Err(_) => {
                self.record("INTENT", "callback", "INTENT_INVALID");
                return Err("IPC_INVALID");
            }
        };
        if items.len() > 16 || items.iter().any(|i| !i.valid()) {
            self.record("INTENT", "callback", "INTENT_INVALID");
            return Err("INTENT_INVALID");
        }
        self.checkpoint = Some(result["state"].take());
        Ok(items)
    }
}
#[cfg(unix)]
impl Drop for Session {
    fn drop(&mut self) {
        self.output.abort();
    }
}
pub fn available() -> bool {
    cfg!(unix) && std::path::Path::new("/usr/local/bin/python").is_file()
}
pub async fn probe() -> SessionResult<()> {
    static PROBE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = PROBE.try_lock().map_err(|_| "QUOTA_EXCEEDED")?;
    match Session::start("probe".into(), json!({"probe":true})).await {
        Ok(session) => drop(session),
        Err((code, _)) => return Err(code),
    }
    Ok(())
}
