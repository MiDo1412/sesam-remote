//! Kubernetes über `kubectl`: auf dem Server einer offenen Shell (kubectl, k3s, microk8s) oder mit dem kubectl dieses
//! Computers. Sesam installiert nichts und spricht nicht selbst mit der API; es gelten die Rechte aus der kubeconfig.
//! Shell, Protokoll und Beschreibung tippt die Oberfläche als Befehl in einen neuen Tab (src/kube.ts).
use russh::client::Handle;

use crate::ssh::{posix, Client};

/// Programme in dieser Reihenfolge; die Oberfläche nennt nur die Nummer. sudo nur ohne Rückfrage.
pub const TOOLS: &[&str] = &["kubectl", "k3s kubectl", "microk8s kubectl", "sudo -n kubectl", "sudo -n k3s kubectl", "sudo -n microk8s kubectl"];
/// Nicht interaktive SSH-Befehle kennen oft nur einen kurzen PATH.
const PATH: &str = "PATH=$PATH:/usr/local/bin:/snap/bin:/opt/homebrew/bin:$HOME/.local/bin:$HOME/bin";

/// Wo kubectl läuft.
pub enum Via<'a> {
    Ssh(&'a Handle<Client>),
    Local,
}

/// Context, Namespace, Namen: nur Zeichen, die weder in sh noch in cmd oder PowerShell etwas bedeuten.
fn word(s: &str) -> Result<&str, String> {
    let ok = !s.is_empty() && s.len() <= 253 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-:/@".contains(c));
    ok.then_some(s).ok_or_else(|| format!("Kubernetes: Name «{s}» enthält Zeichen, die Sesam nicht weitergibt"))
}

async fn run(via: &Via<'_>, tool: usize, args: &[&str]) -> Result<String, String> {
    let tool = TOOLS.get(tool).ok_or("Unbekanntes kubectl")?;
    let (code, out, err) = match via {
        Via::Ssh(h) => {
            debug_assert!(args.iter().all(|a| !a.contains(['\'', '"', '$', '`', ' '])), "{args:?}");
            let line = args.iter().map(|a| if a.contains(['*', '[', '(', '=']) { format!("\"{a}\"") } else { a.to_string() }).collect::<Vec<_>>().join(" ");
            let o = crate::scp::Remote::run(*h, posix(&format!("{PATH}; {tool} --request-timeout=15s {line}"))).await?;
            (o.code, o.out, o.err)
        }
        Via::Local => local(args).await?,
    };
    if code == 0 {
        return Ok(String::from_utf8_lossy(&out).into_owned());
    }
    // kubectl wiederholt Verbindungsfehler mehrfach (memcache.go); die letzte Zeile sagt, was los ist.
    let err = String::from_utf8_lossy(&err);
    Err(err.lines().rfind(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).unwrap_or_else(|| format!("kubectl meldet Fehler {code}")))
}

#[cfg(not(target_os = "ios"))]
async fn local(args: &[&str]) -> Result<(u32, Vec<u8>, Vec<u8>), String> {
    let mut c = std::process::Command::new("kubectl");
    c.arg("--request-timeout=15s").args(args).stdin(std::process::Stdio::null());
    // Aus dem Dock oder Startmenü gestartet, fehlen auf dem Mac die Ordner von Homebrew im PATH.
    #[cfg(unix)]
    c.env("PATH", format!("{}:/usr/local/bin:/opt/homebrew/bin:/snap/bin", std::env::var("PATH").unwrap_or_default()));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // kein Konsolenfenster
    let o = tokio::time::timeout(std::time::Duration::from_secs(40), tokio::task::spawn_blocking(move || c.output()))
        .await
        .map_err(|_| "kubectl antwortet nicht".to_string())?
        .map_err(|e| e.to_string())?
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "kubectl ist auf diesem Computer nicht installiert.".to_string() } else { format!("kubectl: {e}") })?;
    Ok((o.status.code().unwrap_or(1) as u32, o.stdout, o.stderr))
}
#[cfg(target_os = "ios")]
async fn local(_: &[&str]) -> Result<(u32, Vec<u8>, Vec<u8>), String> {
    Err("Auf dem iPad und iPhone gibt es kein kubectl; öffne eine Shell zu einem Server, der es hat.".into())
}

