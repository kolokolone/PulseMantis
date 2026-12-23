//! A single full-duplex worker lives exactly as long as its replay.
use super::*;
use execution::Intent;
const UNAVAILABLE: &str = "ISOLATED_RUNTIME_UNAVAILABLE";
type Result<T> = std::result::Result<T, &'static str>;
pub struct Session {
    #[cfg(unix)]
    _child: tokio::process::Child,
    #[cfg(unix)]
    stream: tokio::io::BufReader<tokio::net::UnixStream>,
    #[cfg(unix)]
    output: tokio::task::JoinHandle<()>,
    run: String,
    seq: u64,
}
impl Session {
    #[cfg(unix)]
    pub async fn start(run: String, mut init: Value) -> Result<Self> {
        use tokio::io::AsyncReadExt;
        let (mut child, stream) = runtime::spawn(true).ok_or(UNAVAILABLE)?;
        let stdout = child.stdout.take().ok_or(UNAVAILABLE)?;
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
        };
        init["protocol"] = json!(1);
        init["run_id"] = json!(session.run);
        if session.exchange(init).await? != "READY" {
            return Err(UNAVAILABLE);
        }
        Ok(session)
    }
    #[cfg(not(unix))]
    pub async fn start(_: String, _: Value) -> Result<Self> {
        Err(UNAVAILABLE)
    }
    #[cfg(not(unix))]
    async fn exchange(&mut self, _: Value) -> Result<Value> {
        Err(UNAVAILABLE)
    }
    #[cfg(unix)]
    async fn exchange(&mut self, req: Value) -> Result<Value> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
        let mut data = serde_json::to_vec(&req).map_err(|_| "IPC_INVALID")?;
        data.push(b'\n');
        if data.len() > 524288 {
            return Err("IPC_LIMIT");
        }
        let mut bytes = vec![];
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
                return Err("STRATEGY_ERROR");
            }
            if reply["seq"] != self.seq {
                return Err("IPC_INVALID");
            }
            Ok(reply["result"].take())
        };
        tokio::select! {
        _=&mut self.output=>Err("OUTPUT_LIMIT"),
        v=tokio::time::timeout(std::time::Duration::from_millis(1500),rpc)=>v.map_err(|_|"WORKER_TIMEOUT")?
        }
    }
    pub async fn callback(&mut self, mut event: Value) -> Result<Vec<Intent>> {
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
            return Err("STATE_INVALID");
        }
        let items: Vec<Intent> =
            serde_json::from_value(result["intentions"].take()).map_err(|_| "IPC_INVALID")?;
        if items.len() > 16 || items.iter().any(|i| !i.valid()) {
            return Err("INTENT_INVALID");
        }
        Ok(items)
    }
}
#[cfg(unix)]
impl Drop for Session {
    fn drop(&mut self) {
        self.output.abort();
    }
}
pub async fn probe() -> Result<()> {
    static PROBE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = PROBE.try_lock().map_err(|_| "QUOTA_EXCEEDED")?;
    Session::start("probe".into(), json!({"probe":true}))
        .await
        .map(drop)
}
