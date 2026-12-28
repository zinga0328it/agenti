//! Local ALE development workspaces and isolated task execution.

use crate::{Audit, Database};
use chrono::Utc;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::{Component, Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::Mutex,
    time::{timeout, Duration},
};
use uuid::Uuid;

const EINSTEIN_ROOT: &str = "/home/ale/einstein";
const STATE_ROOT: &str = "/home/ale/einstein/.ale-swarm";
const COPILOT_MODEL_ARGS: [&str; 2] = ["--model", "gpt-5.3-codex"];
const DEV_IMAGE: &str = "ale-swarm-dev:latest";
const CODEX_NETWORK: &str = "ale-swarm-openai-internal";
const OPENAI_PROXY_ALIAS: &str = "openai-proxy";
const OPENAI_PROXY_PORT: &str = "3128";
const MAX_FILE_BYTES: usize = 1024 * 1024;
const MAX_LOG_BYTES: usize = 512 * 1024;
const MAX_LISTED_FILES: usize = 1000;
const MAX_SCANNED_FILES: usize = 200_000;
const MAX_SNAPSHOT_FILES: usize = 20_000;
const MAX_SNAPSHOT_BYTES: usize = 128 * 1024 * 1024;
const TASK_TIMEOUT: Duration = Duration::from_secs(30 * 60);
type DevTaskRow = (
    String,
    String,
    String,
    String,
    Option<i64>,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
const SNAPSHOT_EXCLUDED_DIRS: &[&str] = &[
    ".ale-swarm",
    ".git",
    ".lake",
    "target",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
];
const TASK_KINDS: &[&str] = &[
    "cargo_build",
    "cargo_test",
    "cargo_run",
    "cargo_fetch",
    "cargo_fmt",
    "cargo_clippy",
    "lake_build",
    "lake_run",
    "lake_test",
    "lake_check",
    "lake_update",
    "mathlib_cache",
    "python_env",
    "python_install",
    "python_test",
    "python_run",
    "copilot",
    "codex",
    "codex_security",
];

static WORKSPACE_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Clone)]
pub struct AleDev {
    db: Database,
}

impl AleDev {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub async fn auth_status(&self) -> Result<Value, String> {
        self.ensure_schema().await?;
        let codex = executor_auth_ready("codex")?;
        let security = executor_auth_ready("security")?;
        self.audit(
            "ALE_DEV_AUTH_STATUS_READ",
            ".ale-swarm/auth",
            json!({"codex_authenticated": codex, "codex_security_authenticated": security}),
        )
        .await?;
        Ok(json!({
            "codex": {"authenticated": codex, "auth_dir": format!("{STATE_ROOT}/auth/codex")},
            "codex_security": {"authenticated": security, "auth_dir": format!("{STATE_ROOT}/auth/security")},
        }))
    }

    async fn ensure_schema(&self) -> Result<(), String> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS ale_dev_tasks (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                target TEXT,
                status TEXT NOT NULL,
                snapshot_id TEXT,
                session_id TEXT,
                resume_session INTEGER NOT NULL DEFAULT 0,
                log TEXT NOT NULL DEFAULT '',
                exit_code INTEGER,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(self.db.pool())
        .await
        .map_err(|_| "ALE development storage is unavailable.".to_string())?;
        let columns: Vec<(i64, String, String, i64, Option<String>, i64)> =
            sqlx::query_as("PRAGMA table_info(ale_dev_tasks)")
                .fetch_all(self.db.pool())
                .await
                .map_err(|_| "ALE development storage is unavailable.".to_string())?;
        if !columns.iter().any(|column| column.1 == "snapshot_id") {
            sqlx::query("ALTER TABLE ale_dev_tasks ADD COLUMN snapshot_id TEXT")
                .execute(self.db.pool())
                .await
                .map_err(|_| "ALE development storage migration failed.".to_string())?;
        }
        if !columns.iter().any(|column| column.1 == "target") {
            sqlx::query("ALTER TABLE ale_dev_tasks ADD COLUMN target TEXT")
                .execute(self.db.pool())
                .await
                .map_err(|_| "ALE development storage migration failed.".to_string())?;
        }
        if !columns.iter().any(|column| column.1 == "session_id") {
            sqlx::query("ALTER TABLE ale_dev_tasks ADD COLUMN session_id TEXT")
                .execute(self.db.pool())
                .await
                .map_err(|_| "ALE development storage migration failed.".to_string())?;
        }
        if !columns.iter().any(|column| column.1 == "resume_session") {
            sqlx::query(
                "ALTER TABLE ale_dev_tasks ADD COLUMN resume_session INTEGER NOT NULL DEFAULT 0",
            )
            .execute(self.db.pool())
            .await
            .map_err(|_| "ALE development storage migration failed.".to_string())?;
        }
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS ale_dev_backups (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                path TEXT NOT NULL,
                existed INTEGER NOT NULL,
                content BLOB,
                created_at TEXT NOT NULL
            )",
        )
        .execute(self.db.pool())
        .await
        .map_err(|_| "ALE development storage is unavailable.".to_string())?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS ale_dev_snapshots (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                snapshot_path TEXT NOT NULL,
                file_count INTEGER NOT NULL,
                total_bytes INTEGER NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(self.db.pool())
        .await
        .map_err(|_| "ALE development storage is unavailable.".to_string())?;
        Ok(())
    }

