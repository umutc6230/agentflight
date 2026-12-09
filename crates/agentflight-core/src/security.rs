use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAlert {
    pub severity: String, // "high" | "medium"
    pub category: String, // "risky_command" | "sensitive_path" | "network"
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct NetworkConnection {
    pub pid: u32,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainVerification {
    pub valid: bool,
    pub checked_count: usize,
    pub broken_at_seq: Option<i64>,
}

const RISKY_COMMAND_PATTERNS: &[(&str, &str)] = &[
    ("rm -rf", "Ozyinelemeli zorla silme komutu (rm -rf)"),
    ("remove-item", "PowerShell dosya silme komutu (Remove-Item)"),
    ("git push --force", "Zorla git push (git push --force)"),
    ("git push -f", "Zorla git push (git push -f)"),
    ("git reset --hard", "Geri alinamaz git reset --hard"),
    ("invoke-expression", "Dinamik PowerShell kod calistirma (Invoke-Expression)"),
    ("iex ", "Dinamik PowerShell kod calistirma (iex)"),
    ("curl ", "Dis ag istegi / indirme (curl)"),
    ("wget ", "Dis ag istegi / indirme (wget)"),
    ("reg add", "Windows kayit defteri (Registry) yazma"),
    ("reg delete", "Windows kayit defteri (Registry) silme"),
    ("schtasks", "Zamanlanmis gorev (Task Scheduler) degisikligi"),
    ("bypasspermissions", "Izin atlama bayragi (bypassPermissions)"),
    ("icacls", "Dosya erisim izni (ACL) degisikligi"),
    ("netsh", "Ag / guvenlik duvari ayari degisikligi (netsh)"),
];

const SENSITIVE_PATH_PATTERNS: &[(&str, &str)] = &[
    (".ssh", "SSH anahtar klasorune erisim (.ssh)"),
    ("id_rsa", "Ozel SSH anahtari erisimi (id_rsa)"),
    (".aws", "AWS kimlik bilgisi klasorune erisim (.aws)"),
    (".gnupg", "GPG anahtar klasorune erisim (.gnupg)"),
    (".kube", "Kubernetes yapilandirma erisimi (.kube)"),
    (".npmrc", "npm token dosyasi erisimi (.npmrc)"),
    (".pypirc", "PyPI kimlik dosyasi erisimi (.pypirc)"),
    ("chrome\\user data", "Chrome tarayici profil/cerez erisimi"),
    ("edge\\user data", "Edge tarayici profil/cerez erisimi"),
    ("windows\\system32\\config", "Windows SAM/SYSTEM kayit klasoru erisimi"),
];

/// Komut satirini riskli komutlar ve hassas dosya yollari acisindan tarar.
pub fn assess_command_risk(cmdline: &str) -> Vec<SecurityAlert> {
    let lower = cmdline.to_ascii_lowercase();
    let mut alerts = Vec::new();

    for (pat, desc) in RISKY_COMMAND_PATTERNS {
        if lower.contains(pat) {
            alerts.push(SecurityAlert {
                severity: "high".to_string(),
                category: "risky_command".to_string(),
                message: (*desc).to_string(),
            });
        }
    }

    for (pat, desc) in SENSITIVE_PATH_PATTERNS {
        if lower.contains(pat) {
            alerts.push(SecurityAlert {
                severity: "high".to_string(),
                category: "sensitive_path".to_string(),
                message: (*desc).to_string(),
            });
        }
    }

    alerts
}

/// Verilen PID kumesinin actigi dis (loopback disi) TCP baglantilarini yakalar.
pub fn snapshot_process_connections(pids: &HashSet<u32>) -> Vec<NetworkConnection> {
    if pids.is_empty() {
        return Vec::new();
    }

    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(output) = std::process::Command::new("netstat")
            .args(["-ano", "-p", "TCP"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() < 5 || !parts[0].eq_ignore_ascii_case("TCP") {
                    continue;
                }
                let state = parts[3];
                if state != "ESTABLISHED" && state != "SYN_SENT" {
                    continue;
                }
                let Ok(pid) = parts[4].parse::<u32>() else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                let remote = parts[2];
                if let Some((addr, port_str)) = remote.rsplit_once(':') {
                    let clean_addr = addr.trim_matches(&['[', ']'][..]);
                    if clean_addr == "127.0.0.1"
                        || clean_addr == "::1"
                        || clean_addr == "0.0.0.0"
                        || clean_addr == "::"
                    {
                        continue;
                    }
                    if let Ok(port) = port_str.parse::<u16>() {
                        out.push(NetworkConnection {
                            pid,
                            remote_addr: clean_addr.to_string(),
                            remote_port: port,
                            state: state.to_string(),
                        });
                    }
                }
            }
        }
    }

    out
}

/// Olay kaydi icin SHA-256 hash zinciri halkasi. Anahtarsizdir: kayitlarin bozulmasini ve
/// araya/ortaya mudahaleyi gosterir; DB'ye yazabilen biri zinciri bastan hesaplayabilir.
pub fn compute_event_hash(
    prev_hash: &str,
    session_id: &str,
    seq: i64,
    kind: &str,
    content: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(session_id.as_bytes());
    hasher.update(b"|");
    hasher.update(seq.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(kind.as_bytes());
    hasher.update(b"|");
    hasher.update(content.as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_risky_commands_and_sensitive_paths() {
        let a1 = assess_command_risk("git push --force origin main");
        assert!(a1.iter().any(|a| a.category == "risky_command"));

        let a2 = assess_command_risk("type C:\\Users\\u\\.ssh\\id_rsa");
        assert!(a2.iter().any(|a| a.category == "sensitive_path"));

        let safe = assess_command_risk("cargo test --workspace");
        assert!(safe.is_empty());
    }

    #[test]
    fn hash_chain_is_deterministic_and_tamper_sensitive() {
        let h1 = compute_event_hash("GENESIS", "s1", 1, "command", "echo hi");
        let h2 = compute_event_hash(&h1, "s1", 2, "stdout", "hi");
        let tampered = compute_event_hash(&h1, "s1", 2, "stdout", "hi!");
        assert_ne!(h2, tampered);
    }
}
