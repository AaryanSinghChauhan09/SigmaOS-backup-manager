//! SigmaOS backup-manager — backup job and restore point management.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

/// Errors that can occur in backup operations.
#[derive(Debug, Error)]
pub enum BackupError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Job not found: {0}")]
    JobNotFound(String),
    #[error("Snapshot not found: {0}")]
    SnapshotNotFound(String),
    #[error("Invalid job: {0}")]
    InvalidJob(String),
    #[error("Backup already in progress")]
    BackupInProgress,
}

/// Backup type.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum BackupType {
    /// Full backup of all sources.
    Full,
    /// Incremental backup since last snapshot.
    Incremental,
    /// Differential backup since last full backup.
    Differential,
}

/// Schedule frequency for a backup job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Schedule {
    /// Run manually only.
    Manual,
    /// Run daily at a given hour (0-23).
    Daily(u8),
    /// Run weekly on a given weekday (0=Sunday).
    Weekly(u8),
    /// Run every N hours.
    IntervalHours(u32),
}

/// A backup job definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupJob {
    /// Unique job name.
    pub name: String,
    /// Paths to back up.
    pub sources: Vec<String>,
    /// Destination directory or URI.
    pub destination: String,
    /// Backup type.
    pub backup_type: BackupType,
    /// Schedule.
    pub schedule: Schedule,
    /// Number of snapshots to retain (0 = unlimited).
    pub retention: u32,
    /// Whether the job is enabled.
    pub enabled: bool,
    /// Whether to verify snapshots after creation.
    pub verify: bool,
    /// When the job was created.
    pub created_at: DateTime<Utc>,
}

impl BackupJob {
    /// Creates a new backup job.
    pub fn new(
        name: String,
        sources: Vec<String>,
        destination: String,
    ) -> Result<Self, BackupError> {
        if name.is_empty() {
            return Err(BackupError::InvalidJob("name required".into()));
        }
        if sources.is_empty() {
            return Err(BackupError::InvalidJob(
                "at least one source required".into(),
            ));
        }
        if destination.is_empty() {
            return Err(BackupError::InvalidJob("destination required".into()));
        }
        Ok(Self {
            name,
            sources,
            destination,
            backup_type: BackupType::Incremental,
            schedule: Schedule::Manual,
            retention: 7,
            enabled: true,
            verify: true,
            created_at: Utc::now(),
        })
    }
}

/// A recorded backup snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSnapshot {
    /// Unique snapshot ID.
    pub id: String,
    /// Job that created it.
    pub job: String,
    /// Backup type used.
    pub backup_type: BackupType,
    /// When the snapshot was taken.
    pub taken_at: DateTime<Utc>,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Number of files included.
    pub file_count: u64,
    /// Whether verification passed.
    pub verified: bool,
    /// Whether the snapshot is restorable.
    pub restorable: bool,
    /// Optional notes.
    pub notes: Option<String>,
}

/// Backup manager state.
pub struct BackupManager {
    /// Jobs keyed by name.
    pub jobs: HashMap<String, BackupJob>,
    /// Snapshots keyed by ID.
    pub snapshots: HashMap<String, BackupSnapshot>,
    /// Whether a backup is currently running.
    pub running: bool,
    /// State file path.
    pub state_path: PathBuf,
}

impl BackupManager {
    /// Creates a new manager, loading state if present.
    pub fn new(state_path: PathBuf) -> Result<Self, BackupError> {
        let mut jobs = HashMap::new();
        let mut snapshots = HashMap::new();
        let mut running = false;

        if state_path.exists() {
            #[derive(Deserialize)]
            struct Persist {
                jobs: Vec<BackupJob>,
                snapshots: Vec<BackupSnapshot>,
                running: bool,
            }
            let content = fs::read_to_string(&state_path)?;
            if let Ok(p) = serde_json::from_str::<Persist>(&content) {
                for j in p.jobs {
                    jobs.insert(j.name.clone(), j);
                }
                for s in p.snapshots {
                    snapshots.insert(s.id.clone(), s);
                }
                running = p.running;
            }
        }

        Ok(Self {
            jobs,
            snapshots,
            running,
            state_path,
        })
    }