    pub async fn create_project(&self, name: &str, template: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let name = name.trim();
        if name.is_empty()
            || name.len() > 128
            || !matches!(template, "empty" | "cargo" | "lean" | "python")
        {
            return Err("Project name or template is invalid.".into());
        }
        let id = project_id(name);
        let _guard = WORKSPACE_LOCK.lock().await;
        let root = einstein_root()?;
        let project = root.join(&id);
        if project.exists() {
            return Err("A project with that identifier already exists.".into());
        }
        std::fs::create_dir(&project)
            .map_err(|_| "Could not create the project workspace.".to_string())?;
        let files = template_files(name, template, &id);
        for (relative, content) in files {
            let path = project.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|_| "Could not initialize the project template.".to_string())?;
            }
            if std::fs::write(&path, content).is_err() {
                let _ = std::fs::remove_dir_all(&project);
                return Err("Could not initialize the project template.".into());
            }
        }
        self.audit(
            "ALE_DEV_PROJECT_CREATED",
            &id,
            json!({"name": name, "template": template}),
        )
        .await?;
        Ok(json!({"project_id": id, "name": name, "template": template, "path": project}))
    }

    pub async fn list_projects(&self) -> Result<Value, String> {
        let root = match einstein_root_checked() {
            Ok(Some(root)) => root,
            Ok(None) => return Ok(json!({"items": []})),
            Err(error) => return Err(error),
        };
        let mut items = Vec::new();
        for entry in
            std::fs::read_dir(root).map_err(|_| "Could not list ALE workspaces.".to_string())?
        {
            let entry = entry.map_err(|_| "Could not list ALE workspaces.".to_string())?;
            let metadata = entry
                .file_type()
                .map_err(|_| "Could not inspect a workspace.".to_string())?;
            if metadata.is_dir()
                && !metadata.is_symlink()
                && valid_project_id(&entry.file_name().to_string_lossy())
            {
                items.push(json!({"project_id": entry.file_name(), "path": entry.path()}));
            }
        }
        items.sort_by(|left, right| {
            left["project_id"]
                .as_str()
                .cmp(&right["project_id"].as_str())
        });
        self.audit("ALE_DEV_PROJECTS_LISTED", "", json!({"count": items.len()}))
            .await?;
        Ok(json!({"items": items}))
    }

    pub async fn prepare_agent(&self, project_id: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let project = project_dir(project_id)?;
        self.audit("ALE_DEV_AGENT_PREPARATION_STARTED", project_id, json!({}))
            .await?;
        let created = crate::agent_workspace::ensure_project_guidance(&project, project_id)?;
        self.audit(
            "ALE_DEV_AGENT_PREPARED",
            project_id,
            json!({"created_files": created}),
        )
        .await?;
        Ok(json!({
            "project_id": project_id,
            "path": project,
            "created_files": created,
            "agent_started": false,
            "permissions_changed": false
        }))
    }

    pub async fn create_directory(
        &self,
        project_id: &str,
        relative: &str,
    ) -> Result<Value, String> {
        self.ensure_schema().await?;
        let rel = safe_relative(relative)?;
        if is_sensitive_path(&rel) {
            return Err("Credential-like directories cannot be created through MCP.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let target = checked_path(&project, &rel, true)?;
        std::fs::create_dir_all(&target)
            .map_err(|_| "Could not create the project directory.".to_string())?;
        self.audit(
            "ALE_DEV_DIRECTORY_CREATED",
            project_id,
            json!({"path": relative}),
        )
        .await?;
        Ok(json!({"project_id": project_id, "path": relative}))
    }

    pub async fn list_files(&self, project_id: &str, offset: usize) -> Result<Value, String> {
        if offset > MAX_SCANNED_FILES {
            return Err("File list offset exceeds the maximum scan window.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let mut files = Vec::new();
        collect_files(&project, &project, &mut files)?;
        files.sort();
        let total = files.len();
        let start = offset.min(total);
        let end = start.saturating_add(MAX_LISTED_FILES).min(total);
        let page = files[start..end].to_vec();
        let truncated = end < total || total == MAX_SCANNED_FILES;
        let next_offset = truncated.then_some(end);
        self.audit(
            "ALE_DEV_FILES_LISTED",
            project_id,
            json!({"offset": offset, "count": page.len()}),
        )
        .await?;
        Ok(
            json!({"project_id": project_id, "files": page, "offset": offset, "next_offset": next_offset, "truncated": truncated}),
        )
    }

    pub async fn read_file(&self, project_id: &str, relative: &str) -> Result<Value, String> {
        let rel = safe_relative(relative)?;
        if is_sensitive_path(&rel) {
            let _ = self
                .audit(
                    "ALE_DEV_CREDENTIAL_READ_DENIED",
                    project_id,
                    json!({"path": relative}),
                )
                .await;
            return Err("Credential-like files are not readable through MCP.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let path = checked_path(&project, &rel, false)?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| "Project file was not found.".to_string())?;
        if !metadata.is_file() || metadata.len() as usize > MAX_FILE_BYTES {
            return Err("Project file is not a regular file or exceeds 1 MiB.".into());
        }
        let content = std::fs::read_to_string(path)
            .map_err(|_| "Project file is not valid UTF-8.".to_string())?;
        self.audit("ALE_DEV_FILE_READ", project_id, json!({"path": relative}))
            .await?;
        Ok(json!({"project_id": project_id, "path": relative, "content": content}))
    }

    pub async fn write_file(
        &self,
        project_id: &str,
        relative: &str,
        content: &str,
    ) -> Result<Value, String> {
        if content.len() > MAX_FILE_BYTES {
            return Err("File content exceeds 1 MiB.".into());
        }
        self.ensure_schema().await?;
        let rel = safe_relative(relative)?;
        if is_sensitive_path(&rel) {
            return Err("Credential-like files cannot be modified through MCP.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let path = checked_path(&project, &rel, true)?;
        let backup_id = save_backup(&self.db, project_id, relative, &path).await?;
        atomic_write(&path, content.as_bytes())?;
        self.audit("ALE_DEV_FILE_WRITTEN", project_id, json!({"path": relative, "backup_id": backup_id, "sha256": hex::encode(Sha256::digest(content.as_bytes()))})).await?;
        Ok(json!({"project_id": project_id, "path": relative, "backup_id": backup_id}))
    }

    pub async fn edit_file(
        &self,
        project_id: &str,
        relative: &str,
        old: &str,
        new: &str,
    ) -> Result<Value, String> {
        if old.is_empty() || old.len() > MAX_FILE_BYTES || new.len() > MAX_FILE_BYTES {
            return Err("Edit content is invalid or exceeds 1 MiB.".into());
        }
        self.ensure_schema().await?;
        let rel = safe_relative(relative)?;
        if is_sensitive_path(&rel) {
            return Err("Credential-like files cannot be modified through MCP.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let path = checked_path(&project, &rel, false)?;
        let current = std::fs::read_to_string(&path)
            .map_err(|_| "Project file is not valid UTF-8.".to_string())?;
        if current.matches(old).count() != 1 {
            return Err("The selected text must occur exactly once.".into());
        }
        let updated = current.replacen(old, new, 1);
        if updated.len() > MAX_FILE_BYTES {
            return Err("Edited file exceeds 1 MiB.".into());
        }
        let backup_id = save_backup(&self.db, project_id, relative, &path).await?;
        atomic_write(&path, updated.as_bytes())?;
        self.audit("ALE_DEV_FILE_EDITED", project_id, json!({"path": relative, "backup_id": backup_id, "sha256": hex::encode(Sha256::digest(updated.as_bytes()))})).await?;
        Ok(json!({"project_id": project_id, "path": relative, "backup_id": backup_id}))
    }

    pub async fn rollback_file(&self, project_id: &str, backup_id: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let row: Option<(String, i64, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT path, existed, content FROM ale_dev_backups WHERE id=? AND project_id=?",
        )
        .bind(backup_id)
        .bind(project_id)
        .fetch_optional(self.db.pool())
        .await
        .map_err(|_| "Could not load the requested backup.".to_string())?;
        let (relative, existed, content) = row.ok_or("Backup was not found for this project.")?;
        let rel = safe_relative(&relative)?;
        if is_sensitive_path(&rel) {
            return Err("Credential-like files cannot be restored through MCP.".into());
        }
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let path = checked_path(&project, &rel, true)?;
        save_backup(&self.db, project_id, &relative, &path).await?;
        if existed == 1 {
            atomic_write(
                &path,
                content.as_deref().ok_or("Backup content is unavailable.")?,
            )?;
        } else if path.exists() {
            std::fs::remove_file(path)
                .map_err(|_| "Could not restore the file backup.".to_string())?;
        }
        self.audit(
            "ALE_DEV_FILE_ROLLED_BACK",
            project_id,
            json!({"path": relative, "backup_id": backup_id}),
        )
        .await?;
        Ok(json!({"project_id": project_id, "path": relative, "restored": true}))
    }

    pub async fn snapshot_project(&self, project_id: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let (snapshot_id, file_count, total_bytes) =
            create_project_snapshot(&self.db, project_id, &project).await?;
        self.audit("ALE_DEV_PROJECT_SNAPSHOTTED", project_id, json!({"snapshot_id": snapshot_id, "file_count": file_count, "total_bytes": total_bytes})).await?;
        Ok(
            json!({"project_id": project_id, "snapshot_id": snapshot_id, "file_count": file_count, "total_bytes": total_bytes}),
        )
    }

    pub async fn rollback_project(
        &self,
        project_id: &str,
        snapshot_id: &str,
    ) -> Result<Value, String> {
        self.ensure_schema().await?;
        let _guard = WORKSPACE_LOCK.lock().await;
        let project = project_dir(project_id)?;
        let metadata: Option<(String, i64, i64)> = sqlx::query_as(
            "SELECT snapshot_path,file_count,total_bytes FROM ale_dev_snapshots WHERE id=? AND project_id=?",
        )
        .bind(snapshot_id)
        .bind(project_id)
        .fetch_optional(self.db.pool())
        .await
        .map_err(|_| "Could not load the project snapshot.".to_string())?;
        let (snapshot_path, file_count, total_bytes) =
            metadata.ok_or("Snapshot was not found for this project.")?;
        let source = PathBuf::from(snapshot_path);
        let source_metadata = std::fs::symlink_metadata(&source)
            .map_err(|_| "Project snapshot is unavailable.".to_string())?;
        if !source.starts_with(Path::new(STATE_ROOT).join("snapshots"))
            || !source_metadata.is_dir()
            || source_metadata.file_type().is_symlink()
        {
            return Err("Project snapshot path is invalid.".into());
        }
        let (safety_snapshot, _, _) =
            create_project_snapshot(&self.db, project_id, &project).await?;
        restore_project_snapshot(&project, &source)?;
        self.audit("ALE_DEV_PROJECT_ROLLED_BACK", project_id, json!({"snapshot_id": snapshot_id, "safety_snapshot_id": safety_snapshot, "file_count": file_count, "total_bytes": total_bytes})).await?;
        Ok(
            json!({"project_id": project_id, "snapshot_id": snapshot_id, "safety_snapshot_id": safety_snapshot, "restored_files": file_count}),
        )
    }

    pub async fn start_task(
        &self,
        project_id: &str,
        kind: &str,
        prompt: Option<&str>,
        target: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<Value, String> {
        self.ensure_schema().await?;
        if !TASK_KINDS.contains(&kind) {
            return Err("Task kind is not supported.".into());
        }
        let delegated = matches!(kind, "copilot" | "codex");
        if delegated != prompt.is_some()
            || prompt.is_some_and(|value| value.trim().is_empty() || value.len() > 8192)
            || (kind == "codex_security" && prompt.is_some())
        {
            return Err("Task prompt is missing, unexpected, or exceeds 8 KiB.".into());
        }
        let project = project_dir(project_id)?;
        let target_path = match (kind, target) {
            ("python_run", Some(path)) => {
                let relative = safe_relative(path)?;
                if !path.ends_with(".py")
                    || is_sensitive_path(&relative)
                    || !checked_path(&project, &relative, false)?.is_file()
                {
                    return Err("Python target must be an existing, non-sensitive .py file inside the project.".into());
                }
                Some(path)
            }
            ("python_run", None) => Some("main.py"),
            ("lake_run", Some(executable))
                if !executable.is_empty()
                    && executable.len() <= 128
                    && executable.as_bytes()[0].is_ascii_alphanumeric()
                    && executable.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
                    }) =>
            {
                Some(executable)
            }
            ("lake_run", _) => return Err("A valid Lake executable name is required.".into()),
            (_, Some(_)) => return Err("A target path is accepted only for python_run.".into()),
            (_, None) => None,
        };
        let id = format!("dev-{}", Uuid::new_v4());
        let (session_id, resume_session) = match (kind, session_id) {
            ("copilot", Some(value)) => {
                Uuid::parse_str(value)
                    .map_err(|_| "Copilot session_id must be a valid UUID.".to_string())?;
                let owner: Option<(String,)> = sqlx::query_as(
                    "SELECT project_id FROM ale_dev_tasks WHERE session_id=? LIMIT 1",
                )
                .bind(value)
                .fetch_optional(self.db.pool())
                .await
                .map_err(|_| "Could not validate the Copilot session.".to_string())?;
                if owner.is_some_and(|row| row.0 != project_id) {
                    return Err("Copilot session_id belongs to another project.".into());
                }
                (Some(value.to_string()), true)
            }
            ("copilot", None) => (Some(Uuid::new_v4().to_string()), false),
            (_, _) => (None, false),
        };
        let now = Utc::now().to_rfc3339();
        sqlx::query("INSERT INTO ale_dev_tasks (id,project_id,kind,target,session_id,resume_session,status,created_at,updated_at) VALUES (?,?,?,?,?,?,'queued',?,?)")
            .bind(&id).bind(project_id).bind(kind).bind(target_path).bind(&session_id).bind(resume_session).bind(&now).bind(&now)
            .execute(self.db.pool()).await.map_err(|_| "Could not persist the development task.".to_string())?;
        let prompt_hash = prompt.map(|value| hex::encode(Sha256::digest(value.as_bytes())));
        if self
            .audit(
                "ALE_DEV_TASK_QUEUED",
                project_id,
                json!({"task_id": id, "kind": kind, "prompt_sha256": prompt_hash}),
            )
            .await
            .is_err()
        {
            let _ = sqlx::query("DELETE FROM ale_dev_tasks WHERE id=? AND status='queued'")
                .bind(&id)
                .execute(self.db.pool())
                .await;
            return Err("Could not audit the development task.".into());
        }
        let dev = self.clone();
        let task_id = id.clone();
        let prompt = prompt.map(str::to_string);
        tokio::spawn(async move {
            dev.execute_task(&task_id, prompt).await;
        });
        Ok(
            json!({"task_id": id, "project_id": project_id, "kind": kind, "status": "queued", "session_id": session_id}),
        )
    }

    pub async fn delegate(
        &self,
        project_id: &str,
        provider: &str,
        prompt: &str,
        session_id: Option<&str>,
    ) -> Result<Value, String> {
        if !matches!(provider, "copilot" | "codex") {
            return Err("Only Copilot and Codex CLI delegation is available.".into());
        }
        if provider == "codex" && !executor_auth_ready("codex")? {
            return Err(format!(
                "Codex executor is not authenticated. Configure its dedicated login in {STATE_ROOT}/auth/codex."
            ));
        }
        self.prepare_agent(project_id).await?;
        self.start_task(project_id, provider, Some(prompt), None, session_id)
            .await
    }

    pub async fn security_scan(&self, project_id: &str) -> Result<Value, String> {
        if !executor_auth_ready("security")? {
            return Err(format!(
                "Codex Security executor is not authenticated. Configure its dedicated login in {STATE_ROOT}/auth/security."
            ));
        }
        self.start_task(project_id, "codex_security", None, None, None)
            .await
    }

    pub async fn get_task(&self, task_id: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let task: Option<DevTaskRow> = sqlx::query_as(
            "SELECT id,project_id,kind,status,exit_code,log,updated_at,snapshot_id,target,session_id FROM ale_dev_tasks WHERE id=?",
        ).bind(task_id).fetch_optional(self.db.pool()).await.map_err(|_| "Could not retrieve the task.".to_string())?;
        let (
            id,
            project_id,
            kind,
            status,
            exit_code,
            log,
            updated_at,
            snapshot_id,
            target,
            session_id,
        ) = task.ok_or("Task was not found.")?;
        Ok(
            json!({"task_id": id, "project_id": project_id, "kind": kind, "status": status, "exit_code": exit_code, "log": log, "updated_at": updated_at, "snapshot_id": snapshot_id, "target": target, "session_id": session_id}),
        )
    }

    pub async fn list_tasks(&self, project_id: &str) -> Result<Value, String> {
        self.ensure_schema().await?;
        let tasks: Vec<(String, String, String, Option<i64>, String)> = sqlx::query_as(
            "SELECT id,kind,status,exit_code,updated_at FROM ale_dev_tasks WHERE project_id=? ORDER BY created_at DESC LIMIT 100",
        ).bind(project_id).fetch_all(self.db.pool()).await.map_err(|_| "Could not list project tasks.".to_string())?;
        let items: Vec<Value> = tasks.into_iter().map(|(id, kind, status, exit_code, updated_at)| json!({"task_id": id, "kind": kind, "status": status, "exit_code": exit_code, "updated_at": updated_at})).collect();
        Ok(json!({"items": items}))
    }

    pub async fn resume(&self) -> Result<(), String> {
        self.ensure_schema().await?;
        sqlx::query(
            "UPDATE ale_dev_tasks SET status='interrupted', updated_at=? WHERE status='running'",
        )
        .bind(Utc::now().to_rfc3339())
        .execute(self.db.pool())
        .await
        .map_err(|_| "Could not recover persisted development tasks.".to_string())?;
        sqlx::query("UPDATE ale_dev_tasks SET status='interrupted',log='Agent task prompt is held only in memory and cannot be resumed after restart.',updated_at=? WHERE status='queued' AND kind IN ('copilot','codex')")
            .bind(Utc::now().to_rfc3339()).execute(self.db.pool()).await
            .map_err(|_| "Could not recover persisted development tasks.".to_string())?;
        let ids: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT id,target FROM ale_dev_tasks WHERE status='queued' ORDER BY created_at",
        )
        .fetch_all(self.db.pool())
        .await
        .map_err(|_| "Could not recover persisted development tasks.".to_string())?;
        for (id, _) in ids {
            let dev = self.clone();
            tokio::spawn(async move {
                dev.execute_task(&id, None).await;
            });
        }
        Ok(())
    }

    async fn audit(
        &self,
        event_type: &str,
        project_id: &str,
        details: Value,
    ) -> Result<(), String> {
        Audit::new(self.db.clone())
            .log_event(
                "ALE".into(),
                None,
                event_type.into(),
                None,
                Some(json!({"project_id": project_id, "details": details}).to_string()),
            )
            .await
            .map(|_| ())
            .map_err(|_| "Could not write the local ALE audit event.".to_string())
    }

    async fn execute_task(&self, task_id: &str, prompt: Option<String>) {
        let _guard = WORKSPACE_LOCK.lock().await;
        let task: Option<(String, String, Option<String>, Option<String>, i64)> = sqlx::query_as(
            "SELECT project_id,kind,target,session_id,resume_session FROM ale_dev_tasks WHERE id=? AND status='queued'",
        )
        .bind(task_id)
        .fetch_optional(self.db.pool())
        .await
        .ok()
        .flatten();
        let Some((project_id, kind, target, session_id, resume_session)) = task else {
            return;
        };
        let now = Utc::now().to_rfc3339();
        if sqlx::query(
            "UPDATE ale_dev_tasks SET status='running',updated_at=? WHERE id=? AND status='queued'",
        )
        .bind(now)
        .bind(task_id)
        .execute(self.db.pool())
        .await
        .map(|result| result.rows_affected() != 1)
        .unwrap_or(true)
        {
            return;
        }
        if kind != "codex_security" {
            let project = match project_dir(&project_id) {
                Ok(project) => project,
                Err(error) => {
                    self.finish_task(task_id, "failed", None, &error).await;
                    return;
                }
            };
            match create_project_snapshot(&self.db, &project_id, &project).await {
                Ok((snapshot_id, file_count, total_bytes)) => {
                    let _ = sqlx::query("UPDATE ale_dev_tasks SET snapshot_id=? WHERE id=?")
                        .bind(&snapshot_id)
                        .bind(task_id)
                        .execute(self.db.pool())
                        .await;
                    let _ = self.audit("ALE_DEV_PROJECT_SNAPSHOTTED", &project_id, json!({"task_id": task_id, "snapshot_id": snapshot_id, "file_count": file_count, "total_bytes": total_bytes})).await;
                }
                Err(error) => {
                    self.finish_task(
                        task_id,
                        "failed",
                        None,
                        &format!("Snapshot failed: {error}"),
                    )
                    .await;
                    return;
                }
            }
        }
        let result = match kind.as_str() {
            "copilot" | "codex" => {
                run_agent(
                    &project_id,
                    &kind,
                    prompt.as_deref().unwrap_or_default(),
                    session_id.as_deref(),
                    resume_session != 0,
                )
                .await
            }
            "codex_security" => run_security_scan(&project_id, task_id).await,
            _ => run_container(&project_id, &kind, target.as_deref()).await,
        };
        match result {
            Ok((code, log)) => {
                self.finish_task(
                    task_id,
                    if code == 0 { "done" } else { "failed" },
                    Some(code),
                    &log,
                )
                .await
            }
            Err(message) => self.finish_task(task_id, "failed", None, &message).await,
        }
    }

    async fn finish_task(&self, task_id: &str, status: &str, exit_code: Option<i32>, log: &str) {
        let context: Option<(String, String)> =
            sqlx::query_as("SELECT project_id,kind FROM ale_dev_tasks WHERE id=?")
                .bind(task_id)
                .fetch_optional(self.db.pool())
                .await
                .ok()
                .flatten();
        let _ = sqlx::query(
            "UPDATE ale_dev_tasks SET status=?,exit_code=?,log=?,updated_at=? WHERE id=?",
        )
        .bind(status)
        .bind(exit_code)
        .bind(log)
        .bind(Utc::now().to_rfc3339())
        .bind(task_id)
        .execute(self.db.pool())
        .await;
        if let Some((project_id, kind)) = context {
            let _ = self.audit("ALE_DEV_TASK_FINISHED", &project_id, json!({"task_id": task_id, "kind": kind, "status": status, "exit_code": exit_code, "log_sha256": hex::encode(Sha256::digest(log.as_bytes()))})).await;
        }
    }
}

async fn run_container(
    project_id: &str,
    kind: &str,
    target: Option<&str>,
) -> Result<(i32, String), String> {
    let project = project_dir(project_id)?;
    reject_sensitive_tree(&project)?;
    ensure_dev_image().await?;
    let (network, command): (bool, Vec<String>) = match kind {
        "cargo_build" => (false, cargo_args(&project, &["cargo", "build"])),
        "cargo_test" => (false, cargo_args(&project, &["cargo", "test"])),
        "cargo_run" => (false, cargo_args(&project, &["cargo", "run"])),
        "cargo_fetch" => (true, cargo_args(&project, &["cargo", "fetch"])),
        "cargo_fmt" => (false, words(&["cargo", "fmt", "--all", "--", "--check"])),
        "cargo_clippy" => (
            false,
            cargo_args(
                &project,
                &["cargo", "clippy", "--all-targets", "--", "-D", "warnings"],
            ),
        ),
        "lake_build" => (false, words(&["lake", "build"])),
        "lake_run" => {
            let executable = target.ok_or("A Lake executable name is required.")?;
            (false, vec!["lake".into(), "exe".into(), executable.into()])
        }
        "lake_test" => (
            false,
            words(&["lake", "env", "lean", "tests/MainTest.lean"]),
        ),
        "lake_check" => (false, words(&["lake", "build"])),
        "lake_update" => (true, words(&["lake", "update"])),
        "mathlib_cache" => (true, words(&["lake", "exe", "cache", "get"])),
        "lean_install" => {
            let toolchain = std::fs::read_to_string(project.join("lean-toolchain"))
                .map_err(|_| "A lean-toolchain file is required.".to_string())?;
            let toolchain = toolchain.trim();
            if !toolchain.starts_with("leanprover/lean4:")
                || !toolchain["leanprover/lean4:".len()..]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            {
                return Err("Only official Lean 4 toolchains can be installed.".into());
            }
            (
                true,
                vec![
                    "elan".into(),
                    "toolchain".into(),
                    "install".into(),
                    toolchain.into(),
                ],
            )
        }
        "python_env" => (false, words(&["python3", "-m", "venv", ".venv"])),
        "python_install" => (
            true,
            words(&[
                ".venv/bin/python",
                "-m",
                "pip",
                "install",
                "-r",
                "requirements.txt",
            ]),
        ),
        "python_test" => (false, words(&[".venv/bin/python", "-m", "pytest"])),
        "python_run" => {
            let target = target.ok_or("Python target is required.")?;
            (false, vec![".venv/bin/python".into(), target.into()])
        }
        _ => return Err("Task kind is not supported.".into()),
    };
    use std::os::unix::fs::MetadataExt;
    let owner =
        std::fs::metadata(&project).map_err(|_| "Project workspace was not found.".to_string())?;
    let user = format!("{}:{}", owner.uid(), owner.gid());
    let (project_cache, elan_cache) = task_cache_paths(project_id)?;
    let mut args: Vec<String> = [
        "run",
        "--rm",
        "--read-only",
        "--user",
        &user,
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "256",
        "--memory",
        "2g",
        "--cpus",
        "2",
        "--tmpfs",
        "/tmp:rw,noexec,nosuid,size=512m",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    if !network {
        args.extend(["--network".into(), "none".into()]);
    }
    args.extend([
        "--mount".into(),
        format!("type=bind,src={},dst=/workspace", project.display()),
        "--workdir".into(),
        "/workspace".into(),
    ]);
    args.extend([
        "--mount".into(),
        format!("type=bind,src={},dst=/cache", project_cache.display()),
    ]);
    args.extend([
        "--mount".into(),
        format!("type=bind,src={},dst=/elan-cache", elan_cache.display()),
    ]);
    if project == Path::new(EINSTEIN_ROOT) {
        args.extend([
            "--tmpfs".into(),
            "/workspace/.ale-swarm:rw,noexec,nosuid,size=32m".into(),
        ]);
    }
    args.extend([
        "--env".into(),
        "PATH=/opt/cargo/bin:/opt/elan/bin:/usr/local/bin:/usr/bin:/bin".into(),
        "--env".into(),
        "RUSTUP_HOME=/opt/rustup".into(),
        "--env".into(),
        "ELAN_HOME=/elan-cache".into(),
        "--env".into(),
        "CARGO_HOME=/cache/cargo-home".into(),
        "--env".into(),
        "HOME=/cache/home".into(),
        DEV_IMAGE.into(),
    ]);
    args.extend(command);

    let mut child = Command::new("/usr/bin/docker")
        .args(args)
        .env_clear()
        .env("HOME", "/tmp")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "Could not start the isolated development container.".to_string())?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Could not read container output.")?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or("Could not read container output.")?;
    timeout(TASK_TIMEOUT, async {
        let (out, err) = tokio::join!(
            read_limited(&mut stdout, MAX_LOG_BYTES),
            read_limited(&mut stderr, MAX_LOG_BYTES)
        );
        let status = child
            .wait()
            .await
            .map_err(|_| "Container status is unavailable.")?;
        Ok::<_, String>((status.code().unwrap_or(1), combine_logs(out?, err?)))
    })
    .await
    .map_err(|_| "Development task exceeded the 30 minute limit.".to_string())?
}

fn words(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn cargo_args(project: &Path, values: &[&str]) -> Vec<String> {
    let mut args = words(values);
    if project.join("Cargo.lock").is_file() && args.len() > 1 {
        args.insert(2, "--locked".into());
    }
    args
}

async fn ensure_dev_image() -> Result<(), String> {
    let mut inspect = Command::new("/usr/bin/docker");
    inspect
        .args(["image", "inspect", DEV_IMAGE])
        .env_clear()
        .env("HOME", "/tmp")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if inspect
        .status()
        .await
        .map(|status| status.success())
        .unwrap_or(false)
    {
        return Ok(());
    }
    let context = Path::new(env!("CARGO_MANIFEST_DIR")).join("sandbox");
    let mut build = Command::new("/usr/bin/docker");
    build
        .args(["build", "--tag", DEV_IMAGE, "--file", "Dockerfile", "."])
        .current_dir(context)
        .env_clear()
        .env("HOME", "/tmp")
        .stdin(Stdio::null());
    let (status, log) = run_bounded_process(build).await?;
    if status != 0 {
        return Err(format!(
            "Could not build the isolated development image: {log}"
        ));
    }
    Ok(())
}

fn task_cache_paths(project_id: &str) -> Result<(PathBuf, PathBuf), String> {
    let cache = ensure_state_child("cache")?;
    let elan = cache.join("elan");
    let project_hash = hex::encode(Sha256::digest(project_id.as_bytes()));
    let project = cache.join(project_hash);
    for path in [&cache, &elan, &project] {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err("Development cache path is unsafe.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(path)
                    .map_err(|_| "Could not initialize development cache.".to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                        .map_err(|_| "Could not secure development cache.".to_string())?;
                }
            }
            Err(_) => return Err("Could not inspect development cache.".into()),
        }
    }
    Ok((project, elan))
}

async fn run_agent(
    project_id: &str,
    provider: &str,
    prompt: &str,
    session_id: Option<&str>,
    resume_session: bool,
) -> Result<(i32, String), String> {
    let project = project_dir(project_id)?;
    reject_sensitive_tree(&project)?;
    let prompt = crate::agent_workspace::compose_prompt(&project, prompt)?;
    if provider == "codex" {
        return run_codex_container(project_id, "codex", &prompt, None).await;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/ale"));
    let mut command = match provider {
        "copilot" => {
            let mut command = Command::new("/home/ale/.local/bin/copilot");
            command
                .current_dir(&project)
                .args(COPILOT_MODEL_ARGS)
                .arg(if resume_session {
                    "--resume"
                } else {
                    "--session-id"
                })
                .arg(session_id.unwrap_or_default())
                .args([
                    "--prompt",
                    &prompt,
                    "--silent",
                    "--no-auto-update",
                    "--no-ask-user",
                    "--add-dir",
                ])
                .arg(&project)
                .args([
                    "--available-tools",
                    "view",
                    "edit",
                    "grep",
                    "glob",
                    "shell",
                    "--allow-tool",
                    "view",
                    "edit",
                    "write",
                    "grep",
                    "glob",
                    "shell(python3:*)",
                    "shell(test:*)",
                    "shell(cat:*)",
                    "shell(wc:*)",
                    "shell(printf:*)",
                ]);
            command
        }
        _ => return Err("Agent provider is unavailable.".into()),
    };
    command
        .env_clear()
        .env("HOME", &home)
        .env("PATH", "/home/ale/.local/bin:/usr/local/bin:/usr/bin:/bin")
        .env("TERM", "dumb")
        .stdin(Stdio::null());
    run_bounded_process(command).await
}

async fn run_security_scan(project_id: &str, task_id: &str) -> Result<(i32, String), String> {
    run_codex_container(project_id, "security", "", Some(task_id)).await
}

async fn run_codex_container(
    project_id: &str,
    provider: &str,
    prompt: &str,
    security_task: Option<&str>,
) -> Result<(i32, String), String> {
    let project = project_dir(project_id)?;
    reject_sensitive_tree(&project)?;
    if !executor_auth_ready(provider)? {
        return Err(format!(
            "{} executor auth is missing or has unsafe permissions.",
            if provider == "codex" {
                "Codex"
            } else {
                "Codex Security"
            }
        ));
    }
    ensure_dev_image().await?;
    ensure_codex_network().await?;
    let proxy_name = format!("ale-swarm-proxy-{}", Uuid::new_v4().simple());
    start_openai_proxy(&proxy_name).await?;

    let result =
        run_codex_container_with_proxy(project_id, provider, prompt, security_task, &project).await;
    stop_openai_proxy(&proxy_name).await;
    result
}

async fn run_codex_container_with_proxy(
    project_id: &str,
    provider: &str,
    prompt: &str,
    security_task: Option<&str>,
    project: &Path,
) -> Result<(i32, String), String> {
    let auth_dir = executor_auth_dir(provider)?;
    let (project_cache, elan_cache) = task_cache_paths(project_id)?;
    let security_output_dir = if provider == "security" {
        let task_id = security_task.ok_or("A security task identifier is required.")?;
        let output_dir = ensure_state_child("security-results")?.join(task_id);
        std::fs::create_dir(&output_dir)
            .map_err(|_| "Could not create Codex Security output directory.".to_string())?;
        Some(output_dir)
    } else if provider == "codex" {
        None
    } else {
        return Err("Executor provider is not permitted.".into());
    };
    use std::os::unix::fs::MetadataExt;
    let owner =
        std::fs::metadata(project).map_err(|_| "Project directory was not found.".to_string())?;
    let user = format!("{}:{}", owner.uid(), owner.gid());
    let project_mount = project_mount_option(project, provider)?;
    let mut args: Vec<String> = [
        "run",
        "--rm",
        "--read-only",
        "--network",
        CODEX_NETWORK,
        "--user",
        &user,
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "256",
        "--memory",
        "4g",
        "--cpus",
        "2",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,size=1g",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    args.extend([
        "--mount".into(),
        project_mount,
        "--workdir".into(),
        "/workspace".into(),
    ]);
    args.extend([
        "--mount".into(),
        format!("type=bind,src={},dst=/cache", project_cache.display()),
    ]);
    args.extend([
        "--mount".into(),
        format!("type=bind,src={},dst=/elan-cache", elan_cache.display()),
    ]);
    args.extend([
        "--mount".into(),
        format!(
            "type=bind,src={},dst=/codex-auth,readonly",
            auth_dir.display()
        ),
    ]);
    let proxy = format!("http://{OPENAI_PROXY_ALIAS}:{OPENAI_PROXY_PORT}");
    args.extend([
        "--env".into(),
        "PATH=/opt/node/bin:/usr/local/bin:/opt/cargo/bin:/opt/elan/bin:/usr/bin:/bin".into(),
        "--env".into(),
        "RUSTUP_HOME=/opt/rustup".into(),
        "--env".into(),
        "ELAN_HOME=/elan-cache".into(),
        "--env".into(),
        "CARGO_HOME=/cache/cargo-home".into(),
        "--env".into(),
        "CODEX_HOME=/tmp/codex-home".into(),
        "--env".into(),
        "ALE_CODEX_AUTH_SOURCE=/codex-auth".into(),
        "--env".into(),
        "HOME=/tmp/codex-home".into(),
        "--env".into(),
        format!("HTTPS_PROXY={proxy}"),
        "--env".into(),
        format!("https_proxy={proxy}"),
        "--env".into(),
        format!("HTTP_PROXY={proxy}"),
        "--env".into(),
        format!("http_proxy={proxy}"),
        "--env".into(),
        "NO_PROXY=localhost,127.0.0.1".into(),
    ]);
    if let Some(output_dir) = &security_output_dir {
        args.extend([
            "--mount".into(),
            format!("type=bind,src={},dst=/scan-results", output_dir.display()),
        ]);
    }
    args.push(DEV_IMAGE.into());
    if provider == "codex" {
        args.extend([
            "codex".into(),
            "exec".into(),
            "--ephemeral".into(),
            "--dangerously-bypass-approvals-and-sandbox".into(),
            "--cd".into(),
            "/workspace".into(),
            "--json".into(),
            prompt.into(),
        ]);
    } else if provider == "security" {
        args.extend([
            "codex-security".into(),
            "scan".into(),
            "/workspace".into(),
            "--headless".into(),
            "--auth".into(),
            "chatgpt".into(),
            "--max-cost".into(),
            "5".into(),
            "--output-dir".into(),
            "/scan-results".into(),
        ]);
    } else {
        return Err("Executor provider is not permitted.".into());
    }

    let mut command = Command::new("/usr/bin/docker");
    command
        .args(args)
        .env_clear()
        .env("HOME", "/tmp")
        .stdin(Stdio::null());
    let (exit_code, mut log) = run_bounded_process(command).await?;
    if let Some(output_dir) = security_output_dir {
        log.push_str(&format!(
            "\nCodex Security results: {}\n",
            output_dir.display()
        ));
    }
    Ok((exit_code, log))
}

async fn ensure_codex_network() -> Result<(), String> {
    let inspect = Command::new("/usr/bin/docker")
        .args([
            "network",
            "inspect",
            "--format",
            "{{.Internal}}",
            CODEX_NETWORK,
        ])
        .env_clear()
        .env("HOME", "/tmp")
        .output()
        .await
        .map_err(|_| "Could not inspect executor network.".to_string())?;
    if inspect.status.success() {
        if String::from_utf8_lossy(&inspect.stdout).trim() == "true" {
            return Ok(());
        }
        return Err("Executor network exists but is not isolated.".into());
    }
    let create = Command::new("/usr/bin/docker")
        .args([
            "network",
            "create",
            "--driver",
            "bridge",
            "--internal",
            CODEX_NETWORK,
        ])
        .env_clear()
        .env("HOME", "/tmp")
        .output()
        .await
        .map_err(|_| "Could not create isolated executor network.".to_string())?;
    if !create.status.success() {
        return Err("Could not create isolated executor network.".into());
    }
    Ok(())
}

async fn start_openai_proxy(name: &str) -> Result<(), String> {
    let start = Command::new("/usr/bin/docker")
        .args([
            "run",
            "--detach",
            "--rm",
            "--name",
            name,
            "--network",
            "bridge",
            "--read-only",
            "--user",
            "65534:65534",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--pids-limit",
            "32",
            "--memory",
            "128m",
            "--tmpfs",
            "/tmp:rw,noexec,nosuid,size=16m",
            "--entrypoint",
            "/usr/bin/tinyproxy",
            DEV_IMAGE,
            "-d",
            "-c",
            "/etc/tinyproxy/tinyproxy.conf",
        ])
        .env_clear()
        .env("HOME", "/tmp")
        .output()
        .await
        .map_err(|_| "Could not start OpenAI allowlist proxy.".to_string())?;
    if !start.status.success() {
        return Err("Could not start OpenAI allowlist proxy.".into());
    }
    let connect = Command::new("/usr/bin/docker")
        .args([
            "network",
            "connect",
            "--alias",
            OPENAI_PROXY_ALIAS,
            CODEX_NETWORK,
            name,
        ])
        .env_clear()
        .env("HOME", "/tmp")
        .output()
        .await
        .map_err(|_| "Could not attach OpenAI proxy to executor network.".to_string())?;
    if !connect.status.success() {
        stop_openai_proxy(name).await;
        return Err("Could not attach OpenAI proxy to executor network.".into());
    }
    Ok(())
}

async fn stop_openai_proxy(name: &str) {
    let _ = Command::new("/usr/bin/docker")
        .args(["rm", "--force", name])
        .env_clear()
        .env("HOME", "/tmp")
        .output()
        .await;
}

async fn run_bounded_process(mut command: Command) -> Result<(i32, String), String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "Could not start the requested local development tool.".to_string())?;
    let mut stdout = child.stdout.take().ok_or("Could not read task output.")?;
    let mut stderr = child.stderr.take().ok_or("Could not read task output.")?;
    timeout(TASK_TIMEOUT, async {
        let (out, err) = tokio::join!(
            read_limited(&mut stdout, MAX_LOG_BYTES),
            read_limited(&mut stderr, MAX_LOG_BYTES)
        );
        let status = child
            .wait()
            .await
            .map_err(|_| "Task status is unavailable.")?;
        Ok::<_, String>((status.code().unwrap_or(1), combine_logs(out?, err?)))
    })
    .await
    .map_err(|_| "Development task exceeded the 30 minute limit.".to_string())?
}

async fn read_limited(
    reader: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut saved = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let count = reader
            .read(&mut chunk)
            .await
            .map_err(|_| "Could not read task output.".to_string())?;
        if count == 0 {
            break;
        }
        let remaining = limit.saturating_sub(saved.len());
        saved.extend_from_slice(&chunk[..count.min(remaining)]);
    }
    Ok(saved)
}

fn combine_logs(stdout: Vec<u8>, stderr: Vec<u8>) -> String {
    let mut log = String::new();
    if !stdout.is_empty() {
        log.push_str(&String::from_utf8_lossy(&stdout));
    }
    if !stderr.is_empty() {
        if !log.is_empty() {
            log.push('\n');
        }
        log.push_str("[stderr]\n");
        log.push_str(&String::from_utf8_lossy(&stderr));
    }
    log.truncate(MAX_LOG_BYTES);
    log
}

fn einstein_root() -> Result<PathBuf, String> {
    let base = Path::new(EINSTEIN_ROOT);
    let metadata = std::fs::symlink_metadata(base)
        .map_err(|_| "Einstein directory is unavailable.".to_string())?;
    let canonical_base = std::fs::canonicalize(base)
        .map_err(|_| "Einstein directory is unavailable.".to_string())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() || canonical_base != base {
        return Err("Einstein root must be a real directory, not a symlink.".into());
    }
    Ok(base.to_path_buf())
}

fn einstein_root_checked() -> Result<Option<PathBuf>, String> {
    match einstein_root() {
        Ok(root) => Ok(Some(root)),
        Err(_) if !Path::new(EINSTEIN_ROOT).exists() => Ok(None),
        Err(error) => Err(error),
    }
}

fn project_dir(project_id: &str) -> Result<PathBuf, String> {
    let root = einstein_root()?;
    if project_id == "." {
        return Ok(root);
    }
    let relative = safe_relative(project_id)?;
    let project = checked_path(&root, &relative, false)?;
    let metadata = std::fs::symlink_metadata(&project)
        .map_err(|_| "Project directory was not found.".to_string())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("Project directory is unsafe.".into());
    }
    Ok(project)
}

fn checked_path(project: &Path, relative: &Path, allow_missing: bool) -> Result<PathBuf, String> {
    let mut current = project.to_path_buf();
    let components: Vec<_> = relative.components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err("Project path must be relative and cannot traverse directories.".into());
        };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err("Symbolic links are not allowed in ALE workspaces.".into())
            }
            Ok(metadata) if index + 1 < components.len() && !metadata.is_dir() => {
                return Err("A project path component is not a directory.".into())
            }
            Ok(_) => {}
            Err(error) if allow_missing && error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err("Project path was not found.".into())
            }
            Err(_) => return Err("Could not inspect project path.".into()),
        }
    }
    if !current.starts_with(project) {
        return Err("Project path is outside the workspace.".into());
    }
    Ok(current)
}

