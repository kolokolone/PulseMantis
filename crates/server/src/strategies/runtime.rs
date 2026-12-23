use super::*;
#[cfg(test)]
mod tests;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    instrument: String,
    side: String,
    kind: String,
    quantity: Option<String>,
    amount: Option<String>,
    limit: Option<String>,
    reason: String,
}
impl Intent {
    fn valid(&self, symbols: &[Value]) -> bool {
        symbols.iter().any(|s| s == &self.instrument)
            && matches!(self.side.as_str(), "BUY" | "SELL")
            && !self.reason.trim().is_empty()
            && self.reason.len() <= 256
            && matches!((&self.quantity,&self.amount),(Some(q),None)|(None,Some(q)) if synthetic::positive(q))
            && match self.kind.as_str() {
                "MARKET" => self.limit.is_none(),
                "LIMIT" => self.limit.as_deref().is_some_and(synthetic::positive),
                _ => false,
            }
    }
}

#[cfg(unix)]
async fn exchange(req: &Value) -> Option<Value> {
    use std::{
        os::{fd::AsRawFd, unix::net::UnixStream},
        process::Stdio,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut data = serde_json::to_vec(req).ok()?;
    data.push(b'\n');
    if data.len() > 524288 {
        return None;
    }
    let (parent, worker) = UnixStream::pair().ok()?;
    parent.set_nonblocking(true).ok()?;
    let mut stream = tokio::net::UnixStream::from_std(parent).ok()?;
    let fd = worker.as_raw_fd();
    let mut command = tokio::process::Command::new("/usr/local/bin/python");
    command
        .args(["-ISB", "/runtime/worker/execute.py"])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // SAFETY: dup2/fcntl only alter the child's descriptor table before exec;
    // the worker socket stays open in the parent until spawn succeeds.
    unsafe {
        command.pre_exec(move || {
            if fd != 3 && libc::dup2(fd, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let flags = libc::fcntl(3, libc::F_GETFD);
            if flags < 0 || libc::fcntl(3, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().ok()?;
    drop(worker);
    let mut stdout = child.stdout.take()?;
    let failure = |reason: &str| json!({"protocol":1,"sdk":1,"run_id":req["run_id"],"runtime":"3.13.18","result":reason});
    if stream.write_all(&data).await.is_err() || stream.shutdown().await.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return None;
    }
    let mut bytes = vec![];
    let mut output_bytes = 0usize;
    let read = {
        let mut protocol_stream = stream.take(32769);
        let protocol = protocol_stream.read_to_end(&mut bytes);
        let output = async {
            let mut buffer = [0u8; 8192];
            loop {
                match stdout.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => output_bytes = output_bytes.saturating_add(n),
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_millis(1500), async {
            tokio::join!(protocol, output)
        })
        .await
    };
    let failed = match read {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Some(if output_bytes > 32768 {
                failure("OUTPUT")
            } else {
                failure("TIMEOUT")
            });
        }
        Ok((Ok(_), ())) => false,
        Ok((Err(_), ())) => true,
    };
    if failed {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return None;
    }
    if bytes.len() > 32768 || output_bytes > 32768 {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Some(failure("OUTPUT"));
    }
    let status = tokio::time::timeout(std::time::Duration::from_millis(500), child.wait())
        .await
        .ok()?
        .ok()?;
    if !status.success() {
        return None;
    }
    serde_json::from_slice(&bytes)
        .ok()
        .or_else(|| Some(failure("OUTPUT")))
}
#[cfg(not(unix))]
async fn exchange(_: &Value) -> Option<Value> {
    None
}

fn diagnostic(category: &str, stage: &str, line: u64, column: u64) -> Value {
    let message = match category {
        "SYNTAX" => "Syntaxe Python incorrecte",
        "IMPORT" => "Seuls les imports déclarés du SDK sont autorisés",
        "CONTRACT" => "Vérifiez la classe Plan et les signatures du SDK",
        "TIMEOUT" => "Temps maximal dépassé",
        "OUTPUT" => "Sortie interdite ou excessive",
        "STATE" => "État non sérialisable ou trop volumineux",
        "INTENT" => "Intention non conforme",
        "MEMORY" => "Mémoire insuffisante",
        "EXCEPTION" => "Exception Python",
        "MANIFEST" => "Vérifiez SDK, paramètres, instruments, unité de temps et indicateurs",
        _ => "Réponse du worker invalide",
    };
    json!({"category":category,"stage":stage,"line":line,"column":column,"message":message})
}
fn check(req: &Value, reply: &Value) -> Option<Value> {
    if reply["protocol"] != 1
        || reply["sdk"] != 1
        || reply["run_id"] != req["run_id"]
        || reply["runtime"] != "3.13.18"
    {
        return None;
    }
    let result = &reply["result"];
    if let Some(kind) = result.as_str() {
        return matches!(kind, "TIMEOUT" | "OUTPUT").then(|| diagnostic(kind, "runtime", 1, 1));
    }
    if let Some(category) = result["category"].as_str() {
        let stage = result["stage"].as_str()?;
        if !matches!(
            category,
            "SYNTAX" | "IMPORT" | "CONTRACT" | "STATE" | "INTENT" | "MEMORY" | "EXCEPTION"
        ) || !matches!(
            stage,
            "syntax"
                | "imports"
                | "contract"
                | "state"
                | "on_start"
                | "on_bar"
                | "on_fill"
                | "on_stop"
        ) {
            return None;
        }
        return Some(diagnostic(
            category,
            stage,
            result["line"].as_u64()?.clamp(1, 65536),
            result["column"].as_u64()?.clamp(1, 65536),
        ));
    }
    let state = &result["state"];
    if result["callbacks"] != 4
        || state["version"] != 1
        || state["run_id"] != req["run_id"]
        || !state["data"].is_object()
        || state.to_string().len() > 8192
    {
        return None;
    }
    let intents: Vec<Intent> = serde_json::from_value(result["intentions"].clone()).ok()?;
    let symbols = req["instruments"].as_array()?;
    if intents.len() > 64 || intents.iter().any(|i| !i.valid(symbols)) {
        return Some(diagnostic("INTENT", "runtime", 1, 1));
    }
    Some(Value::Null)
}
pub async fn validate(draft: &Value, actor: &str) -> Result<Value, Failure> {
    static SLOT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = SLOT.try_lock().map_err(|_| Failure::Busy)?;
    let started = Instant::now();
    let run = Uuid::new_v4().to_string();
    let mut runtime = Value::Null;
    let diagnostic = match synthetic::request(&draft["draft"], &run) {
        Ok(req) => {
            let reply = tokio::time::timeout(std::time::Duration::from_secs(4), exchange(&req))
                .await
                .ok()
                .flatten()
                .ok_or(Failure::Unavailable)?;
            runtime = reply["runtime"].clone();
            check(&req, &reply).ok_or(Failure::Unavailable)?
        }
        Err(issue) => {
            let mut value = diagnostic("MANIFEST", "manifest", 1, 1);
            value["field"] = json!(issue.field);
            value["message"] = json!(issue.message);
            value
        }
    };
    let valid = diagnostic.is_null();
    Ok(
        json!({"validation_id":run,"strategy_id":draft["id"],"author":actor,"valid":valid,"hash":draft["hash"],"revision":draft["revision"],"diagnostics":if valid{vec![]}else{vec![diagnostic]},"sdk":1,"runtime":runtime,"indicator_version":indicators::VERSION,"synthetic":true,"duration_ms":started.elapsed().as_millis(),"created_ms":now()}),
    )
}