#[derive(serde::Serialize, Default, Debug, PartialEq)]
pub struct Cluster {
    /// Nummer in `TOOLS`.
    pub tool: usize,
    pub contexts: Vec<String>,
    pub context: String,
    /// Leer, wenn die Rechte zum Auflisten fehlen.
    pub namespaces: Vec<String>,
    /// Namespace aus der kubeconfig.
    pub namespace: String,
}

/// kubectl finden, das den Cluster erreicht, dazu Contexts und Namespaces.
pub async fn open(via: &Via<'_>, context: &str) -> Result<Cluster, String> {
    let tools = if matches!(via, Via::Local) { 1 } else { TOOLS.len() };
    let mut first = None;
    let mut found = None;
    for t in 0..tools {
        match with(via, t, context, "", &["get", "--raw", "/version"]).await {
            Ok(_) => {
                found = Some(t);
                break;
            }
            Err(e) => {
                // Fehlt nur das Programm, sagt die Meldung eines späteren mehr.
                if first.is_none() && !missing(&e) {
                    first = Some((t, e));
                }
            }
        }
    }
    let Some(tool) = found else {
        return Err(first.map(|(_, e)| format!("Kubernetes antwortet nicht: {e}")).unwrap_or_else(|| "Hier gibt es kein kubectl (auch nicht k3s oder microk8s).".into()));
    };
    let lines = |s: String| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>();
    let contexts = run(via, tool, &["config", "get-contexts", "-o", "name"]).await.map(lines).unwrap_or_default();
    let current = run(via, tool, &["config", "current-context"]).await.map(|s| s.trim().to_string()).unwrap_or_default();
    let context = if context.is_empty() { current } else { context.to_string() };
    let namespaces = with(via, tool, &context, "", &["get", "namespaces", "--no-headers", "-o", "custom-columns=N:.metadata.name"]).await.map(lines).unwrap_or_default();
    let namespace = with(via, tool, &context, "", &["config", "view", "--minify", "-o", "jsonpath={..namespace}"]).await.map(|s| s.trim().to_string()).unwrap_or_default();
    Ok(Cluster { tool, contexts, context, namespaces, namespace: if namespace.is_empty() { "default".into() } else { namespace } })
}

fn missing(e: &str) -> bool {
    e.contains("not found") && !e.contains("the server") || e.contains("sudo:") || e.contains("No such file") || e.contains("nicht installiert")
}

/// Mit Context und Namespace (`*` = alle).
async fn with(via: &Via<'_>, tool: usize, context: &str, ns: &str, args: &[&str]) -> Result<String, String> {
    let ctx = if context.is_empty() { String::new() } else { format!("--context={}", word(context)?) };
    let nsa = if ns.is_empty() || ns == "*" { String::new() } else { format!("--namespace={}", word(ns)?) };
    let mut all: Vec<&str> = [ctx.as_str(), nsa.as_str()].into_iter().filter(|a| !a.is_empty()).collect();
    all.extend(args);
    if ns == "*" {
        all.push("--all-namespaces");
    }
    run(via, tool, &all).await
}

#[derive(serde::Serialize, Debug, PartialEq, Clone)]
pub struct Item {
    /// pod, deployment, statefulset, daemonset, service
    pub kind: String,
    pub ns: String,
    pub name: String,
    /// «Running», «CrashLoopBackOff», Diensttyp …
    pub state: String,
    /// Bereit von Soll, z. B. (1, 2); (0, 0) ohne Angabe.
    pub ready: (u32, u32),
    pub restarts: u32,
    /// Erstellt, RFC 3339.
    pub created: String,
    /// Container des Pods bzw. Ports des Dienstes.
    pub parts: Vec<String>,
    pub node: String,
}

