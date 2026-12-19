use std::{path::Path, time::Duration};

use anyhow::Context;
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, sync::mpsc::UnboundedSender};

use super::process::{self, ChildProc, ProcLine, SpawnSpec};
use crate::platform::job::JobObject;

pub fn is_xhttp(outbound: &Value) -> bool {
    outbound["streamSettings"]["network"].as_str() == Some("xhttp")
}

pub async fn start(
    outbound: &Value,
    cwd: &Path,
    job: Option<&JobObject>,
    tx: &UnboundedSender<ProcLine>,
) -> anyhow::Result<(ChildProc, Value, u16)> {
    let job = job.context("Для Xray требуется Job Object")?;
    let exe = std::env::current_exe()?.with_file_name("xray.exe");
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let password = uuid::Uuid::new_v4().simple().to_string();
    let mut outbound = outbound.clone();
    if let Some(tls) = outbound["streamSettings"]["tlsSettings"].as_object() {
        let endpoint = format!("{}:{}|{}",
            outbound["settings"]["address"].as_str().unwrap_or_default(),
            outbound["settings"]["port"].as_u64().unwrap_or_default(),
            tls.get("serverName").and_then(Value::as_str).unwrap_or_default());
        // Тот же закреплённый сертификат конкретного узла, что и на Android.
        if !tls.contains_key("pinnedPeerCertSha256") &&
            crate::util::sha256_hex(endpoint.as_bytes()) == "42899446a964820c49e16ea8d6c51b2f85a7cfee2cb14a37bfb288cc1895f5d0" {
            let tls = &mut outbound["streamSettings"]["tlsSettings"];
            tls["pinnedPeerCertSha256"] = json!("e1c1026bda274d7dcd45b3791399df75de4ddd61876247e7d61b5c064e6303f7");
            tls["fingerprint"] = json!("chrome");
            tls["alpn"] = json!(["h2", "http/1.1"]);
        }
    }
    let config = json!({
        "log": {"loglevel":"none"},
        "inbounds":[{"listen":"127.0.0.1","port":port,"protocol":"socks",
            "settings":{"auth":"password","accounts":[{"user":"local","pass":password}],"udp":true}}],
        "outbounds":[outbound]
    });
    let config = serde_json::to_vec(&config)?;
    let mut spec = SpawnSpec::new("xray", exe, cwd.to_owned()).args(["run", "-format", "json", "-c", "stdin:"]);
    spec.pipe_stdin = true;
    drop(listener);
    let mut child = process::spawn(spec, Some(job), tx)?;
    let mut stdin = child.take_stdin().context("Не удалось открыть stdin Xray")?;
    tokio::time::timeout(Duration::from_secs(2), stdin.write_all(&config)).await??;
    drop(stdin);
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            anyhow::ensure!(child.is_running(), "Xray завершился при запуске XHTTP");
            if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                return Ok::<(), anyhow::Error>(());
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }).await??;
    let proxy = json!({"type":"socks","tag":"proxy","server":"127.0.0.1","server_port":port,
        "version":"5","username":"local","password":password});
    Ok((child, proxy, port))
}
