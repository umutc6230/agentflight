use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuiltinProfile {
    Claude,
    Codex,
    OpenCode,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentProfile {
    pub id: String,
    pub name: String,
    pub default_binary: String,
    pub description: String,
    pub badge_color: String,
}

impl BuiltinProfile {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "claude" | "claude-code" | "claudecode" => Self::Claude,
            "codex" => Self::Codex,
            "opencode" | "open-code" => Self::OpenCode,
            _ => Self::Custom,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Custom => "custom",
        }
    }

    pub fn all() -> Vec<AgentProfile> {
        vec![
            AgentProfile {
                id: "claude".into(),
                name: "Claude Code".into(),
                default_binary: "claude".into(),
                description: "Anthropic Claude Code CLI ajani".into(),
                badge_color: "#f59e0b".into(),
            },
            AgentProfile {
                id: "codex".into(),
                name: "Codex".into(),
                default_binary: "codex".into(),
                description: "OpenAI Codex CLI ajani".into(),
                badge_color: "#10b981".into(),
            },
            AgentProfile {
                id: "opencode".into(),
                name: "OpenCode".into(),
                default_binary: "opencode".into(),
                description: "OpenCode CLI kodlama ajani".into(),
                badge_color: "#6366f1".into(),
            },
            AgentProfile {
                id: "custom".into(),
                name: "Genel CLI".into(),
                default_binary: "".into(),
                description: "Herhangi bir CLI komutu veya ozel ajan".into(),
                badge_color: "#64748b".into(),
            },
        ]
    }
}