fn safe_relative(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if value.is_empty()
        || value.len() > 1024
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || path
            .components()
            .any(|component| component.as_os_str() == ".ale-swarm")
    {
        return Err("Project path must be a non-empty relative path without traversal.".into());
    }
    Ok(path.to_path_buf())
}

fn valid_project_id(value: &str) -> bool {
    value == "." || safe_relative(value).is_ok()
}

fn project_id(name: &str) -> String {
    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug
        .split('-')
        .filter(|part| !part.is_empty())
        .take(5)
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() { "project" } else { &slug };
    format!("{}-{}", slug, &Uuid::new_v4().simple().to_string()[..8])
}

fn template_files(name: &str, template: &str, project_id: &str) -> Vec<(&'static str, String)> {
    let mut files = vec![
        ("docs/README.md", format!("# {}\n\nDocumentazione dell'esperimento.\n", name)),
        ("results/README.md", "Risultati e output dell'esperimento.\n".into()),
        ("tests/README.md", "Test automatici dell'esperimento.\n".into()),
        (".gitignore", ".venv/\n__pycache__/\n.pytest_cache/\ntarget/\n.lake/\nresults/*\n!results/README.md\n".into()),
    ];
    files.extend(crate::agent_workspace::project_guidance_files(project_id));
    match template {
        "cargo" => files.extend([
            ("Cargo.toml", format!("[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", package_name(name))),
            ("src/main.rs", "fn main() {\n    println!(\"Hello from ALE Swarm\");\n}\n".into()),
            ("tests/integration.rs", "#[test]\nfn experiment_smoke_test() {\n    assert_eq!(2 + 2, 4);\n}\n".into()),
        ]),
        "lean" => files.extend([
            ("lean-toolchain", "leanprover/lean4:stable\n".into()),
            ("lakefile.toml", format!("name = \"{}\"\nversion = \"0.1.0\"\ndefaultTargets = [\"{}\"]\n\n[[lean_exe]]\nname = \"{}\"\nroot = \"Main\"\n", package_name(name), lean_name(name), lean_name(name))),
            ("Main.lean", "def main : IO Unit := do\n  IO.println \"Hello from ALE Swarm\"\n".into()),
            ("tests/MainTest.lean", "example : 2 + 2 = 4 := by decide\n".into()),
        ]),
        "python" => files.extend([
            ("main.py", "def main():\n    print(\"Hello from ALE Swarm\")\n\nif __name__ == \"__main__\":\n    main()\n".into()),
            ("requirements.txt", "pytest\n".into()),
            ("tests/test_main.py", "from main import main\n\n\ndef test_main_runs(capsys):\n    main()\n    assert capsys.readouterr().out.strip() == \"Hello from ALE Swarm\"\n".into()),
        ]),
        _ => files.push(("src/.gitkeep", String::new())),
    }
    files
}