const PODS: &str = "custom-columns=A:.metadata.namespace,B:.metadata.name,C:.status.phase,D:.status.containerStatuses[*].ready,E:.status.containerStatuses[*].restartCount,F:.metadata.creationTimestamp,G:.spec.containers[*].name,H:.spec.nodeName,I:.status.containerStatuses[*].state.waiting.reason,J:.metadata.deletionTimestamp,K:.status.containerStatuses[*].state.terminated.reason";
const WORK: &str = "custom-columns=A:.kind,B:.metadata.namespace,C:.metadata.name,D:.spec.replicas,E:.status.readyReplicas,F:.status.desiredNumberScheduled,G:.status.numberReady,H:.metadata.creationTimestamp";
const SVC: &str = "custom-columns=A:.metadata.namespace,B:.metadata.name,C:.spec.type,D:.spec.ports[*].port,E:.metadata.creationTimestamp";

pub async fn list(via: &Via<'_>, tool: usize, context: &str, ns: &str, kind: &str) -> Result<Vec<Item>, String> {
    let (what, cols, parse): (_, _, fn(&[&str]) -> Option<Item>) = match kind {
        "pods" => ("pods", PODS, pod),
        "work" => ("deployments,statefulsets,daemonsets", WORK, work),
        "services" => ("services", SVC, service),
        _ => return Err("Unbekannte Liste".into()),
    };
    let out = with(via, tool, context, ns, &["get", what, "--no-headers", "-o", cols]).await?;
    Ok(rows(&out, parse))
}

fn rows(out: &str, parse: fn(&[&str]) -> Option<Item>) -> Vec<Item> {
    out.lines().filter_map(|l| parse(&l.split_whitespace().collect::<Vec<_>>())).collect()
}
fn none(s: &str) -> &str {
    if s == "<none>" { "" } else { s }
}
fn many(s: &str) -> Vec<String> {
    none(s).split(',').filter(|x| !x.is_empty()).map(String::from).collect()
}
fn pod(c: &[&str]) -> Option<Item> {
    let [ns, name, phase, ready, restarts, created, parts, node, waiting, deleted, ended] = c else { return None };
    let up = many(ready);
    let state = if !none(deleted).is_empty() {
        "Terminating".to_string()
    } else {
        // Der Grund sagt mehr als «Pending» oder «Running» (CrashLoopBackOff, ImagePullBackOff, Error).
        many(waiting).into_iter().chain(many(ended).into_iter().filter(|r| r != "Completed")).next().unwrap_or_else(|| phase.to_string())
    };
    Some(Item {
        kind: "pod".into(),
        ns: ns.to_string(),
        name: name.to_string(),
        state,
        ready: (up.iter().filter(|r| *r == "true").count() as u32, many(parts).len() as u32),
        restarts: many(restarts).iter().filter_map(|r| r.parse::<u32>().ok()).sum(),
        created: created.to_string(),
        parts: many(parts),
        node: none(node).to_string(),
    })
}
fn work(c: &[&str]) -> Option<Item> {
    let [kind, ns, name, want, ready, dwant, dready, created] = c else { return None };
    let n = |a: &str, b: &str| none(a).parse().or_else(|_| none(b).parse()).unwrap_or(0);
    let ready = (n(ready, dready), n(want, dwant));
    let state = if ready.1 == 0 { "Angehalten" } else if ready.0 >= ready.1 { "Bereit" } else { "Nicht bereit" };
    Some(Item { kind: kind.to_lowercase(), ns: ns.to_string(), name: name.to_string(), state: state.into(), ready, restarts: 0, created: created.to_string(), parts: vec![], node: String::new() })
}
fn service(c: &[&str]) -> Option<Item> {
    let [ns, name, ty, ports, created] = c else { return None };
    Some(Item { kind: "service".into(), ns: ns.to_string(), name: name.to_string(), state: ty.to_string(), ready: (0, 0), restarts: 0, created: created.to_string(), parts: many(ports), node: String::new() })
}

