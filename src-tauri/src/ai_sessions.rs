//! Local AI coding session researcher and annotator.
//!
//! Discovers conversation history across major local AI coding agents and IDEs
//! (Claude Code, OpenAI Codex, Antigravity, Gemini CLI, Cline, Roo Code,
//! Kilo Code, GitHub Copilot Chat, Cursor, Continue, Windsurf Cascade, Aider),
//! extracts what each session worked on and when it stopped being used,
//! overlays persistent user notes and keep-locks (`ai-session-notes.json`),
//! and exports structured JSON, HTML, badge JSON, and OASIS SARIF v2.1.0 (`SLC020`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::sizer;

pub const DEFAULT_STALE_DAYS: u64 = 14;
const MAX_HEAD_LINES: usize = 80;
const TAIL_WINDOW_BYTES: u64 = 64 * 1024;
const MAX_JSON_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiSessionNote {
    pub session_id: String,
    pub note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned_keep: bool,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct NotesStore {
    #[serde(default)]
    notes: BTreeMap<String, AiSessionNote>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiSessionEntry {
    pub id: String,
    pub session_key: String,
    pub agent: String,
    pub agent_label: String,
    pub title: String,
    pub summary: String,
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    pub workspace: Option<String>,
    pub workspace_exists: bool,
    pub git_branch: Option<String>,
    pub model: Option<String>,
    pub artifacts: Vec<String>,
    pub primary_path: PathBuf,
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub turn_count: u32,
    pub started_at: u64,
    pub last_active_at: u64,
    pub idle_hours: u64,
    pub idle_days: u64,
    pub status: String,
    pub verdict: String,
    pub user_note: String,
    pub user_tags: Vec<String>,
    pub pinned_keep: bool,
    pub note_updated_at: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentBucket {
    pub agent: String,
    pub label: String,
    pub count: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiSessionReport {
    pub scanned_at: u64,
    pub stale_days: u64,
    pub total_count: usize,
    pub total_bytes: u64,
    pub active_count: usize,
    pub abandoned_count: usize,
    pub abandoned_bytes: u64,
    pub orphaned_count: usize,
    pub annotated_count: usize,
    pub pinned_count: usize,
    pub agents: Vec<AgentBucket>,
    pub sessions: Vec<AiSessionEntry>,
}

pub fn default_notes_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("vn.salyyy.slclean").join("ai-session-notes.json"))
}

pub fn load_notes_from(path: &Path) -> BTreeMap<String, AiSessionNote> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str::<NotesStore>(&raw)
        .map(|s| s.notes)
        .unwrap_or_default()
}

pub fn save_notes_to(path: &Path, notes: &BTreeMap<String, AiSessionNote>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create notes dir failed: {e}"))?;
    }
    let store = NotesStore {
        notes: notes.clone(),
    };
    let json = serde_json::to_string_pretty(&store).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("write notes tmp failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("commit notes file failed: {e}"))?;
    Ok(())
}

pub fn upsert_note_at(
    path: &Path,
    session_id: &str,
    note: String,
    tags: Vec<String>,
    pinned_keep: bool,
) -> Result<AiSessionNote, String> {
    let trimmed_id = session_id.trim();
    if trimmed_id.is_empty() {
        return Err("session_id cannot be empty".into());
    }
    let clean_note = note.trim().to_string();
    let clean_tags: Vec<String> = tags
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let entry = AiSessionNote {
        session_id: trimmed_id.to_string(),
        note: clean_note,
        tags: clean_tags,
        pinned_keep,
        updated_at: now_epoch(),
    };
    let mut map = load_notes_from(path);
    if entry.note.is_empty() && entry.tags.is_empty() && !entry.pinned_keep {
        map.remove(trimmed_id);
    } else {
        map.insert(trimmed_id.to_string(), entry.clone());
    }
    save_notes_to(path, &map)?;
    Ok(entry)
}

pub fn save_note_default(
    session_id: &str,
    note: String,
    tags: Vec<String>,
    pinned_keep: bool,
) -> Result<AiSessionNote, String> {
    let path = default_notes_path().ok_or_else(|| "cannot resolve config directory".to_string())?;
    upsert_note_at(&path, session_id, note, tags, pinned_keep)
}

pub fn delete_note_at(path: &Path, session_id: &str) -> Result<(), String> {
    let mut map = load_notes_from(path);
    map.remove(session_id.trim());
    save_notes_to(path, &map)
}

pub fn delete_note_default(session_id: &str) -> Result<(), String> {
    let path = default_notes_path().ok_or_else(|| "cannot resolve config directory".to_string())?;
    delete_note_at(&path, session_id)
}

pub fn scan_default(extra_roots: &[PathBuf], stale_days: u64) -> AiSessionReport {
    let home = dirs::home_dir();
    let config_dir = dirs::config_dir();
    let notes_path = default_notes_path();
    scan_with_env(
        home.as_deref(),
        config_dir.as_deref(),
        extra_roots,
        notes_path.as_deref(),
        stale_days,
        now_epoch(),
    )
}

pub fn scan_with_env(
    home: Option<&Path>,
    config_dir: Option<&Path>,
    extra_roots: &[PathBuf],
    notes_path: Option<&Path>,
    stale_days: u64,
    now: u64,
) -> AiSessionReport {
    let stale_days = stale_days.max(1);
    let notes = notes_path.map(load_notes_from).unwrap_or_default();
    let mut raw: Vec<RawSession> = Vec::new();

    if let Some(h) = home {
        scan_claude_code(h, &mut raw);
        scan_codex(h, config_dir, &mut raw);
        scan_antigravity(h, &mut raw);
        scan_gemini_cli(h, &mut raw);
        scan_cursor_cli(h, &mut raw);
        scan_continue(h, &mut raw);
        scan_windsurf_cascade(h, config_dir, &mut raw);
        scan_aider(h, extra_roots, &mut raw);
    }

    if let Some(cfg) = config_dir {
        scan_cline_family(cfg, &mut raw);
        scan_copilot_chat(cfg, &mut raw);
        scan_cursor_workspaces(cfg, &mut raw);
    }

    let mut seen_ids = BTreeSet::new();
    let mut sessions: Vec<AiSessionEntry> = Vec::with_capacity(raw.len());
    for item in raw {
        let entry = finalize_session(item, &notes, stale_days, now);
        if seen_ids.insert(entry.id.clone()) {
            sessions.push(entry);
        }
    }

    sessions.sort_by(|a, b| {
        b.last_active_at
            .cmp(&a.last_active_at)
            .then_with(|| b.bytes.cmp(&a.bytes))
    });

    let mut total_bytes = 0u64;
    let mut active_count = 0usize;
    let mut abandoned_count = 0usize;
    let mut abandoned_bytes = 0u64;
    let mut orphaned_count = 0usize;
    let mut annotated_count = 0usize;
    let mut pinned_count = 0usize;
    let mut agent_map: BTreeMap<String, AgentBucket> = BTreeMap::new();

    for s in &sessions {
        total_bytes = total_bytes.saturating_add(s.bytes);
        if s.status == "active" || s.status == "recent" {
            active_count += 1;
        }
        if s.status == "abandoned" || s.status == "orphaned" {
            abandoned_count += 1;
            abandoned_bytes = abandoned_bytes.saturating_add(s.bytes);
        }
        if s.status == "orphaned" {
            orphaned_count += 1;
        }
        if !s.user_note.is_empty() || !s.user_tags.is_empty() {
            annotated_count += 1;
        }
        if s.pinned_keep {
            pinned_count += 1;
        }
        let bucket = agent_map.entry(s.agent.clone()).or_insert_with(|| AgentBucket {
            agent: s.agent.clone(),
            label: s.agent_label.clone(),
            count: 0,
            bytes: 0,
        });
        bucket.count += 1;
        bucket.bytes = bucket.bytes.saturating_add(s.bytes);
    }

    let mut agents: Vec<AgentBucket> = agent_map.into_values().collect();
    agents.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.bytes.cmp(&a.bytes)));

    AiSessionReport {
        scanned_at: now,
        stale_days,
        total_count: sessions.len(),
        total_bytes,
        active_count,
        abandoned_count,
        abandoned_bytes,
        orphaned_count,
        annotated_count,
        pinned_count,
        agents,
        sessions,
    }
}