fn package_name(name: &str) -> String {
    let output: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let output: String = output.trim_matches('-').chars().take(64).collect();
    if output.is_empty() {
        "experiment".into()
    } else {
        output
    }
}

fn lean_name(name: &str) -> String {
    let output: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if output.is_empty() {
        "Project".into()
    } else {
        output
    }
}

async fn save_backup(
    db: &Database,
    project_id: &str,
    relative: &str,
    path: &Path,
) -> Result<String, String> {
    let content = match std::fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() as usize <= MAX_FILE_BYTES =>
        {
            Some(
                std::fs::read(path)
                    .map_err(|_| "Could not snapshot the current file.".to_string())?,
            )
        }
        Ok(_) => return Err("Only regular files up to 1 MiB can be changed.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("Could not snapshot the current file.".into()),
    };
    let id = format!("backup-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO ale_dev_backups (id,project_id,path,existed,content,created_at) VALUES (?,?,?,?,?,?)")
        .bind(&id).bind(project_id).bind(relative).bind(i64::from(content.is_some())).bind(content).bind(Utc::now().to_rfc3339())
        .execute(db.pool()).await.map_err(|_| "Could not persist the file backup.".to_string())?;
    Ok(id)
}

fn atomic_write(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.is_dir() {
            return Err("Parent directory does not exist.".into());
        }
    }
    let temporary = path.with_file_name(format!(".ale-swarm-tmp-{}", Uuid::new_v4()));
    std::fs::write(&temporary, content).map_err(|_| "Could not write project file.".to_string())?;
    std::fs::rename(&temporary, path).map_err(|_| {
        let _ = std::fs::remove_file(&temporary);
        "Could not replace project file.".to_string()
    })
}