/// Neu starten, skalieren, Pod löschen (sein Deployment ersetzt ihn).
pub async fn act(via: &Via<'_>, tool: usize, context: &str, ns: &str, kind: &str, name: &str, action: &str, replicas: u32) -> Result<String, String> {
    let target = format!("{kind}/{}", word(name)?);
    let work = ["deployment", "statefulset", "daemonset"].contains(&kind);
    let n = format!("--replicas={replicas}");
    let args: Vec<&str> = match action {
        "restart" if work => vec!["rollout", "restart", &target],
        "scale" if work && kind != "daemonset" && replicas <= 1000 => vec!["scale", &target, &n],
        "delete" if kind == "pod" => vec!["delete", &target, "--wait=false"],
        _ => return Err("Unbekannte Aktion".into()),
    };
    if ns.is_empty() || ns == "*" {
        return Err("Namespace fehlt".into());
    }
    with(via, tool, context, ns, &args).await.map(|s| s.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_lesen() {
        let p = rows(
            "shop api-7d9f-abc Running true,false 3,1 2026-12-20T10:00:00Z api,proxy node1 CrashLoopBackOff <none> <none>\nshop web-1 Running true 0 2026-12-20T10:00:00Z nginx node1 <none> <none> <none>\nshop alt Running true 0 2026-12-20T10:00:00Z a node1 <none> 2026-12-21T10:00:00Z <none>\nshop job-1 Succeeded false 0 2026-12-20T10:00:00Z j node1 <none> <none> Completed\n",
            pod,
        );
        assert_eq!((p[0].state.as_str(), p[0].ready, p[0].restarts, p[0].parts.len()), ("CrashLoopBackOff", (1, 2), 4, 2));
        assert_eq!((p[1].state.as_str(), p[1].ready), ("Running", (1, 1)));
        assert_eq!(p[2].state, "Terminating");
        assert_eq!(p[3].state, "Succeeded");
        let w = rows("Deployment shop api 3 2 <none> <none> 2026-12-20T10:00:00Z\nDaemonSet kube-system proxy <none> <none> 4 4 2026-12-20T10:00:00Z\nDeployment shop alt 0 <none> <none> <none> 2026-12-20T10:00:00Z\n", work);
        assert_eq!((w[0].ready, w[0].state.as_str()), ((2, 3), "Nicht bereit"));
        assert_eq!((w[1].ready, w[1].kind.as_str()), ((4, 4), "daemonset"));
        assert_eq!(w[2].state, "Angehalten");
        assert_eq!(rows("default web ClusterIP 80,443 2026-12-20T10:00:00Z\n", service)[0].parts, ["80", "443"]);
    }

    #[test]
    fn namen_ohne_sonderzeichen() {
        assert!(word("arn:aws:eks:eu-central-1:123:cluster/shop").is_ok() && word("kind-kind").is_ok());
        for bad in ["", "-A", "a b", "x;id", "a'b", "$(id)", "a|b", "%PATH%"] {
            assert!(word(bad).is_err(), "{bad}");
        }
        assert!(PATH.find('\'').is_none());
    }

    /// `SESAM_TEST_SSH` mit kubectl auf dem Server und einem Deployment `sesam-test` in `default`.
    #[tokio::test]
    #[ignore]
    async fn echter_cluster() {
        let h = crate::ssh::test_handle(Default::default()).await;
        let via = Via::Ssh(&h);
        let c = open(&via, "").await.unwrap();
        println!("{c:?}");
        assert!(c.namespaces.contains(&"kube-system".into()) && c.namespace == "default" && c.contexts.contains(&c.context));
        for k in ["pods", "work", "services"] {
            let l = list(&via, c.tool, &c.context, "*", k).await.unwrap();
            println!("{k}: {l:#?}");
            assert!(!l.is_empty(), "{k}");
        }
        assert!(act(&via, c.tool, &c.context, "default", "deployment", "sesam-test", "scale", 2).await.unwrap().contains("scaled"));
        assert!(act(&via, c.tool, &c.context, "default", "deployment", "sesam-test", "restart", 0).await.unwrap().contains("restarted"));
        let w = list(&via, c.tool, &c.context, "default", "work").await.unwrap();
        assert_eq!(w.iter().find(|w| w.name == "sesam-test").unwrap().ready.1, 2);
        assert!(list(&via, c.tool, "gibtsnicht", "default", "pods").await.is_err());
    }
}