struct RawSession {
    agent: &'static str,
    agent_label: &'static str,
    session_key: String,
    title: Option<String>,
    first_prompt: Option<String>,
    last_prompt: Option<String>,
    workspace: Option<String>,
    git_branch: Option<String>,
    model: Option<String>,
    artifacts: Vec<String>,
    primary_path: PathBuf,
    paths: Vec<PathBuf>,
    bytes: u64,
    turn_count: u32,
    started_at: u64,
    last_active_at: u64,
    note_hint: Option<String>,
}

fn finalize_session(
    raw: RawSession,
    notes: &BTreeMap<String, AiSessionNote>,
    stale_days: u64,
    now: u64,
) -> AiSessionEntry {
    let id = stable_id(raw.agent, &raw.primary_path);
    let last_active = if raw.last_active_at > 0 {
        raw.last_active_at
    } else {
        modified_epoch(&raw.primary_path)
    };
    let started = if raw.started_at > 0 && raw.started_at <= last_active {
        raw.started_at
    } else {
        created_or_modified_epoch(&raw.primary_path).min(last_active)
    };
    let idle_secs = now.saturating_sub(last_active);
    let idle_hours = idle_secs / 3_600;
    let idle_days = idle_secs / 86_400;

    let workspace_exists = raw
        .workspace
        .as_deref()
        .map(|w| Path::new(w).exists())
        .unwrap_or(true);

    let title = raw
        .title
        .as_deref()
        .map(clean_prompt_text)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            raw.first_prompt
                .as_deref()
                .map(clean_prompt_text)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            raw.workspace.as_deref().and_then(|w| {
                Path::new(w)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| format!("Workspace: {n}"))
            })
        })
        .unwrap_or_else(|| format!("{} ({})", raw.agent_label, short_key(&raw.session_key)));
    let title = truncate_chars(&title, 90);

    let first_prompt = raw
        .first_prompt
        .as_deref()
        .map(clean_prompt_text)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&s, 280));
    let last_prompt = raw
        .last_prompt
        .as_deref()
        .map(clean_prompt_text)
        .filter(|s| !s.is_empty())
        .filter(|lp| first_prompt.as_deref() != Some(lp.as_str()))
        .map(|s| truncate_chars(&s, 240));

    let summary = build_summary(
        &title,
        first_prompt.as_deref(),
        last_prompt.as_deref(),
        raw.workspace.as_deref(),
        raw.git_branch.as_deref(),
        raw.turn_count,
        &raw.artifacts,
        raw.note_hint.as_deref(),
    );

    let user_note_obj = notes.get(&id);
    let pinned_keep = user_note_obj.map(|n| n.pinned_keep).unwrap_or(false);
    let user_note = user_note_obj.map(|n| n.note.clone()).unwrap_or_default();
    let user_tags = user_note_obj.map(|n| n.tags.clone()).unwrap_or_default();
    let note_updated_at = user_note_obj.map(|n| n.updated_at);

    let status = if raw.workspace.is_some() && !workspace_exists && idle_hours >= 24 {
        "orphaned"
    } else if idle_hours < 24 {
        "active"
    } else if idle_days < 7 {
        "recent"
    } else if idle_days < stale_days {
        "idle"
    } else {
        "abandoned"
    };

    let verdict = if pinned_keep || idle_hours < 2 {
        "keep"
    } else if (status == "abandoned" || status == "orphaned") && idle_days >= stale_days {
        "safe_delete"
    } else {
        "review"
    };

    let mut dedup_paths = Vec::new();
    for p in raw.paths {
        if !dedup_paths.contains(&p) {
            dedup_paths.push(p);
        }
    }
    if dedup_paths.is_empty() {
        dedup_paths.push(raw.primary_path.clone());
    }

    AiSessionEntry {
        id,
        session_key: raw.session_key,
        agent: raw.agent.to_string(),
        agent_label: raw.agent_label.to_string(),
        title,
        summary,
        first_prompt,
        last_prompt,
        workspace: raw.workspace,
        workspace_exists,
        git_branch: raw.git_branch,
        model: raw.model,
        artifacts: raw.artifacts,
        primary_path: raw.primary_path,
        paths: dedup_paths,
        bytes: raw.bytes,
        turn_count: raw.turn_count,
        started_at: started,
        last_active_at: last_active,
        idle_hours,
        idle_days,
        status: status.to_string(),
        verdict: verdict.to_string(),
        user_note,
        user_tags,
        pinned_keep,
        note_updated_at,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_summary(
    title: &str,
    first_prompt: Option<&str>,
    last_prompt: Option<&str>,
    workspace: Option<&str>,
    git_branch: Option<&str>,
    turn_count: u32,
    artifacts: &[String],
    note_hint: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(fp) = first_prompt {
        if fp != title {
            parts.push(truncate_chars(fp, 150));
        }
    } else if let Some(hint) = note_hint {
        parts.push(hint.to_string());
    }
    if let Some(lp) = last_prompt {
        parts.push(format!("Latest: {}", truncate_chars(lp, 110)));
    }
    let mut meta = Vec::new();
    if let Some(ws) = workspace {
        if let Some(name) = Path::new(ws).file_name().and_then(|n| n.to_str()) {
            meta.push(format!("Repo: {name}"));
        }
    }
    if let Some(br) = git_branch {
        meta.push(format!("Branch: {br}"));
    }
    if turn_count > 0 {
        meta.push(format!("{turn_count} msgs"));
    }
    if !artifacts.is_empty() {
        let preview: Vec<&str> = artifacts.iter().take(3).map(|s| s.as_str()).collect();
        meta.push(format!("Docs: {}", preview.join(", ")));
    }
    if !meta.is_empty() {
        parts.push(meta.join(" | "));
    }
    if parts.is_empty() {
        return title.to_string();
    }
    truncate_chars(&parts.join(" - "), 260)
}

// -----------------------------------------------------------------------------
// 1. Claude Code (~/.claude/projects/<slug>/*.jsonl)
// -----------------------------------------------------------------------------
fn scan_claude_code(home: &Path, out: &mut Vec<RawSession>) {
    let claude_dir = home.join(".claude");
    let projects_dir = claude_dir.join("projects");
    if !projects_dir.is_dir() {
        return;
    }
    let file_history_dir = claude_dir.join("file-history");
    let todos_dir = claude_dir.join("todos");

    for entry in jwalk::WalkDir::new(&projects_dir)
        .max_depth(3)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let session_key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("session")
            .to_string();

        let (head, tail) = read_head_and_tail_lines(&path, MAX_HEAD_LINES, TAIL_WINDOW_BYTES);
        let mut cwd: Option<String> = None;
        let mut branch: Option<String> = None;
        let mut model: Option<String> = None;
        let mut first_prompt: Option<String> = None;
        let mut last_prompt: Option<String> = None;
        let mut title: Option<String> = None;
        let mut started_at = 0u64;
        let mut last_active_at = 0u64;
        let mut turns = 0u32;

        let inspect_line = |line: &str,
                            cwd: &mut Option<String>,
                            branch: &mut Option<String>,
                            model: &mut Option<String>,
                            title: &mut Option<String>,
                            first_prompt: &mut Option<String>,
                            last_prompt: &mut Option<String>,
                            started_at: &mut u64,
                            last_active_at: &mut u64,
                            turns: &mut u32| {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                return;
            };
            if let Some(ts) = v.get("timestamp").and_then(parse_timestamp_val) {
                if *started_at == 0 || ts < *started_at {
                    *started_at = ts;
                }
                if ts > *last_active_at {
                    *last_active_at = ts;
                }
            }
            if cwd.is_none() {
                if let Some(c) = v.get("cwd").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                    *cwd = Some(c.to_string());
                }
            }
            if branch.is_none() {
                if let Some(b) = v
                    .get("gitBranch")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                {
                    *branch = Some(b.to_string());
                }
            }
            if model.is_none() {
                if let Some(m) = v
                    .pointer("/message/model")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                {
                    *model = Some(m.to_string());
                }
            }
            if v.get("type").and_then(|x| x.as_str()) == Some("summary") {
                if let Some(s) = v.get("summary").and_then(|x| x.as_str()) {
                    *title = Some(s.to_string());
                }
            }
            let kind = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
            if kind == "user" || kind == "assistant" {
                *turns = turns.saturating_add(1);
            }
            if kind == "user" && !v.get("isMeta").and_then(|x| x.as_bool()).unwrap_or(false) {
                if let Some(txt) = extract_message_text(v.pointer("/message/content")) {
                    let cleaned = clean_prompt_text(&txt);
                    if !cleaned.is_empty() {
                        if first_prompt.is_none() {
                            *first_prompt = Some(cleaned.clone());
                        }
                        *last_prompt = Some(cleaned);
                    }
                }
            }
        };

        for ln in &head {
            inspect_line(
                ln,
                &mut cwd,
                &mut branch,
                &mut model,
                &mut title,
                &mut first_prompt,
                &mut last_prompt,
                &mut started_at,
                &mut last_active_at,
                &mut turns,
            );
        }
        for ln in &tail {
            inspect_line(
                ln,
                &mut cwd,
                &mut branch,
                &mut model,
                &mut title,
                &mut first_prompt,
                &mut last_prompt,
                &mut started_at,
                &mut last_active_at,
                &mut turns,
            );
        }

        let mut paths = vec![path.clone()];
        let mut bytes = file_size(&path);

        let fh = file_history_dir.join(&session_key);
        if fh.exists() {
            bytes = bytes.saturating_add(path_bytes(&fh));
            paths.push(fh);
        }
        if todos_dir.is_dir() {
            if let Ok(rd) = fs::read_dir(&todos_dir) {
                for item in rd.flatten() {
                    let fname = item.file_name().to_string_lossy().to_string();
                    if fname.contains(&session_key) {
                        let tp = item.path();
                        bytes = bytes.saturating_add(path_bytes(&tp));
                        paths.push(tp);
                    }
                }
            }
        }

        out.push(RawSession {
            agent: "claude-code",
            agent_label: "Claude Code",
            session_key,
            title,
            first_prompt,
            last_prompt,
            workspace: cwd,
            git_branch: branch,
            model,
            artifacts: Vec::new(),
            primary_path: path,
            paths,
            bytes,
            turn_count: turns,
            started_at,
            last_active_at,
            note_hint: None,
        });
    }
}