fn collect_files(root: &Path, directory: &Path, output: &mut Vec<String>) -> Result<(), String> {
    if output.len() >= MAX_SCANNED_FILES {
        return Ok(());
    }
    for entry in
        std::fs::read_dir(directory).map_err(|_| "Could not list project files.".to_string())?
    {
        if output.len() >= MAX_SCANNED_FILES {
            break;
        }
        let entry = entry.map_err(|_| "Could not inspect a project file.".to_string())?;
        let file_type = entry
            .file_type()
            .map_err(|_| "Could not inspect a project file.".to_string())?;
        if file_type.is_symlink() || entry.file_name() == ".ale-swarm" {
            continue;
        }
        if file_type.is_dir() {
            collect_files(root, &entry.path(), output)?;
        } else if file_type.is_file() {
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|_| "Project path escaped its workspace.".to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if !is_sensitive_path(Path::new(&relative)) {
                output.push(relative);
            }
        }
    }
    Ok(())
}

fn is_sensitive_path(path: &Path) -> bool {
    let lower: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    if lower.iter().any(|part| {
        matches!(
            part.as_str(),
            ".ssh" | ".aws" | ".gnupg" | ".azure" | ".codex"
        )
    }) || lower
        .windows(2)
        .any(|parts| parts[0] == ".git" && parts[1] == "config")
    {
        return true;
    }
    let name = lower.last().map(String::as_str).unwrap_or_default();
    let example_env = [".env.example", ".env.sample", ".env.template"].contains(&name);
    (!example_env && name.starts_with(".env"))
        || [".pem", ".key", ".p12", ".pfx", ".keystore"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        || ["secret", "credential", "password", "api_key", "apikey"]
            .iter()
            .any(|needle| name.contains(needle))
        || name == "token"
        || name.starts_with("token.")
        || name.starts_with("token_")
        || name.contains("api_token")
        || name.contains("access_token")
        || name.contains("refresh_token")
        || matches!(
            name,
            ".netrc" | ".npmrc" | ".pypirc" | "id_rsa" | "id_ed25519" | "auth.json"
        )
}

fn reject_sensitive_tree(root: &Path) -> Result<(), String> {
    fn scan(root: &Path, directory: &Path) -> Result<(), String> {
        for entry in std::fs::read_dir(directory)
            .map_err(|_| "Could not inspect project security boundaries.".to_string())?
        {
            let entry =
                entry.map_err(|_| "Could not inspect project security boundaries.".to_string())?;
            let file_type = entry
                .file_type()
                .map_err(|_| "Could not inspect project security boundaries.".to_string())?;
            if file_type.is_symlink() {
                return Err(
                    "Task blocked: symbolic links are not allowed in an executable project.".into(),
                );
            }
            if file_type.is_dir() {
                if entry.file_name() == ".git" {
                    let config = entry.path().join("config");
                    if config.exists() && git_config_has_embedded_auth(&config)? {
                        return Err("Task blocked: remove embedded credentials from .git/config before execution.".into());
                    }
                    continue;
                }
                if SNAPSHOT_EXCLUDED_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                    continue;
                }
                scan(root, &entry.path())?;
            } else if file_type.is_file() {
                let path = entry.path();
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| "Project path escaped its root.".to_string())?;
                if is_sensitive_path(relative) {
                    return Err("Task blocked: move credential-like files outside this project before execution.".into());
                }
            }
        }
        Ok(())
    }
    scan(root, root)
}

