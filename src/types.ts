export interface AgentProfile {
  id: string;
  name: string;
  default_binary: string;
  description: string;
  badge_color: string;
}

export interface SessionRecord {
  id: string;
  agent_profile: string;
  command: string;
  cwd: string;
  started_at: string;
  ended_at: string | null;
  exit_code: number | null;
  status: "running" | "completed" | "failed" | "interrupted" | "aborted" | string;
  masked_secret_count: number;
}

export interface SessionSummary {
  session: SessionRecord;
  event_count: number;
  error_count: number;
  file_change_count: number;
}

export interface EventRecord {
  id: number;
  session_id: string;
  seq: number;
  timestamp: string;
  kind: "command" | "stdout" | "stderr" | "error" | "file_change" | "system" | string;
  content: string;
  is_error: boolean;
}

export interface FileChangeRecord {
  id: number;
  session_id: string;
  timestamp: string;
  rel_path: string;
  change_type: "created" | "modified" | "deleted" | string;
  before_content: string | null;
  after_content: string | null;
  before_hash: string | null;
  after_hash: string | null;
  is_binary: boolean;
  has_masked_secrets: boolean;
  size_bytes: number;
  rolled_back: boolean;
  /** Ham yedek var ve birebir geri alinabilir */
  restorable: boolean;
}

export interface SessionDetail {
  summary: SessionSummary;
  events: EventRecord[];
  file_changes: FileChangeRecord[];
}

export interface DiffLine {
  kind: "equal" | "insert" | "delete";
  old_line: number | null;
  new_line: number | null;
  content: string;
}

export interface RunResult {
  session_id: string;
  exit_code: number | null;
  status: string;
  file_change_count: number;
  error_count: number;
  masked_secret_count: number;
}

export interface FlightFinished {
  session_id: string;
  result: RunResult | null;
  error: string | null;
}
