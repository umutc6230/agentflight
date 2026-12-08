use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskResult {
    pub text: String,
    pub count: usize,
}

struct SecretRule {
    label: &'static str,
    regex: Regex,
}

fn rules() -> &'static Vec<SecretRule> {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs: &[(&str, &str)] = &[
            // PEM Private Keys
            (
                "PRIVATE_KEY",
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            ),
            // Anthropic / OpenRouter / OpenAI keys
            ("ANTHROPIC_KEY", r"\bsk-ant-[A-Za-z0-9_\-]{16,}\b"),
            ("OPENROUTER_KEY", r"\bsk-or-v1-[A-Za-z0-9]{20,}\b"),
            ("OPENAI_KEY", r"\bsk-(?:proj-)?[A-Za-z0-9_\-]{20,}\b"),
            // GitHub tokens
            ("GITHUB_TOKEN", r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b"),
            ("GITHUB_PAT", r"\bgithub_pat_[A-Za-z0-9_]{20,}\b"),
            // Google API keys
            ("GOOGLE_API_KEY", r"\bAIza[0-9A-Za-z_\-]{30,}\b"),
            // AWS Access Key ID
            ("AWS_ACCESS_KEY", r"\bAKIA[0-9A-Z]{16}\b"),
            // Slack / Stripe / HuggingFace / Groq
            ("SLACK_TOKEN", r"\bxox[baprs]-[0-9A-Za-z\-]{10,}\b"),
            ("HF_TOKEN", r"\bhf_[A-Za-z0-9]{20,}\b"),
            ("GROQ_KEY", r"\bgsk_[A-Za-z0-9]{20,}\b"),
            // JWT
            (
                "JWT",
                r"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\b",
            ),
            // Bearer / Authorization headers
            (
                "BEARER_TOKEN",
                r"(?i)(Authorization\s*[:=]\s*Bearer\s+)[A-Za-z0-9\-\._~\+\/]+=*",
            ),
            // URL icindeki kullanici:sifre
            (
                "URL_CREDENTIAL",
                r"(?i)((?:postgres|postgresql|mysql|mongodb|redis|amqp|https?)://[^:\s/@]+:)([^@\s/]+)(@)",
            ),
            // .env / config satirlarindaki sir atamalari
            (
                "ENV_SECRET",
                r#"(?im)^(\s*(?:export\s+)?[A-Z0-9_]*(?:API_KEY|SECRET|TOKEN|PASSWORD|PASSWD|PRIVATE_KEY|ACCESS_KEY|AUTH_KEY)[A-Z0-9_]*\s*[:=]\s*["']?)([^\s"'\r\n#]{6,})(["']?)"#,
            ),
        ];

        defs.iter()
            .map(|(label, pat)| SecretRule {
                label,
                regex: Regex::new(pat).expect("gecerli secret regex"),
            })
            .collect()
    })
}

/// Metindeki API anahtarlari, tokenlar, parolalar ve ozel anahtarlari maskeler.
pub fn mask_secrets(input: &str) -> MaskResult {
    if input.is_empty() {
        return MaskResult {
            text: String::new(),
            count: 0,
        };
    }

    let mut current = input.to_string();
    let mut total_count = 0usize;

    for rule in rules() {
        let mut rule_hits = 0usize;
        let replaced = match rule.label {
            "BEARER_TOKEN" => rule
                .regex
                .replace_all(&current, |caps: &regex::Captures| {
                    rule_hits += 1;
                    format!("{}[MASKED:BEARER_TOKEN]", &caps[1])
                })
                .into_owned(),
            "URL_CREDENTIAL" => rule
                .regex
                .replace_all(&current, |caps: &regex::Captures| {
                    rule_hits += 1;
                    format!("{}[MASKED:PASSWORD]{}", &caps[1], &caps[3])
                })
                .into_owned(),
            "ENV_SECRET" => rule
                .regex
                .replace_all(&current, |caps: &regex::Captures| {
                    let val = &caps[2];
                    if val.starts_with("[MASKED:") {
                        return caps[0].to_string();
                    }
                    rule_hits += 1;
                    format!("{}[MASKED:ENV_SECRET]{}", &caps[1], &caps[3])
                })
                .into_owned(),
            label => rule
                .regex
                .replace_all(&current, |_caps: &regex::Captures| {
                    rule_hits += 1;
                    format!("[MASKED:{}]", label)
                })
                .into_owned(),
        };

        if rule_hits > 0 {
            total_count += rule_hits;
            current = replaced;
        }
    }

    MaskResult {
        text: current,
        count: total_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_api_keys_and_env_lines() {
        let sample = "export OPENAI_API_KEY=sk-proj-1234567890abcdef1234567890\n\
                      Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456\n\
                      ghp_abcdefghijklmnopqrstuvwxyz123456\n\
                      postgres://admin:supersecretpass@localhost:5432/app";

        let res = mask_secrets(sample);
        assert!(res.count >= 4, "en az 4 sir maskelenmeli, bulunan: {}", res.count);
        assert!(!res.text.contains("1234567890abcdef"));
        assert!(!res.text.contains("supersecretpass"));
        assert!(!res.text.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert!(res.text.contains("[MASKED:"));
    }

    #[test]
    fn keeps_normal_text_untouched() {
        let sample = "Merhaba Dunya! Dosya guncellendi: src/main.rs (42 satir)";
        let res = mask_secrets(sample);
        assert_eq!(res.count, 0);
        assert_eq!(res.text, sample);
    }
}