fn git_config_has_embedded_auth(path: &Path) -> Result<bool, String> {
    let contents = std::fs::read_to_string(path)
        .map_err(|_| "Could not inspect Git remote authentication safely.".to_string())?;
    for line in contents.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().trim_matches('"');
        if key.ends_with("extraheader") || key.ends_with("password") || key.ends_with("token") {
            return Ok(true);
        }
        if let Some((_, authority_path)) = value.split_once("://") {
            let authority = authority_path.split('/').next().unwrap_or_default();
            if authority.contains('@') {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn ensure_state_root() -> Result<PathBuf, String> {
    let root = einstein_root()?;
    let state = root.join(".ale-swarm");
    match std::fs::symlink_metadata(&state) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("ALE state directory is unsafe.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&state)
                .map_err(|_| "Could not initialize ALE state.".to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| "Could not secure ALE state permissions.".to_string())?;
            }
        }
        Err(_) => return Err("Could not inspect ALE state directory.".into()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Could not secure ALE state permissions.".to_string())?;
    }
    Ok(state)
}

fn ensure_state_child(name: &str) -> Result<PathBuf, String> {
    if !matches!(name, "snapshots" | "security-results" | "cache" | "auth") {
        return Err("ALE state child is not permitted.".into());
    }
    let child = ensure_state_root()?.join(name);
    match std::fs::symlink_metadata(&child) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("ALE state path is unsafe.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&child)
                .map_err(|_| "Could not create ALE state directory.".to_string())?;
        }
        Err(_) => return Err("Could not inspect ALE state path.".into()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Could not secure ALE state directory.".to_string())?;
    }
    Ok(child)
}

fn executor_auth_dir(provider: &str) -> Result<PathBuf, String> {
    if !matches!(provider, "codex" | "security") {
        return Err("Executor authentication profile is not permitted.".into());
    }
    let path = ensure_state_child("auth")?.join(provider);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("Executor authentication directory is unsafe.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&path)
                .map_err(|_| "Could not create executor authentication directory.".to_string())?;
        }
        Err(_) => return Err("Could not inspect executor authentication directory.".into()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Could not secure executor authentication directory.".to_string())?;
    }
    Ok(path)
}

fn executor_auth_ready(provider: &str) -> Result<bool, String> {
    let auth_dir = executor_auth_dir(provider)?;
    let auth_file = executor_auth_file_path(&auth_dir, provider)?;
    Ok(auth_file_is_private(&auth_file))
}

fn executor_auth_file_path(auth_dir: &Path, provider: &str) -> Result<PathBuf, String> {
    match provider {
        "codex" => Ok(auth_dir.join("auth.json")),
        "security" => Ok(auth_dir.join("state/plugins/codex-security/codex-home/auth.json")),
        _ => Err("Executor authentication profile is not permitted.".into()),
    }
}

fn auth_file_is_private(auth_file: &Path) -> bool {
    let metadata = match std::fs::symlink_metadata(auth_file) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 1024 * 1024 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return false;
        }
    }
    true
}