    /// Persists state to disk.
    pub fn save(&self) -> Result<(), BackupError> {
        #[derive(Serialize)]
        struct Persist<'a> {
            jobs: Vec<&'a BackupJob>,
            snapshots: Vec<&'a BackupSnapshot>,
            running: bool,
        }
        if let Some(parent) = self.state_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let p = Persist {
            jobs: self.jobs.values().collect(),
            snapshots: self.snapshots.values().collect(),
            running: self.running,
        };
        fs::write(&self.state_path, serde_json::to_string_pretty(&p)?)?;
        Ok(())
    }

    /// Adds a job.
    pub fn add_job(&mut self, job: BackupJob) -> Result<(), BackupError> {
        self.jobs.insert(job.name.clone(), job);
        Ok(())
    }

    /// Removes a job and its snapshots.
    pub fn remove_job(&mut self, name: &str) -> Result<bool, BackupError> {
        if self.jobs.remove(name).is_none() {
            return Ok(false);
        }
        self.snapshots.retain(|_, s| s.job != name);
        Ok(true)
    }

    /// Gets a job by name.
    pub fn get_job(&self, name: &str) -> Option<&BackupJob> {
        self.jobs.get(name)
    }

    /// Lists all jobs.
    pub fn list_jobs(&self) -> Vec<&BackupJob> {
        self.jobs.values().collect()
    }

    /// Lists enabled jobs.
    pub fn enabled_jobs(&self) -> Vec<&BackupJob> {
        self.jobs.values().filter(|j| j.enabled).collect()
    }

    /// Starts a backup run for a job (marks running, creates snapshot placeholder).
    pub fn start_backup(&mut self, job_name: &str) -> Result<String, BackupError> {
        if self.running {
            return Err(BackupError::BackupInProgress);
        }
        if !self.jobs.contains_key(job_name) {
            return Err(BackupError::JobNotFound(job_name.to_string()));
        }
        self.running = true;

        let job = self.jobs.get(job_name).unwrap();
        let id = format!(
            "snap-{}-{}",
            job_name,
            Utc::now()
                .timestamp_nanos_opt()
                .unwrap_or_else(|| Utc::now().timestamp())
        );
        let snapshot = BackupSnapshot {
            id: id.clone(),
            job: job_name.to_string(),
            backup_type: job.backup_type.clone(),
            taken_at: Utc::now(),
            size_bytes: 0,
            file_count: 0,
            verified: false,
            restorable: true,
            notes: None,
        };
        self.snapshots.insert(id.clone(), snapshot);
        self.running = false;
        Ok(id)
    }

    /// Completes a backup snapshot with stats.
    pub fn complete_backup(
        &mut self,
        snapshot_id: &str,
        size_bytes: u64,
        file_count: u64,
        verified: bool,
    ) -> Result<(), BackupError> {
        if let Some(s) = self.snapshots.get_mut(snapshot_id) {
            s.size_bytes = size_bytes;
            s.file_count = file_count;
            s.verified = verified;
            Ok(())
        } else {
            Err(BackupError::SnapshotNotFound(snapshot_id.to_string()))
        }
    }

    /// Lists snapshots, optionally filtered by job.
    pub fn list_snapshots(&self, job: Option<&str>) -> Vec<&BackupSnapshot> {
        self.snapshots
            .values()
            .filter(|s| job.is_none_or(|j| s.job == j))
            .collect()
    }

    /// Gets a snapshot by ID.
    pub fn get_snapshot(&self, id: &str) -> Option<&BackupSnapshot> {
        self.snapshots.get(id)
    }

    /// Deletes a snapshot.
    pub fn delete_snapshot(&mut self, id: &str) -> bool {
        self.snapshots.remove(id).is_some()
    }

    /// Enforces retention policy for a job: keeps newest N snapshots.
    pub fn enforce_retention(&mut self, job_name: &str) -> usize {
        let retention = self.jobs.get(job_name).map(|j| j.retention).unwrap_or(0);
        if retention == 0 {
            return 0;
        }
        let mut snaps: Vec<String> = self
            .snapshots
            .values()
            .filter(|s| s.job == job_name)
            .map(|s| s.id.clone())
            .collect();
        snaps.sort_by_key(|id| {
            self.snapshots
                .get(id)
                .map(|s| s.taken_at)
                .unwrap_or_else(|| DateTime::<Utc>::MIN_UTC)
        });
        let excess = snaps.len().saturating_sub(retention as usize);
        for id in snaps.iter().take(excess) {
            self.snapshots.remove(id);
        }
        excess
    }

    /// Total backup size across all snapshots.
    pub fn total_size_bytes(&self) -> u64 {
        self.snapshots.values().map(|s| s.size_bytes).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn job(name: &str) -> BackupJob {
        BackupJob::new(
            name.to_string(),
            vec!["/home".to_string(), "/etc".to_string()],
            "/backup".to_string(),
        )
        .unwrap()
    }

    #[test]
    fn test_job_creation() {
        let j = job("daily");
        assert_eq!(j.name, "daily");
        assert_eq!(j.sources.len(), 2);
        assert_eq!(j.backup_type, BackupType::Incremental);
        assert_eq!(j.retention, 7);
        assert!(j.verify);
    }

    #[test]
    fn test_job_validation() {
        assert!(BackupJob::new("".to_string(), vec!["/a".to_string()], "/b".to_string()).is_err());
        assert!(BackupJob::new("n".to_string(), vec![], "/b".to_string()).is_err());
        assert!(BackupJob::new("n".to_string(), vec!["/a".to_string()], "".to_string()).is_err());
    }

    #[test]
    fn test_add_list_jobs() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("a")).unwrap();
        mgr.add_job(job("b")).unwrap();
        assert_eq!(mgr.list_jobs().len(), 2);
        assert_eq!(mgr.enabled_jobs().len(), 2);
    }

    #[test]
    fn test_start_and_complete_backup() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("daily")).unwrap();

        let snap_id = mgr.start_backup("daily").unwrap();
        assert!(mgr.snapshots.contains_key(&snap_id));

        mgr.complete_backup(&snap_id, 1024, 50, true).unwrap();
        let snap = mgr.get_snapshot(&snap_id).unwrap();
        assert_eq!(snap.size_bytes, 1024);
        assert_eq!(snap.file_count, 50);
        assert!(snap.verified);
    }

    #[test]
    fn test_backup_in_progress() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("daily")).unwrap();
        mgr.running = true;
        assert!(matches!(
            mgr.start_backup("daily"),
            Err(BackupError::BackupInProgress)
        ));
    }

    #[test]
    fn test_backup_missing_job() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        assert!(matches!(
            mgr.start_backup("ghost"),
            Err(BackupError::JobNotFound(_))
        ));
    }

    #[test]
    fn test_remove_job_cascades_snapshots() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("daily")).unwrap();
        let snap_id = mgr.start_backup("daily").unwrap();

        assert!(mgr.remove_job("daily").unwrap());
        assert!(!mgr.snapshots.contains_key(&snap_id));
    }

    #[test]
    fn test_retention_enforcement() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        let mut j = job("daily");
        j.retention = 2;
        mgr.add_job(j).unwrap();

        // Create 4 snapshots
        for _ in 0..4 {
            let id = mgr.start_backup("daily").unwrap();
            mgr.complete_backup(&id, 100, 10, true).unwrap();
        }
        assert_eq!(mgr.list_snapshots(Some("daily")).len(), 4);

        let removed = mgr.enforce_retention("daily");
        assert_eq!(removed, 2);
        assert_eq!(mgr.list_snapshots(Some("daily")).len(), 2);
    }

    #[test]
    fn test_total_size() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("daily")).unwrap();
        let id1 = mgr.start_backup("daily").unwrap();
        mgr.complete_backup(&id1, 100, 1, true).unwrap();
        let id2 = mgr.start_backup("daily").unwrap();
        mgr.complete_backup(&id2, 200, 2, true).unwrap();

        assert_eq!(mgr.total_size_bytes(), 300);
    }

    #[test]
    fn test_persistence() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path.clone()).unwrap();
        mgr.add_job(job("daily")).unwrap();
        mgr.save().unwrap();

        let loaded = BackupManager::new(path).unwrap();
        assert_eq!(loaded.jobs.len(), 1);
    }

    #[test]
    fn test_delete_snapshot() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("backup.json");
        let mut mgr = BackupManager::new(path).unwrap();
        mgr.add_job(job("daily")).unwrap();
        let id = mgr.start_backup("daily").unwrap();
        assert!(mgr.delete_snapshot(&id));
        assert!(!mgr.delete_snapshot(&id));
    }

    #[test]
    fn test_schedule_types() {
        let j = BackupJob::new("s".to_string(), vec!["/a".to_string()], "/b".to_string()).unwrap();
        assert_eq!(j.schedule, Schedule::Manual);

        let mut j2 = j.clone();
        j2.schedule = Schedule::Daily(3);
        assert_eq!(j2.schedule, Schedule::Daily(3));

        let mut j3 = j.clone();
        j3.schedule = Schedule::Weekly(1);
        assert_eq!(j3.schedule, Schedule::Weekly(1));

        let mut j4 = j;
        j4.schedule = Schedule::IntervalHours(6);
        assert_eq!(j4.schedule, Schedule::IntervalHours(6));
    }
}