// -----------------------------------------------------------------------------
// 2. OpenAI Codex CLI & Codex Desktop / Orca
// -----------------------------------------------------------------------------
fn scan_codex(home: &Path, config_dir: Option<&Path>, out: &mut Vec<RawSession>) {
    let mut roots = vec![
        (home.join(".codex").join("sessions"), false),
        (home.join(".codex").join("archived_sessions"), true),
    ];
    if let Some(cfg) = config_dir {
        roots.push((
            cfg.join("orca")
                .join("codex-runtime-home")
                .join("home")
                .join("sessions"),
            false,
        ));
    }

    for (root, archived) in roots {
        if !root.is_dir() {
            continue;
        }
        for entry in jwalk::WalkDir::new(&root).max_depth(5).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let session_key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("codex")
                .to_string();
            let (head, tail) = read_head_and_tail_lines(&path, MAX_HEAD_LINES, TAIL_WINDOW_BYTES);
            let mut cwd: Option<String> = None;
            let mut branch: Option<String> = None;
            let mut model: Option<String> = None;
            let mut first_prompt: Option<String> = None;
            let mut last_prompt: Option<String> = None;
            let mut started_at = 0u64;
            let mut last_active_at = 0u64;
            let mut turns = 0u32;

            for ln in head.iter().chain(tail.iter()) {
                let Ok(v) = serde_json::from_str::<Value>(ln) else {
                    continue;
                };
                if let Some(ts) = v.get("timestamp").and_then(parse_timestamp_val) {
                    if started_at == 0 || ts < started_at {
                        started_at = ts;
                    }
                    if ts > last_active_at {
                        last_active_at = ts;
                    }
                }
                let kind = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
                if kind == "session_meta" || kind == "turn_context" {
                    if cwd.is_none() {
                        cwd = v
                            .pointer("/payload/cwd")
                            .or_else(|| v.get("cwd"))
                            .and_then(|x| x.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                    if branch.is_none() {
                        branch = v
                            .pointer("/payload/git/branch")
                            .or_else(|| v.pointer("/payload/git_branch"))
                            .and_then(|x| x.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                    if model.is_none() {
                        model = v
                            .pointer("/payload/model")
                            .and_then(|x| x.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                }
                let role = v
                    .pointer("/payload/role")
                    .or_else(|| v.get("role"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if kind == "response_item" || kind == "event_msg" || role == "user" || role == "assistant" {
                    turns = turns.saturating_add(1);
                }
                let is_user_msg = role == "user"
                    || v.pointer("/payload/type").and_then(|x| x.as_str()) == Some("user_message");
                if is_user_msg {
                    let candidate = v
                        .pointer("/payload/message")
                        .and_then(|x| x.as_str())
                        .map(str::to_string)
                        .or_else(|| extract_message_text(v.pointer("/payload/content")))
                        .or_else(|| extract_message_text(v.get("content")));
                    if let Some(txt) = candidate {
                        let cleaned = clean_prompt_text(&txt);
                        if !cleaned.is_empty() {
                            if first_prompt.is_none() {
                                first_prompt = Some(cleaned.clone());
                            }
                            last_prompt = Some(cleaned);
                        }
                    }
                }
            }

            let bytes = file_size(&path);
            out.push(RawSession {
                agent: "codex",
                agent_label: "OpenAI Codex",
                session_key,
                title: None,
                first_prompt,
                last_prompt,
                workspace: cwd,
                git_branch: branch,
                model,
                artifacts: Vec::new(),
                primary_path: path.clone(),
                paths: vec![path],
                bytes,
                turn_count: turns,
                started_at,
                last_active_at,
                note_hint: if archived {
                    Some("Archived Codex session".into())
                } else {
                    None
                },
            });
        }
    }
}

// -----------------------------------------------------------------------------
// 3. Antigravity (~/.gemini/antigravity & ~/.gemini/antigravity-cli)
// -----------------------------------------------------------------------------
fn scan_antigravity(home: &Path, out: &mut Vec<RawSession>) {
    let gemini_dir = home.join(".gemini");
    let roots = [
        gemini_dir.join("antigravity"),
        gemini_dir.join("antigravity-cli"),
    ];

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let conv_dir = root.join("conversations");
        let ann_dir = root.join("annotations");
        let brain_dir = root.join("brain");

        let mut uuids: BTreeSet<String> = BTreeSet::new();
        if conv_dir.is_dir() {
            if let Ok(rd) = fs::read_dir(&conv_dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if let Some(stem) = name
                        .strip_suffix(".db")
                        .or_else(|| name.strip_suffix(".pb"))
                    {
                        if !stem.is_empty() {
                            uuids.insert(stem.to_string());
                        }
                    }
                }
            }
        }
        if brain_dir.is_dir() {
            if let Ok(rd) = fs::read_dir(&brain_dir) {
                for e in rd.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        let name = e.file_name().to_string_lossy().to_string();
                        if !name.is_empty() && !name.starts_with('.') {
                            uuids.insert(name);
                        }
                    }
                }
            }
        }

        for uuid in uuids {
            let mut paths = Vec::new();
            let mut bytes = 0u64;
            let mut primary_path: Option<PathBuf> = None;
            let mut max_mtime = 0u64;
            let mut min_ctime = u64::MAX;

            for ext in ["db", "db-wal", "db-shm", "pb"] {
                let p = conv_dir.join(format!("{uuid}.{ext}"));
                if p.is_file() {
                    let sz = file_size(&p);
                    bytes = bytes.saturating_add(sz);
                    max_mtime = max_mtime.max(modified_epoch(&p));
                    min_ctime = min_ctime.min(created_or_modified_epoch(&p));
                    if primary_path.is_none() && (ext == "db" || ext == "pb") {
                        primary_path = Some(p.clone());
                    }
                    paths.push(p);
                }
            }

            let ann_path = ann_dir.join(format!("{uuid}.pbtxt"));
            let mut title: Option<String> = None;
            if ann_path.is_file() {
                bytes = bytes.saturating_add(file_size(&ann_path));
                max_mtime = max_mtime.max(modified_epoch(&ann_path));
                min_ctime = min_ctime.min(created_or_modified_epoch(&ann_path));
                if let Ok(raw_ann) = fs::read_to_string(&ann_path) {
                    title = parse_pbtxt_title(&raw_ann);
                }
                paths.push(ann_path);
            }

            let bdir = brain_dir.join(&uuid);
            let mut first_prompt: Option<String> = None;
            let mut last_prompt: Option<String> = None;
            let mut model: Option<String> = None;
            let mut artifacts: Vec<String> = Vec::new();
            let mut turns = 0u32;
            let mut started_at = 0u64;
            let mut last_active_at = 0u64;

            if bdir.is_dir() {
                if primary_path.is_none() {
                    primary_path = Some(bdir.clone());
                }
                bytes = bytes.saturating_add(path_bytes(&bdir));
                max_mtime = max_mtime.max(modified_epoch(&bdir));
                min_ctime = min_ctime.min(created_or_modified_epoch(&bdir));
                if let Ok(rd) = fs::read_dir(&bdir) {
                    for e in rd.flatten() {
                        if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                            let fname = e.file_name().to_string_lossy().to_string();
                            if fname.ends_with(".md") {
                                artifacts.push(fname);
                            }
                        }
                    }
                }
                artifacts.sort();

                let transcript = bdir
                    .join(".system_generated")
                    .join("logs")
                    .join("transcript.jsonl");
                if transcript.is_file() {
                    max_mtime = max_mtime.max(modified_epoch(&transcript));
                    let (head, tail) =
                        read_head_and_tail_lines(&transcript, MAX_HEAD_LINES, TAIL_WINDOW_BYTES);
                    for ln in head.iter().chain(tail.iter()) {
                        let Ok(v) = serde_json::from_str::<Value>(ln) else {
                            continue;
                        };
                        if let Some(ts) = v.get("created_at").and_then(parse_timestamp_val) {
                            if started_at == 0 || ts < started_at {
                                started_at = ts;
                            }
                            if ts > last_active_at {
                                last_active_at = ts;
                            }
                        }
                        let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        if ty == "USER_INPUT" || ty == "PLANNER_RESPONSE" || ty == "GENERIC" {
                            turns = turns.saturating_add(1);
                        }
                        if model.is_none() {
                            if let Some(m) = v.get("model").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                                model = Some(m.to_string());
                            }
                        }
                        if ty == "USER_INPUT" {
                            if let Some(c) = v.get("content").and_then(|x| x.as_str()) {
                                let cleaned = clean_prompt_text(c);
                                if !cleaned.is_empty() {
                                    if first_prompt.is_none() {
                                        first_prompt = Some(cleaned.clone());
                                    }
                                    last_prompt = Some(cleaned);
                                }
                            }
                        }
                    }
                }
                paths.push(bdir);
            }

            let Some(primary) = primary_path else {
                continue;
            };
            if last_active_at == 0 {
                last_active_at = max_mtime;
            }
            if started_at == 0 && min_ctime != u64::MAX {
                started_at = min_ctime;
            }

            out.push(RawSession {
                agent: "antigravity",
                agent_label: "Antigravity",
                session_key: uuid,
                title,
                first_prompt,
                last_prompt,
                workspace: None,
                git_branch: None,
                model,
                artifacts,
                primary_path: primary,
                paths,
                bytes,
                turn_count: turns,
                started_at,
                last_active_at,
                note_hint: None,
            });
        }
    }
}

// -----------------------------------------------------------------------------
// 4. Gemini CLI (~/.gemini/tmp/<hash>/chats/session-*.json*)
// -----------------------------------------------------------------------------
fn scan_gemini_cli(home: &Path, out: &mut Vec<RawSession>) {
    let tmp_dir = home.join(".gemini").join("tmp");
    if !tmp_dir.is_dir() {
        return;
    }
    for entry in jwalk::WalkDir::new(&tmp_dir)
        .max_depth(4)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "json" && ext != "jsonl" {
            continue;
        }
        let in_chats = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("chats");
        if !in_chats {
            continue;
        }
        let session_key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gemini")
            .to_string();
        let bytes = file_size(&path);
        let mut first_prompt: Option<String> = None;
        let mut last_prompt: Option<String> = None;
        let mut started_at = 0u64;
        let mut last_active_at = 0u64;
        let mut turns = 0u32;

        if ext == "json" && bytes <= MAX_JSON_FILE_BYTES {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(ts) = v.get("startTime").and_then(parse_timestamp_val) {
                        started_at = ts;
                    }
                    if let Some(ts) = v.get("lastUpdated").and_then(parse_timestamp_val) {
                        last_active_at = ts;
                    }
                    if let Some(msgs) = v.get("messages").and_then(|x| x.as_array()) {
                        turns = msgs.len() as u32;
                        for m in msgs {
                            let role = m
                                .get("type")
                                .or_else(|| m.get("role"))
                                .and_then(|x| x.as_str())
                                .unwrap_or("");
                            if role == "user" {
                                if let Some(txt) = extract_message_text(m.get("content")) {
                                    let cleaned = clean_prompt_text(&txt);
                                    if !cleaned.is_empty() {
                                        if first_prompt.is_none() {
                                            first_prompt = Some(cleaned.clone());
                                        }
                                        last_prompt = Some(cleaned);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let (head, tail) = read_head_and_tail_lines(&path, MAX_HEAD_LINES, TAIL_WINDOW_BYTES);
            for ln in head.iter().chain(tail.iter()) {
                let Ok(v) = serde_json::from_str::<Value>(ln) else {
                    continue;
                };
                if let Some(ts) = v.get("timestamp").and_then(parse_timestamp_val) {
                    if started_at == 0 || ts < started_at {
                        started_at = ts;
                    }
                    if ts > last_active_at {
                        last_active_at = ts;
                    }
                }
                let role = v
                    .get("role")
                    .or_else(|| v.get("type"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if role == "user" || role == "model" {
                    turns = turns.saturating_add(1);
                }
                if role == "user" {
                    if let Some(txt) = extract_message_text(v.get("content").or_else(|| v.get("parts"))) {
                        let cleaned = clean_prompt_text(&txt);
                        if !cleaned.is_empty() {
                            if first_prompt.is_none() {
                                first_prompt = Some(cleaned.clone());
                            }
                            last_prompt = Some(cleaned);
                        }
                    }
                }
            }
        }

        out.push(RawSession {
            agent: "gemini-cli",
            agent_label: "Gemini CLI",
            session_key,
            title: None,
            first_prompt,
            last_prompt,
            workspace: None,
            git_branch: None,
            model: None,
            artifacts: Vec::new(),
            primary_path: path.clone(),
            paths: vec![path],
            bytes,
            turn_count: turns,
            started_at,
            last_active_at,
            note_hint: None,
        });
    }
}

// -----------------------------------------------------------------------------
// 5. Cline, Roo Code, Kilo Code (VS Code / Cursor / Windsurf globalStorage)
// -----------------------------------------------------------------------------
fn scan_cline_family(config_dir: &Path, out: &mut Vec<RawSession>) {
    let editors = ["Code", "Cursor", "Windsurf"];
    let exts = [
        ("saoudrizwan.claude-dev", "cline", "Cline"),
        ("rooveterinaryinc.roo-cline", "roo-code", "Roo Code"),
        ("kilocode.kilo-code", "kilo-code", "Kilo Code"),
    ];

    for editor in editors {
        for (ext_id, agent, label) in exts {
            let tasks_dir = config_dir
                .join(editor)
                .join("User")
                .join("globalStorage")
                .join(ext_id)
                .join("tasks");
            if !tasks_dir.is_dir() {
                continue;
            }
            let Ok(rd) = fs::read_dir(&tasks_dir) else {
                continue;
            };
            for e in rd.flatten() {
                if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let task_dir = e.path();
                let task_id = e.file_name().to_string_lossy().to_string();
                let ui_file = task_dir.join("ui_messages.json");
                let mut first_prompt: Option<String> = None;
                let mut last_prompt: Option<String> = None;
                let mut started_at = 0u64;
                let mut last_active_at = 0u64;
                let mut turns = 0u32;

                if ui_file.is_file() && file_size(&ui_file) <= MAX_JSON_FILE_BYTES {
                    if let Ok(raw) = fs::read_to_string(&ui_file) {
                        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) {
                            turns = arr.len() as u32;
                            for item in &arr {
                                if let Some(ts) = item.get("ts").and_then(parse_timestamp_val) {
                                    if started_at == 0 || ts < started_at {
                                        started_at = ts;
                                    }
                                    if ts > last_active_at {
                                        last_active_at = ts;
                                    }
                                }
                                let say = item.get("say").and_then(|x| x.as_str()).unwrap_or("");
                                if say == "task" || say == "user_feedback" || (first_prompt.is_none() && say == "text") {
                                    if let Some(txt) = item.get("text").and_then(|x| x.as_str()) {
                                        let cleaned = clean_prompt_text(txt);
                                        if !cleaned.is_empty() {
                                            if first_prompt.is_none() {
                                                first_prompt = Some(cleaned.clone());
                                            }
                                            last_prompt = Some(cleaned);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                let bytes = path_bytes(&task_dir);
                out.push(RawSession {
                    agent,
                    agent_label: label,
                    session_key: task_id,
                    title: None,
                    first_prompt,
                    last_prompt,
                    workspace: None,
                    git_branch: None,
                    model: None,
                    artifacts: Vec::new(),
                    primary_path: task_dir.clone(),
                    paths: vec![task_dir],
                    bytes,
                    turn_count: turns,
                    started_at,
                    last_active_at,
                    note_hint: None,
                });
            }
        }
    }
}

// -----------------------------------------------------------------------------
// 6. GitHub Copilot Chat (VS Code workspaceStorage/<hash>/chatSessions)
// -----------------------------------------------------------------------------
fn scan_copilot_chat(config_dir: &Path, out: &mut Vec<RawSession>) {
    let ws_root = config_dir.join("Code").join("User").join("workspaceStorage");
    if !ws_root.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(&ws_root) else {
        return;
    };
    for ws_entry in rd.flatten() {
        if !ws_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let ws_dir = ws_entry.path();
        let chat_dir = ws_dir.join("chatSessions");
        if !chat_dir.is_dir() {
            continue;
        }
        let workspace = read_vscode_workspace_folder(&ws_dir.join("workspace.json"));
        let Ok(chats) = fs::read_dir(&chat_dir) else {
            continue;
        };
        for c in chats.flatten() {
            if !c.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let path = c.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext != "json" && ext != "jsonl" {
                continue;
            }
            let bytes = file_size(&path);
            let session_key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("copilot")
                .to_string();
            let mut title: Option<String> = None;
            let mut first_prompt: Option<String> = None;
            let mut last_prompt: Option<String> = None;
            let mut started_at = 0u64;
            let mut last_active_at = 0u64;
            let mut turns = 0u32;

            if ext == "json" && bytes <= MAX_JSON_FILE_BYTES {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                        title = v
                            .get("customTitle")
                            .and_then(|x| x.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        if let Some(ts) = v.get("creationDate").and_then(parse_timestamp_val) {
                            started_at = ts;
                        }
                        if let Some(ts) = v.get("lastMessageDate").and_then(parse_timestamp_val) {
                            last_active_at = ts;
                        }
                        if let Some(reqs) = v.get("requests").and_then(|x| x.as_array()) {
                            turns = reqs.len() as u32;
                            for r in reqs {
                                if let Some(txt) = r
                                    .pointer("/message/text")
                                    .and_then(|x| x.as_str())
                                {
                                    let cleaned = clean_prompt_text(txt);
                                    if !cleaned.is_empty() {
                                        if first_prompt.is_none() {
                                            first_prompt = Some(cleaned.clone());
                                        }
                                        last_prompt = Some(cleaned);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            out.push(RawSession {
                agent: "copilot-chat",
                agent_label: "Copilot Chat",
                session_key,
                title,
                first_prompt,
                last_prompt,
                workspace: workspace.clone(),
                git_branch: None,
                model: None,
                artifacts: Vec::new(),
                primary_path: path.clone(),
                paths: vec![path],
                bytes,
                turn_count: turns,
                started_at,
                last_active_at,
                note_hint: None,
            });
        }
    }
}

// -----------------------------------------------------------------------------
// 7. Cursor (~/.cursor/chats & Cursor/User/workspaceStorage)
// -----------------------------------------------------------------------------
fn scan_cursor_cli(home: &Path, out: &mut Vec<RawSession>) {
    let chats_root = home.join(".cursor").join("chats");
    if !chats_root.is_dir() {
        return;
    }
    for entry in jwalk::WalkDir::new(&chats_root)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_dir() {
            continue;
        }
        let dir = entry.path();
        let meta_path = dir.join("meta.json");
        let mut title = None;
        let mut workspace = None;
        let mut started_at = 0u64;
        if meta_path.is_file() {
            if let Ok(raw) = fs::read_to_string(&meta_path) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    title = v
                        .get("name")
                        .or_else(|| v.get("title"))
                        .and_then(|x| x.as_str())
                        .map(str::to_string);
                    workspace = v
                        .get("cwd")
                        .or_else(|| v.get("workspace"))
                        .and_then(|x| x.as_str())
                        .map(str::to_string);
                    if let Some(ts) = v.get("createdAt").and_then(parse_timestamp_val) {
                        started_at = ts;
                    }
                }
            }
        }
        let bytes = path_bytes(&dir);
        let session_key = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("cursor")
            .to_string();
        out.push(RawSession {
            agent: "cursor",
            agent_label: "Cursor",
            session_key,
            title,
            first_prompt: None,
            last_prompt: None,
            workspace,
            git_branch: None,
            model: None,
            artifacts: Vec::new(),
            primary_path: dir.clone(),
            paths: vec![dir],
            bytes,
            turn_count: 0,
            started_at,
            last_active_at: 0,
            note_hint: Some("Cursor agent chat store".into()),
        });
    }
}

fn scan_cursor_workspaces(config_dir: &Path, out: &mut Vec<RawSession>) {
    let ws_root = config_dir.join("Cursor").join("User").join("workspaceStorage");
    if !ws_root.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(&ws_root) else {
        return;
    };
    for e in rd.flatten() {
        if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let ws_dir = e.path();
        let db = ws_dir.join("state.vscdb");
        if !db.is_file() {
            continue;
        }
        let db_size = file_size(&db);
        if db_size < 64 * 1024 {
            continue;
        }
        let workspace = read_vscode_workspace_folder(&ws_dir.join("workspace.json"));
        let session_key = e.file_name().to_string_lossy().to_string();
        let bytes = path_bytes(&ws_dir);
        out.push(RawSession {
            agent: "cursor",
            agent_label: "Cursor",
            session_key,
            title: None,
            first_prompt: None,
            last_prompt: None,
            workspace,
            git_branch: None,
            model: None,
            artifacts: Vec::new(),
            primary_path: db.clone(),
            paths: vec![ws_dir],
            bytes,
            turn_count: 0,
            started_at: created_or_modified_epoch(&db),
            last_active_at: modified_epoch(&db),
            note_hint: Some("Cursor workspace AI state database (state.vscdb)".into()),
        });
    }
}

// -----------------------------------------------------------------------------
// 8. Continue (~/.continue/sessions/*.json)
// -----------------------------------------------------------------------------
fn scan_continue(home: &Path, out: &mut Vec<RawSession>) {
    let sess_dir = home.join(".continue").join("sessions");
    if !sess_dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(&sess_dir) else {
        return;
    };
    for e in rd.flatten() {
        if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if path.file_name().and_then(|x| x.to_str()) == Some("sessions.json") {
            continue;
        }
        let bytes = file_size(&path);
        let session_key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("continue")
            .to_string();
        let mut title = None;
        let mut workspace = None;
        let mut first_prompt = None;
        let mut last_prompt = None;
        let mut turns = 0u32;

        if bytes <= MAX_JSON_FILE_BYTES {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    title = v.get("title").and_then(|x| x.as_str()).map(str::to_string);
                    workspace = v
                        .get("workspaceDirectory")
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    if let Some(hist) = v.get("history").and_then(|x| x.as_array()) {
                        turns = hist.len() as u32;
                        for item in hist {
                            let role = item
                                .pointer("/message/role")
                                .and_then(|x| x.as_str())
                                .unwrap_or("");
                            if role == "user" {
                                if let Some(txt) = extract_message_text(item.pointer("/message/content")) {
                                    let cleaned = clean_prompt_text(&txt);
                                    if !cleaned.is_empty() {
                                        if first_prompt.is_none() {
                                            first_prompt = Some(cleaned.clone());
                                        }
                                        last_prompt = Some(cleaned);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        out.push(RawSession {
            agent: "continue",
            agent_label: "Continue",
            session_key,
            title,
            first_prompt,
            last_prompt,
            workspace,
            git_branch: None,
            model: None,
            artifacts: Vec::new(),
            primary_path: path.clone(),
            paths: vec![path],
            bytes,
            turn_count: turns,
            started_at: 0,
            last_active_at: 0,
            note_hint: None,
        });
    }
}

// -----------------------------------------------------------------------------
// 9. Windsurf Cascade (~/.codeium/windsurf/cascade/*.pb)
// -----------------------------------------------------------------------------
fn scan_windsurf_cascade(home: &Path, config_dir: Option<&Path>, out: &mut Vec<RawSession>) {
    let mut dirs_to_check = vec![home.join(".codeium").join("windsurf").join("cascade")];
    if let Some(cfg) = config_dir {
        dirs_to_check.push(
            cfg.join("Windsurf")
                .join(".codeium")
                .join("windsurf")
                .join("cascade"),
        );
    }
    for dir in dirs_to_check {
        if !dir.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("pb") {
                continue;
            }
            let session_key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("cascade")
                .to_string();
            let bytes = file_size(&path);
            out.push(RawSession {
                agent: "windsurf",
                agent_label: "Windsurf",
                session_key,
                title: None,
                first_prompt: None,
                last_prompt: None,
                workspace: None,
                git_branch: None,
                model: None,
                artifacts: Vec::new(),
                primary_path: path.clone(),
                paths: vec![path],
                bytes,
                turn_count: 0,
                started_at: 0,
                last_active_at: 0,
                note_hint: Some("Encrypted Windsurf Cascade transcript (.pb)".into()),
            });
        }
    }
}

// -----------------------------------------------------------------------------
// 10. Aider (.aider.chat.history.md in home and project roots)
// -----------------------------------------------------------------------------
fn scan_aider(home: &Path, extra_roots: &[PathBuf], out: &mut Vec<RawSession>) {
    let mut candidates: Vec<PathBuf> = vec![home.join(".aider.chat.history.md")];
    for r in extra_roots {
        if !r.is_dir() {
            continue;
        }
        let direct = r.join(".aider.chat.history.md");
        if direct.is_file() {
            candidates.push(direct);
        }
        if let Ok(rd) = fs::read_dir(r) {
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    let sub = e.path().join(".aider.chat.history.md");
                    if sub.is_file() {
                        candidates.push(sub);
                    }
                }
            }
        }
    }

    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let (head, tail) = read_head_and_tail_lines(&path, 120, TAIL_WINDOW_BYTES);
        let mut first_prompt = None;
        let mut last_prompt = None;
        let mut turns = 0u32;
        for ln in head.iter().chain(tail.iter()) {
            if let Some(prompt) = ln.strip_prefix("#### ") {
                turns = turns.saturating_add(1);
                let cleaned = clean_prompt_text(prompt);
                if !cleaned.is_empty() {
                    if first_prompt.is_none() {
                        first_prompt = Some(cleaned.clone());
                    }
                    last_prompt = Some(cleaned);
                }
            }
        }
        let workspace = path
            .parent()
            .map(|p| p.to_string_lossy().to_string());
        let bytes = file_size(&path);
        out.push(RawSession {
            agent: "aider",
            agent_label: "Aider",
            session_key: workspace
                .as_deref()
                .and_then(|w| Path::new(w).file_name().and_then(|n| n.to_str()))
                .unwrap_or("aider")
                .to_string(),
            title: None,
            first_prompt,
            last_prompt,
            workspace,
            git_branch: None,
            model: None,
            artifacts: Vec::new(),
            primary_path: path.clone(),
            paths: vec![path],
            bytes,
            turn_count: turns,
            started_at: 0,
            last_active_at: 0,
            note_hint: None,
        });
    }
}

// -----------------------------------------------------------------------------
// Report Exports: HTML, Shields Badge JSON, OASIS SARIF v2.1.0 (SLC020)
// -----------------------------------------------------------------------------
pub fn render_html(report: &AiSessionReport) -> String {
    let mut rows = String::new();
    for s in &report.sessions {
        let status_cls = match s.status.as_str() {
            "active" | "recent" => "ok",
            "abandoned" | "orphaned" => "warn",
            _ => "mid",
        };
        let note_html = if s.user_note.is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"note\"><b>Note:</b> {}</div>",
                escape_html(&s.user_note)
            )
        };
        let pin_tag = if s.pinned_keep {
            " <span class=\"pill ok\">KEEP</span>"
        } else {
            ""
        };
        rows.push_str(&format!(
            "<tr>\
             <td><b>{}</b><div class=\"sub\">{}</div></td>\
             <td><div><b>{}</b>{}</div><div class=\"sub\">{}</div>{}</td>\
             <td><span class=\"pill {status_cls}\">{}</span><div class=\"sub\">{}d idle</div></td>\
             <td class=\"num\">{}</td>\
             </tr>",
            escape_html(&s.agent_label),
            escape_html(s.model.as_deref().unwrap_or("")),
            escape_html(&s.title),
            pin_tag,
            escape_html(&s.summary),
            note_html,
            escape_html(&s.status),
            s.idle_days,
            fmt_bytes(s.bytes),
        ));
    }

    format!(
        r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>SLClean v{} AI Session Audit</title>
<style>
body{{margin:0;padding:28px;background:#08121d;color:#e6f4fb;font-family:system-ui,-apple-system,sans-serif}}
.wrap{{max-width:1120px;margin:0 auto}}
.card{{background:#0f1d2d;border:1px solid #1f3952;border-radius:12px;padding:18px;margin-bottom:16px}}
h1{{margin:0 0 8px;font-size:20px;color:#7ce4fc}}
.kpis{{display:grid;grid-template-columns:repeat(4,1fr);gap:12px;margin-top:12px}}
.kpi{{background:#132538;border:1px solid #22405c;border-radius:10px;padding:12px}}
.kpi b{{font-size:20px;color:#e6f4fb;display:block}}
.kpi span{{font-size:12px;color:#8cb2cf}}
table{{width:100%;border-collapse:collapse;font-size:13px}}
th,td{{padding:10px;border-bottom:1px solid #1b3147;text-align:left;vertical-align:top}}
th{{color:#8cb2cf;font-weight:600}}
.num{{text-align:right;white-space:nowrap;font-family:ui-monospace,monospace}}
.sub{{font-size:12px;color:#8cb2cf;margin-top:3px}}
.note{{margin-top:6px;padding:6px 8px;background:#162d3f;border-left:3px solid #38bdf8;border-radius:4px;font-size:12px}}
.pill{{display:inline-block;padding:2px 8px;border-radius:99px;font-size:11px;font-weight:600}}
.pill.ok{{background:#0d3b32;color:#5eead4}}
.pill.mid{{background:#1c324a;color:#7ce4fc}}
.pill.warn{{background:#3f2319;color:#fdba74}}
</style></head><body><div class="wrap">
<div class="card">
<h1>SLClean AI Session Research Report (SLC020)</h1>
<div class="kpis">
  <div class="kpi"><b>{}</b><span>Total AI Sessions ({})</span></div>
  <div class="kpi"><b>{}</b><span>Abandoned / Orphaned ({})</span></div>
  <div class="kpi"><b>{}</b><span>Active / Recent (&lt;7d)</span></div>
  <div class="kpi"><b>{}</b><span>Annotated / {} Pinned Keep</span></div>
</div>
</div>
<div class="card"><table><thead><tr><th>Agent</th><th>Session Topic &amp; Notes</th><th>Idle Status</th><th class="num">Size</th></tr></thead><tbody>{}</tbody></table></div>
</div></body></html>"##,
        env!("CARGO_PKG_VERSION"),
        report.total_count,
        fmt_bytes(report.total_bytes),
        report.abandoned_count,
        fmt_bytes(report.abandoned_bytes),
        report.active_count,
        report.annotated_count,
        report.pinned_count,
        rows,
    )
}

pub fn render_badge_json(report: &AiSessionReport) -> Value {
    let color = if report.abandoned_count == 0 {
        "brightgreen"
    } else if report.abandoned_bytes >= 512 * 1024 * 1024 {
        "orange"
    } else {
        "blue"
    };
    json!({
        "schemaVersion": 1,
        "label": "ai sessions",
        "message": format!("{} total | {} stale ({})", report.total_count, report.abandoned_count, fmt_bytes(report.abandoned_bytes)),
        "color": color,
    })
}

pub fn render_sarif(report: &AiSessionReport) -> Value {
    let results: Vec<Value> = report
        .sessions
        .iter()
        .filter(|s| s.verdict == "safe_delete" || s.status == "abandoned" || s.status == "orphaned")
        .map(|s| {
            json!({
                "ruleId": "SLC020",
                "level": if s.status == "orphaned" { "warning" } else { "note" },
                "message": {
                    "text": format!(
                        "[{}] {} - idle {} days ({}) - {}",
                        s.agent_label,
                        s.title,
                        s.idle_days,
                        fmt_bytes(s.bytes),
                        s.summary
                    )
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": s.primary_path.to_string_lossy() }
                    }
                }]
            })
        })
        .collect();

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "SLClean",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/SalyyS1/SLClean",
                    "rules": [{
                        "id": "SLC020",
                        "name": "AbandonedOrOrphanedAiSession",
                        "shortDescription": {
                            "text": "Local AI coding session inactive beyond stale threshold or tied to a deleted workspace"
                        }
                    }]
                }
            },
            "results": results
        }]
    })
}

// -----------------------------------------------------------------------------
// Parsing & Filesystem Helpers
// -----------------------------------------------------------------------------
fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file_size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn path_bytes(path: &Path) -> u64 {
    if path.is_file() {
        return file_size(path);
    }
    let cancel = AtomicBool::new(false);
    sizer::dir_stats(path, &cancel).bytes
}

fn modified_epoch(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn created_or_modified_epoch(path: &Path) -> u64 {
    let Ok(meta) = fs::metadata(path) else {
        return 0;
    };
    meta.created()
        .ok()
        .or_else(|| meta.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn stable_id(agent: &str, path: &Path) -> String {
    let mut h = Sha256::new();
    h.update(agent.as_bytes());
    h.update(b"::");
    h.update(path.to_string_lossy().as_bytes());
    let digest = h.finalize();
    format!("aisess-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3],
        digest[4], digest[5], digest[6], digest[7])
}

fn short_key(key: &str) -> String {
    key.chars().take(12).collect()
}

fn read_head_and_tail_lines(path: &Path, max_head: usize, tail_bytes: u64) -> (Vec<String>, Vec<String>) {
    let Ok(mut f) = File::open(path) else {
        return (Vec::new(), Vec::new());
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut head = Vec::new();
    {
        let reader = BufReader::new(&f);
        for line in reader.lines().take(max_head) {
            if let Ok(l) = line {
                if !l.trim().is_empty() {
                    head.push(l);
                }
            }
        }
    }
    let mut tail = Vec::new();
    if len > tail_bytes {
        if f.seek(SeekFrom::Start(len - tail_bytes)).is_ok() {
            let mut buf = Vec::new();
            if f.read_to_end(&mut buf).is_ok() {
                let s = String::from_utf8_lossy(&buf);
                // Drop first partial line after arbitrary byte seek.
                for ln in s.lines().skip(1) {
                    if !ln.trim().is_empty() {
                        tail.push(ln.to_string());
                    }
                }
            }
        }
    }
    (head, tail)
}

fn extract_message_text(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    if let Some(arr) = v.as_array() {
        let mut out = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(s.to_string());
            } else if let Some(t) = item.get("text").and_then(|x| x.as_str()) {
                out.push(t.to_string());
            }
        }
        if !out.is_empty() {
            return Some(out.join(" "));
        }
    }
    None
}

fn clean_prompt_text(raw: &str) -> String {
    let mut s = raw.replace('\r', "\n");
    for tag in [
        "USER_REQUEST",
        "CONTEXT_SUMMARY",
        "SYSTEM_MESSAGE",
        "ADDITIONAL_METADATA",
        "ide_opened_file",
        "ide_selection",
        "command-message",
        "command-name",
    ] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if tag == "USER_REQUEST" {
            if let Some(start) = s.find(&open) {
                let rest = &s[start + open.len()..];
                if let Some(end) = rest.find(&close) {
                    s = rest[..end].to_string();
                    continue;
                }
            }
        }
        while let Some(start) = s.find(&open) {
            if let Some(end_rel) = s[start..].find(&close) {
                s.replace_range(start..start + end_rel + close.len(), " ");
            } else {
                s.replace_range(start..start + open.len(), " ");
            }
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut it = s.chars();
    let collected: String = it.by_ref().take(max).collect();
    if it.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

fn parse_pbtxt_title(raw: &str) -> Option<String> {
    let marker = "title:\"";
    let start = raw.find(marker)? + marker.len();
    let bytes = raw.as_bytes();
    let mut i = start;
    let mut out: Vec<u8> = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            break;
        }
        if b == b'\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            match next {
                b'n' => {
                    out.push(b' ');
                    i += 2;
                }
                b't' => {
                    out.push(b' ');
                    i += 2;
                }
                b'"' | b'\\' => {
                    out.push(next);
                    i += 2;
                }
                b'0'..=b'7' if i + 3 < bytes.len() => {
                    if let Ok(oct) = std::str::from_utf8(&bytes[i + 1..i + 4])
                        .ok()
                        .and_then(|s| u8::from_str_radix(s, 8).ok())
                        .ok_or(())
                    {
                        out.push(oct);
                        i += 4;
                    } else {
                        out.push(b);
                        i += 1;
                    }
                }
                _ => {
                    out.push(next);
                    i += 2;
                }
            }
        } else {
            out.push(b);
            i += 1;
        }
    }
    let decoded = String::from_utf8_lossy(&out).trim().to_string();
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn read_vscode_workspace_folder(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let uri = v.get("folder").and_then(|x| x.as_str())?;
    decode_file_uri(uri)
}

fn decode_file_uri(uri: &str) -> Option<String> {
    let stripped = uri.strip_prefix("file:///").or_else(|| uri.strip_prefix("file://"))?;
    let mut bytes = Vec::with_capacity(stripped.len());
    let raw = stripped.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8_lossy(&bytes).to_string();
    if decoded.len() >= 2 && decoded.as_bytes()[1] == b':' {
        Some(decoded.replace('/', "\\"))
    } else if uri.starts_with("file:///") && !decoded.starts_with('/') {
        Some(format!("/{decoded}"))
    } else {
        Some(decoded)
    }
}

fn parse_timestamp_val(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    if let Some(s) = v.as_str() {
        return parse_iso8601_epoch(s);
    }
    None
}

fn parse_iso8601_epoch(s: &str) -> Option<u64> {
    // Handles YYYY-MM-DDTHH:MM:SS(.fff)(Z|+00:00)
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    let hh: u64 = s[11..13].parse().ok()?;
    let mm: u64 = s[14..16].parse().ok()?;
    let ss: u64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hh * 3_600 + mm * 60 + ss)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (m as u64 + if m > 2 { 0 } else { 12 }) - 3;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.0} KB", f / KB)
    } else {
        format!("{b} B")
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso8601_and_pbtxt_titles_accurately() {
        assert_eq!(parse_iso8601_epoch("2026-11-17T17:28:56Z"), Some(1_794_936_536));
        assert_eq!(
            parse_pbtxt_title(r#"title:"Dọn Rác Máy Tính"  plan_execute:true"#),
            Some("Dọn Rác Máy Tính".into())
        );
        assert_eq!(
            parse_pbtxt_title(r#"title:"A \304\220 B""#),
            Some("A Đ B".into())
        );
    }

    #[test]
    fn scans_claude_codex_antigravity_cline_and_persists_keep_notes() {
        let tmp = std::env::temp_dir().join(format!("slclean_ai_sess_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let home = tmp.join("home");
        let cfg = tmp.join("config");
        let notes_path = cfg.join("vn.salyyy.slclean").join("ai-session-notes.json");
        let live_ws = tmp.join("live-project");
        fs::create_dir_all(&live_ws).unwrap();

        // 1. Claude Code session with deleted workspace -> orphaned
        let claude_dir = home.join(".claude").join("projects").join("-tmp-deleted-repo");
        fs::create_dir_all(&claude_dir).unwrap();
        let claude_file = claude_dir.join("sess-111.jsonl");
        fs::write(
            &claude_file,
            concat!(
                r#"{"type":"user","timestamp":"2026-10-01T10:00:00Z","cwd":"/nonexistent/deleted-repo","gitBranch":"feat/auth","message":{"role":"user","content":"Refactor JWT login flow"}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-10-01T10:12:00Z","message":{"role":"assistant","model":"claude-sonnet-4","content":[{"type":"text","text":"Done"}]}}"#,
                "\n"
            ),
        )
        .unwrap();

        // 2. Codex rollout session with live workspace (old -> abandoned)
        let codex_dir = home.join(".codex").join("sessions").join("2026").join("10").join("05");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_file = codex_dir.join("rollout-2026-10-05-abc.jsonl");
        let live_ws_json = serde_json::to_string(&live_ws.to_string_lossy().to_string()).unwrap();
        fs::write(
            &codex_file,
            format!(
                "{{\"timestamp\":\"2026-10-05T08:00:00Z\",\"type\":\"turn_context\",\"payload\":{{\"cwd\":{live_ws_json},\"git_branch\":\"main\",\"model\":\"gpt-5-codex\"}}}}\n\
                 {{\"timestamp\":\"2026-10-05T08:05:00Z\",\"type\":\"response_item\",\"payload\":{{\"role\":\"user\",\"content\":[{{\"text\":\"Optimize SQLite query index\"}}]}}}}\n"
            ),
        )
        .unwrap();

        // 3. Antigravity session (annotations + conversation db + brain transcript)
        let ag_root = home.join(".gemini").join("antigravity-cli");
        fs::create_dir_all(ag_root.join("conversations")).unwrap();
        fs::create_dir_all(ag_root.join("annotations")).unwrap();
        let ag_logs = ag_root.join("brain").join("uuid-ag-1").join(".system_generated").join("logs");
        fs::create_dir_all(&ag_logs).unwrap();
        fs::write(ag_root.join("conversations").join("uuid-ag-1.db"), vec![0u8; 4096]).unwrap();
        fs::write(
            ag_root.join("annotations").join("uuid-ag-1.pbtxt"),
            r#"title:"Upgrade SLPaste Aqua Theme""#,
        )
        .unwrap();
        fs::write(
            ag_logs.join("transcript.jsonl"),
            r#"{"step_index":0,"type":"USER_INPUT","created_at":"2026-12-04T09:00:00Z","content":"<USER_REQUEST>Build crystal aqua theme</USER_REQUEST>"}"#,
        )
        .unwrap();

        // 4. Cline task
        let cline_task = cfg
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("saoudrizwan.claude-dev")
            .join("tasks")
            .join("1700000000000");
        fs::create_dir_all(&cline_task).unwrap();
        fs::write(
            cline_task.join("ui_messages.json"),
            r#"[{"ts":1760000000000,"type":"say","say":"task","text":"Build Vite plugin for icons"}]"#,
        )
        .unwrap();

        let now = parse_iso8601_epoch("2026-12-04T10:00:00Z").unwrap();
        let rep = scan_with_env(Some(&home), Some(&cfg), &[], Some(&notes_path), 14, now);
        assert_eq!(rep.total_count, 4);

        let claude = rep.sessions.iter().find(|s| s.agent == "claude-code").unwrap();
        assert_eq!(claude.status, "orphaned");
        assert!(!claude.workspace_exists);
        assert_eq!(claude.title, "Refactor JWT login flow");
        assert_eq!(claude.git_branch.as_deref(), Some("feat/auth"));
        assert!(claude.idle_days >= 60);

        let codex = rep.sessions.iter().find(|s| s.agent == "codex").unwrap();
        assert_eq!(codex.status, "abandoned");
        assert_eq!(codex.verdict, "safe_delete");
        assert_eq!(codex.title, "Optimize SQLite query index");

        let ag = rep.sessions.iter().find(|s| s.agent == "antigravity").unwrap();
        assert_eq!(ag.status, "active");
        assert_eq!(ag.verdict, "keep");
        assert_eq!(ag.title, "Upgrade SLPaste Aqua Theme");
        assert!(ag.bytes >= 4096);

        // Persist user note + Keep pin on codex session -> verdict becomes "keep"
        upsert_note_at(
            &notes_path,
            &codex.id,
            "Keep for Q4 benchmark reference".into(),
            vec!["important".into()],
            true,
        )
        .unwrap();
        let rep2 = scan_with_env(Some(&home), Some(&cfg), &[], Some(&notes_path), 14, now);
        let codex2 = rep2.sessions.iter().find(|s| s.id == codex.id).unwrap();
        assert!(codex2.pinned_keep);
        assert_eq!(codex2.verdict, "keep");
        assert_eq!(codex2.user_note, "Keep for Q4 benchmark reference");
        assert_eq!(rep2.pinned_count, 1);
        assert_eq!(rep2.annotated_count, 1);

        let sarif = render_sarif(&rep2);
        assert!(sarif.to_string().contains("SLC020"));
        assert!(render_html(&rep2).contains("Upgrade SLPaste Aqua Theme"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