fn project_mount_option(project: &Path, provider: &str) -> Result<String, String> {
    let mount = format!("type=bind,src={},dst=/workspace", project.display());
    match provider {
        "codex" => Ok(mount),
        "security" => Ok(format!("{mount},readonly")),
        _ => Err("Executor provider is not permitted.".into()),
    }
}

async fn create_project_snapshot(
    db: &Database,
    project_id: &str,
    project: &Path,
) -> Result<(String, usize, usize), String> {
    let state = ensure_state_child("snapshots")?;
    create_project_snapshot_at(db, project_id, project, &state).await
}

async fn create_project_snapshot_at(
    db: &Database,
    project_id: &str,
    project: &Path,
    state: &Path,
) -> Result<(String, usize, usize), String> {
    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    collect_project_files(project, project, &mut files, &mut total_bytes)?;
    if files.len() > MAX_SNAPSHOT_FILES || total_bytes > MAX_SNAPSHOT_BYTES {
        return Err("Project exceeds the 20,000-file or 128 MiB source snapshot limit.".into());
    }
    std::fs::create_dir_all(state).map_err(|_| "Could not create snapshot storage.".to_string())?;
    let snapshot_id = format!("snapshot-{}", Uuid::new_v4());
    let destination = state.join(&snapshot_id);
    std::fs::create_dir(&destination)
        .map_err(|_| "Could not create project snapshot.".to_string())?;
    for relative in &files {
        let source = checked_path(project, &safe_relative(relative)?, false)?;
        let target = destination.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| "Could not create snapshot directory.".to_string())?;
        }
        if std::fs::copy(source, target).is_err() {
            let _ = std::fs::remove_dir_all(&destination);
            return Err("Could not copy project source into its snapshot.".into());
        }
    }
    let now = Utc::now().to_rfc3339();
    if sqlx::query("INSERT INTO ale_dev_snapshots (id,project_id,snapshot_path,file_count,total_bytes,created_at) VALUES (?,?,?,?,?,?)")
        .bind(&snapshot_id).bind(project_id).bind(destination.to_string_lossy().as_ref()).bind(files.len() as i64).bind(total_bytes as i64).bind(now)
        .execute(db.pool()).await
        .is_err()
    {
        let _ = std::fs::remove_dir_all(&destination);
        return Err("Could not persist project snapshot metadata.".into());
    }
    Ok((snapshot_id, files.len(), total_bytes))
}

fn collect_project_files(
    root: &Path,
    directory: &Path,
    output: &mut Vec<String>,
    total_bytes: &mut usize,
) -> Result<(), String> {
    if output.len() > MAX_SNAPSHOT_FILES || *total_bytes > MAX_SNAPSHOT_BYTES {
        return Err("Project exceeds the source snapshot limits.".into());
    }
    for entry in std::fs::read_dir(directory)
        .map_err(|_| "Could not scan project for snapshot.".to_string())?
    {
        let entry = entry.map_err(|_| "Could not scan project for snapshot.".to_string())?;
        let file_type = entry
            .file_type()
            .map_err(|_| "Could not inspect project snapshot entry.".to_string())?;
        if file_type.is_symlink() {
            return Err(
                "Source snapshot blocked: remove symbolic links from this project first.".into(),
            );
        }
        let name = entry.file_name();
        if file_type.is_dir() {
            if SNAPSHOT_EXCLUDED_DIRS.contains(&name.to_string_lossy().as_ref()) {
                continue;
            }
            collect_project_files(root, &entry.path(), output, total_bytes)?;
        } else if file_type.is_file() {
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|_| "Project path escaped its root.".to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if is_sensitive_path(Path::new(&relative)) {
                continue;
            }
            let size = entry
                .metadata()
                .map_err(|_| "Could not inspect project file size.".to_string())?
                .len() as usize;
            *total_bytes = total_bytes
                .checked_add(size)
                .ok_or("Snapshot size overflow.")?;
            if *total_bytes > MAX_SNAPSHOT_BYTES {
                return Err("Project exceeds the 128 MiB source snapshot limit.".into());
            }
            output.push(relative);
            if output.len() > MAX_SNAPSHOT_FILES {
                return Err("Project exceeds the 20,000-file source snapshot limit.".into());
            }
        }
    }
    Ok(())
}

fn copy_snapshot_contents(source: &Path, project: &Path) -> Result<(), String> {
    copy_snapshot_tree(source, source, project)
}

fn restore_project_snapshot(project: &Path, source: &Path) -> Result<usize, String> {
    let mut current = Vec::new();
    let mut total_bytes = 0;
    collect_project_files(project, project, &mut current, &mut total_bytes)?;
    for relative in &current {
        let existing = checked_path(project, &safe_relative(relative)?, false)?;
        let backup = source.join(relative);
        match std::fs::symlink_metadata(&backup) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::remove_file(existing)
                    .map_err(|_| "Could not remove a file during rollback.".to_string())?;
            }
            _ => return Err("Project snapshot contains an unsafe entry.".into()),
        }
    }
    copy_snapshot_contents(source, project)?;
    prune_empty_dirs(project, project)?;
    Ok(current.len())
}

fn copy_snapshot_tree(snapshot_root: &Path, source: &Path, project: &Path) -> Result<(), String> {
    for entry in
        std::fs::read_dir(source).map_err(|_| "Could not read project snapshot.".to_string())?
    {
        let entry = entry.map_err(|_| "Could not read project snapshot.".to_string())?;
        let file_type = entry
            .file_type()
            .map_err(|_| "Could not inspect project snapshot.".to_string())?;
        if file_type.is_symlink() {
            return Err("Snapshot contains a symbolic link.".into());
        }
        let source_path = entry.path();
        let relative = source_path
            .strip_prefix(snapshot_root)
            .map_err(|_| "Snapshot path escaped its root.".to_string())?;
        let relative = safe_relative(&relative.to_string_lossy())?;
        let target = checked_path(project, &relative, true)?;
        if file_type.is_dir() {
            match std::fs::symlink_metadata(&target) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                Ok(_) => return Err("Snapshot target is not a safe directory.".into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::create_dir(&target)
                        .map_err(|_| "Could not restore project directory.".to_string())?;
                }
                Err(_) => return Err("Could not inspect snapshot target directory.".into()),
            }
            copy_snapshot_tree(snapshot_root, &source_path, project)?;
        } else if file_type.is_file() {
            atomic_write(
                &target,
                &std::fs::read(source_path)
                    .map_err(|_| "Could not read project snapshot file.".to_string())?,
            )?;
        }
    }
    Ok(())
}

