use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffLineKind {
    Equal,
    Insert,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub content: String,
}

/// Iki metin arasindaki satir bazli farki hesaplar.
pub fn compute_line_diff(before: &str, after: &str) -> Vec<DiffLine> {
    let diff = TextDiff::from_lines(before, after);
    let mut lines = Vec::new();
    let mut old_num = 1usize;
    let mut new_num = 1usize;

    for change in diff.iter_all_changes() {
        let content = change.value().trim_end_matches(&['\r', '\n'][..]).to_string();
        match change.tag() {
            ChangeTag::Equal => {
                lines.push(DiffLine {
                    kind: DiffLineKind::Equal,
                    old_line: Some(old_num),
                    new_line: Some(new_num),
                    content,
                });
                old_num += 1;
                new_num += 1;
            }
            ChangeTag::Delete => {
                lines.push(DiffLine {
                    kind: DiffLineKind::Delete,
                    old_line: Some(old_num),
                    new_line: None,
                    content,
                });
                old_num += 1;
            }
            ChangeTag::Insert => {
                lines.push(DiffLine {
                    kind: DiffLineKind::Insert,
                    old_line: None,
                    new_line: Some(new_num),
                    content,
                });
                new_num += 1;
            }
        }
    }

    lines
}
