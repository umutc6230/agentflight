use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskResult {
    pub text: String,
    pub count: usize,
}

#[derive(Clone, Default)]
pub(crate) struct CustomRules(Vec<Regex>);

impl CustomRules {
    pub(crate) fn load(path: &std::path::Path) -> crate::Result<Self> {
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let patterns: Vec<String> = serde_json::from_slice(&data)?;
        let mut rules = Vec::new();
        for (index, pattern) in patterns.iter().enumerate() {
            let rule = Regex::new(pattern).ok().filter(|r| !r.is_match("")).ok_or_else(||
                crate::AgentFlightError::InvalidInput(format!("Invalid masking rule {}", index + 1)))?;
            rules.push(rule);
        }
        Ok(Self(rules))
    }

    /// Ozel kurallari dosya farki metinlerine uygular; maskelenen sayisini dondurur.
    pub(crate) fn apply_to_changes(&self, changes: &mut [crate::db::FileChangeRecord]) -> usize {
        let mut total = 0;
        for change in changes {
            for text in [&mut change.before_content, &mut change.after_content].into_iter().flatten() {
                let mut result = MaskResult { text: std::mem::take(text), count: 0 };
                self.apply(&mut result);
                *text = result.text;
                total += result.count;
                change.has_masked_secrets |= result.count > 0;
            }
        }
        total
    }

    pub(crate) fn apply(&self, result: &mut MaskResult) {
        for rule in &self.0 {
            let masked = rule.replace_all(&result.text, |_: &regex::Captures| {
                result.count += 1;
                "[MASKED:CUSTOM]"
            });
            if let std::borrow::Cow::Owned(text) = masked { result.text = text; }
        }
    }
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
            // .env / YAML / JSON / config icindeki sir atamalari (anahtar adi sir gibi gorunuyorsa)
            (
                "SECRET_VALUE",
                r#"(?i)((?:\bexport\s+)?["']?[A-Za-z0-9_\-\.]*(?:api[_\-]?key|secret|token|password|passwd|pwd|private[_\-]?key|access[_\-]?key|auth[_\-]?key|credential)[A-Za-z0-9_\-]*["']?\s*[:=]\s*["']?)([^\s"',;}\]\r\n#]{6,})(["']?)"#,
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
            "SECRET_VALUE" => rule
                .regex
                .replace_all(&current, |caps: &regex::Captures| {
                    let val = &caps[2];
                    // Zaten maskelenmis veya tamamen sayisal degerler (max_tokens: 100000 gibi) sir degildir
                    if val.starts_with("[MASKED:") || val.chars().all(|c| c.is_ascii_digit()) {
                        return caps[0].to_string();
                    }
                    rule_hits += 1;
                    format!("{}[MASKED:SECRET_VALUE]{}", &caps[1], &caps[3])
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

/// Akan ciktiyi satir satir maskeler; satirlara bolunmus PEM ozel anahtarlarini da yakalar.
#[derive(Debug, Default)]
pub struct LineMasker {
    in_private_key: bool,
}

impl LineMasker {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn observe_pem_boundaries(&mut self, chunk: &str) {
        static BOUNDARY: OnceLock<Regex> = OnceLock::new();
        let re = BOUNDARY.get_or_init(|| Regex::new(r"(?i)-----(BEGIN|END) [A-Z0-9 ]*PRIVATE KEY-----").unwrap());
        for caps in re.captures_iter(chunk) {
            self.in_private_key = caps[1].eq_ignore_ascii_case("BEGIN");
        }
    }

    pub fn mask_line(&mut self, line: &str) -> MaskResult {
        let upper = line.to_ascii_uppercase();
        let has_begin = upper.contains("-----BEGIN") && upper.contains("PRIVATE KEY-----");
        let has_end = upper.contains("-----END") && upper.contains("PRIVATE KEY-----");

        if self.in_private_key {
            if has_end {
                self.in_private_key = false;
            }
            // Anahtar govdesi hicbir sekilde kaydedilmez
            return MaskResult {
                text: "[MASKED:PRIVATE_KEY]".to_string(),
                count: 0,
            };
        }
        if has_begin && !has_end {
            self.in_private_key = true;
            return MaskResult {
                text: "[MASKED:PRIVATE_KEY]".to_string(),
                count: 1,
            };
        }
        mask_secrets(line)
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
    fn masks_json_yaml_and_lowercase_assignments() {
        let res = mask_secrets(r#"{"apiKey": "abcd1234efgh5678ijkl", "password": "hunter2hunter2"}"#);
        assert_eq!(res.count, 2, "{}", res.text);
        assert!(!res.text.contains("abcd1234efgh"));
        assert!(!res.text.contains("hunter2hunter2"));

        let yaml = mask_secrets("  client_secret: s3cr3tValue99");
        assert_eq!(yaml.count, 1);
        assert!(!yaml.text.contains("s3cr3tValue99"));
    }

    #[test]
    fn numeric_values_are_not_secrets() {
        let res = mask_secrets("max_tokens: 100000");
        assert_eq!(res.count, 0);
        assert_eq!(res.text, "max_tokens: 100000");
    }

    #[test]
    fn line_masker_hides_multiline_private_key() {
        let mut m = LineMasker::new();
        let lines = [
            "anahtar:",
            "-----BEGIN RSA PRIVATE KEY-----",
            "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7",
            "dGVzdGtleWJvZHk=",
            "-----END RSA PRIVATE KEY-----",
            "bitti",
        ];
        let out: Vec<String> = lines.iter().map(|l| m.mask_line(l).text).collect();
        assert_eq!(out[0], "anahtar:");
        assert!(out[1..5].iter().all(|l| l == "[MASKED:PRIVATE_KEY]"));
        assert_eq!(out[5], "bitti");
    }

    #[test]
    fn keeps_normal_text_untouched() {
        let sample = "Merhaba Dunya! Dosya guncellendi: src/main.rs (42 satir)";
        let res = mask_secrets(sample);
        assert_eq!(res.count, 0);
        assert_eq!(res.text, sample);
    }
}