fn prune_empty_dirs(root: &Path, directory: &Path) -> Result<bool, String> {
    for entry in std::fs::read_dir(directory)
        .map_err(|_| "Could not inspect project folders.".to_string())?
    {
        let entry = entry.map_err(|_| "Could not inspect project folders.".to_string())?;
        if entry
            .file_type()
            .map_err(|_| "Could not inspect project folders.".to_string())?
            .is_dir()
            && !SNAPSHOT_EXCLUDED_DIRS.contains(&entry.file_name().to_string_lossy().as_ref())
        {
            prune_empty_dirs(root, &entry.path())?;
        }
    }
    if directory != root
        && std::fs::read_dir(directory)
            .map_err(|_| "Could not inspect project folders.".to_string())?
            .next()
            .is_none()
    {
        std::fs::remove_dir(directory)
            .map_err(|_| "Could not remove empty project folder.".to_string())?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilot_uses_explicit_model_selection() {
        assert_eq!(COPILOT_MODEL_ARGS, ["--model", "gpt-5.3-codex"]);
    }

    #[test]
    fn project_paths_reject_absolute_traversal_and_symlinks() {
        assert!(safe_relative("src/main.rs").is_ok());
        assert!(safe_relative("../secret").is_err());
        assert!(safe_relative("/etc/passwd").is_err());
        assert!(safe_relative("src/../main.rs").is_err());
        assert!(safe_relative(".ale-swarm/snapshots").is_err());
        assert!(valid_project_id("."));
        assert!(valid_project_id("einstein-gravity-lab"));
        assert!(valid_project_id("einstein-gravity-lab/src"));
        assert!(!valid_project_id("../../home/ale"));
    }

    #[test]
    fn checked_paths_reject_symlinks() {
        use std::os::unix::fs::symlink;
        let temporary =
            std::env::temp_dir().join(format!("ale-swarm-path-test-{}", Uuid::new_v4()));
        let project = temporary.join("project");
        let outside = temporary.join("outside");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "not exposed").unwrap();
        symlink(&outside, project.join("linked")).unwrap();
        assert!(checked_path(&project, Path::new("linked/secret.txt"), false).is_err());
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[test]
    fn credential_like_files_are_hidden_but_examples_remain_visible() {
        assert!(is_sensitive_path(Path::new(".env")));
        assert!(is_sensitive_path(Path::new("config/api_token.json")));
        assert!(is_sensitive_path(Path::new("keys/service.pem")));
        assert!(!is_sensitive_path(Path::new(".env.example")));
        assert!(!is_sensitive_path(Path::new(
            "models/tokenizer_config.json"
        )));
        assert!(!is_sensitive_path(Path::new("src/main.rs")));
    }

    #[test]
    fn git_preflight_allows_public_remotes_and_rejects_embedded_credentials() {
        let temporary = std::env::temp_dir().join(format!("ale-swarm-git-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temporary).unwrap();
        let config = temporary.join("config");
        std::fs::write(
            &config,
            "[remote \"origin\"]\nurl = https://github.com/acme/project.git\n",
        )
        .unwrap();
        assert!(!git_config_has_embedded_auth(&config).unwrap());
        std::fs::write(
            &config,
            "[remote \"origin\"]\nurl = https://user:token@github.com/acme/project.git\n",
        )
        .unwrap();
        assert!(git_config_has_embedded_auth(&config).unwrap());
        std::fs::write(
            &config,
            "[http]\nextraHeader = Authorization: Bearer token\n",
        )
        .unwrap();
        assert!(git_config_has_embedded_auth(&config).unwrap());
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[cfg(unix)]
    #[test]
    fn executor_auth_requires_private_regular_file() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temporary =
            std::env::temp_dir().join(format!("ale-swarm-auth-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&temporary).unwrap();
        let auth = temporary.join("auth.json");
        std::fs::write(&auth, b"{}\n").unwrap();
        std::fs::set_permissions(&auth, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(auth_file_is_private(&auth));
        std::fs::set_permissions(&auth, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!auth_file_is_private(&auth));
        std::fs::remove_file(&auth).unwrap();
        symlink("/etc/passwd", &auth).unwrap();
        assert!(!auth_file_is_private(&auth));
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[test]
    fn security_executor_auth_uses_nested_codex_home_path() {
        let auth_dir = Path::new("/dedicated/security");
        assert_eq!(
            executor_auth_file_path(auth_dir, "codex").unwrap(),
            auth_dir.join("auth.json")
        );
        assert_eq!(
            executor_auth_file_path(auth_dir, "security").unwrap(),
            auth_dir.join("state/plugins/codex-security/codex-home/auth.json")
        );
        assert!(executor_auth_file_path(auth_dir, "host").is_err());
    }

    #[test]
    fn security_executor_mounts_source_read_only() {
        let project = Path::new("/home/ale/einstein/repository");
        assert_eq!(
            project_mount_option(project, "codex").unwrap(),
            "type=bind,src=/home/ale/einstein/repository,dst=/workspace"
        );
        assert_eq!(
            project_mount_option(project, "security").unwrap(),
            "type=bind,src=/home/ale/einstein/repository,dst=/workspace,readonly"
        );
        assert!(project_mount_option(project, "other").is_err());
    }

    #[test]
    fn task_kinds_are_a_closed_allowlist() {
        assert!(TASK_KINDS.contains(&"lake_build"));
        assert!(TASK_KINDS.contains(&"lake_run"));
        assert!(TASK_KINDS.contains(&"mathlib_cache"));
        assert!(TASK_KINDS.contains(&"python_env"));
        assert!(TASK_KINDS.contains(&"python_install"));
        assert!(TASK_KINDS.contains(&"codex"));
        assert!(TASK_KINDS.contains(&"copilot"));
        assert!(!TASK_KINDS.contains(&"shell"));
        assert!(!TASK_KINDS.contains(&"cargo_run arbitrary"));
    }

    #[test]
    fn codex_proxy_is_deny_by_default_and_only_lists_openai_hosts() {
        let config = include_str!("../sandbox/tinyproxy.conf");
        let filter = include_str!("../sandbox/openai-filter");
        assert!(config.contains("ConnectPort 443"));
        assert!(config.contains("FilterDefaultDeny Yes"));
        assert!(config.contains("FilterURLs Off"));
        assert!(filter.lines().any(|host| host == "api.openai.com"));
        assert!(filter.lines().any(|host| host == "auth.openai.com"));
        assert!(filter.lines().all(|host| {
            [
                "api.openai.com",
                "auth.openai.com",
                "chatgpt.com",
                "chat.openai.com",
                "platform.openai.com",
                "cdn.openai.com",
            ]
            .contains(&host)
        }));
    }

    #[test]
    fn generated_projects_have_known_entrypoints() {
        let cargo = template_files("demo", "cargo", "demo-1234abcd");
        assert!(cargo.iter().any(|(path, _)| *path == "Cargo.toml"));
        assert!(cargo.iter().any(|(path, _)| *path == "src/main.rs"));
        let lean = template_files("demo", "lean", "demo-1234abcd");
        assert!(lean.iter().any(|(path, _)| *path == "lean-toolchain"));
        assert!(lean.iter().any(|(path, _)| *path == "Main.lean"));
        let python = template_files("demo", "python", "demo-1234abcd");
        assert!(python.iter().any(|(path, _)| *path == "main.py"));
        assert!(python.iter().any(|(path, _)| *path == "requirements.txt"));
        for template in ["empty", "cargo", "lean", "python"] {
            let files = template_files("demo", template, "demo-1234abcd");
            for expected in [
                "docs/README.md",
                "results/README.md",
                "tests/README.md",
                "AGENTE.md",
                "LEGGIMI.md",
            ] {
                assert!(files.iter().any(|(path, _)| *path == expected));
            }
            let readme = files
                .iter()
                .find(|(path, _)| *path == "LEGGIMI.md")
                .unwrap();
            assert!(readme.1.contains("demo-1234abcd"));
        }
    }

    #[tokio::test]
    async fn project_snapshot_restores_changes_and_removes_new_source_files() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let dev = AleDev::new(db.clone());
        dev.ensure_schema().await.unwrap();
        let temporary =
            std::env::temp_dir().join(format!("ale-swarm-snapshot-test-{}", Uuid::new_v4()));
        let project = temporary.join("project");
        let snapshots = temporary.join("snapshots");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("src/main.rs"), "before\n").unwrap();
        let (snapshot_id, files, _) = create_project_snapshot_at(&db, "test", &project, &snapshots)
            .await
            .unwrap();
        assert_eq!(files, 1);
        let snapshot: String =
            sqlx::query_scalar("SELECT snapshot_path FROM ale_dev_snapshots WHERE id=?")
                .bind(snapshot_id)
                .fetch_one(db.pool())
                .await
                .unwrap();
        std::fs::write(project.join("src/main.rs"), "after\n").unwrap();
        std::fs::write(project.join("src/added.rs"), "new\n").unwrap();
        restore_project_snapshot(&project, Path::new(&snapshot)).unwrap();
        assert_eq!(
            std::fs::read_to_string(project.join("src/main.rs")).unwrap(),
            "before\n"
        );
        assert!(!project.join("src/added.rs").exists());
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[tokio::test]
    async fn local_development_actions_are_audited_without_payloads() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let dev = AleDev::new(db.clone());
        dev.ensure_schema().await.unwrap();
        dev.audit(
            "ALE_DEV_FILE_WRITTEN",
            "experiment",
            json!({
                "path": "src/main.rs",
                "sha256": hex::encode(Sha256::digest(b"private-content"))
            }),
        )
        .await
        .unwrap();
        let details: String = sqlx::query_scalar(
            "SELECT details FROM audit_log WHERE event_type='ALE_DEV_FILE_WRITTEN'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert!(details.contains("src/main.rs"));
        assert!(!details.contains("private-content"));
    }

    #[tokio::test]
    async fn auth_status_exposes_only_dedicated_profile_state() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let status = AleDev::new(db).auth_status().await.unwrap();
        assert!(status["codex"]["authenticated"].is_boolean());
        assert!(status["codex_security"]["authenticated"].is_boolean());
        assert!(status["codex"]["auth_dir"]
            .as_str()
            .unwrap()
            .ends_with("/auth/codex"));
        assert!(status["codex_security"]["auth_dir"]
            .as_str()
            .unwrap()
            .ends_with("/auth/security"));
        assert!(!status.to_string().contains("auth.json"));
    }
}
