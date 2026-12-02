use sigmaos_backup_manager::{BackupJob, BackupManager, BackupType, Schedule};
use std::path::PathBuf;
use std::process;

fn state_path() -> PathBuf {
    dirs::state_dir()
        .map(|p| p.join("sigmaos/backup-manager.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/backup-manager.json"))
}

fn parse_type(s: &str) -> BackupType {
    match s {
        "full" => BackupType::Full,
        "differential" => BackupType::Differential,
        _ => BackupType::Incremental,
    }
}

fn parse_schedule(s: &str) -> Schedule {
    if let Some(h) = s.strip_prefix("daily:") {
        return Schedule::Daily(h.parse().unwrap_or(2));
    }
    if let Some(d) = s.strip_prefix("weekly:") {
        return Schedule::Weekly(d.parse().unwrap_or(0));
    }
    if let Some(h) = s.strip_prefix("interval:") {
        return Schedule::IntervalHours(h.parse().unwrap_or(24));
    }
    Schedule::Manual
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: {} <command> [args]", args[0]);
        eprintln!("Commands:");
        eprintln!("  jobs                     List backup jobs");
        eprintln!("  add <name> <dest> <src...>  Add job");
        eprintln!("  remove <name>            Remove job");
        eprintln!("  set-type <name> <full|incremental|differential>");
        eprintln!("  set-schedule <name> <manual|daily:H|weekly:D|interval:H>");
        eprintln!("  set-retention <name> <n>  Set retention count");
        eprintln!("  run <name>               Start backup");
        eprintln!("  complete <snap> <size> <files> <verified>  Complete backup");
        eprintln!("  snapshots [job]          List snapshots");
        eprintln!("  delete-snapshot <id>     Delete snapshot");
        eprintln!("  enforce-retention <job>  Apply retention policy");
        eprintln!("  stats                    Show statistics");
        eprintln!("  path                     Show state path");
        process::exit(1);
    }

    let mut mgr = BackupManager::new(state_path())?;

    match args[1].as_str() {
        "jobs" => {
            for j in mgr.list_jobs() {
                println!(
                    "{} type={:?} dest={} sources={} enabled={} retention={}",
                    j.name,
                    j.backup_type,
                    j.destination,
                    j.sources.len(),
                    j.enabled,
                    j.retention
                );
            }
        }
        "add" => {
            if args.len() < 5 {
                eprintln!("Usage: {} add <name> <dest> <src...>", args[0]);
                process::exit(1);
            }
            let mut job = BackupJob::new(args[2].clone(), args[4..].to_vec(), args[3].clone())?;
            if let Some(t) = args
                .iter()
                .find_map(|a| a.strip_prefix("--type=").map(parse_type))
            {
                job.backup_type = t;
            }
            mgr.add_job(job)?;
            mgr.save()?;
            println!("Job added");
        }
        "remove" => {
            if args.len() < 3 {
                eprintln!("Usage: {} remove <name>", args[0]);
                process::exit(1);
            }
            if mgr.remove_job(&args[2])? {
                mgr.save()?;
                println!("Job removed");
            } else {
                eprintln!("Job not found");
                process::exit(1);
            }
        }
        "set-type" => {
            if args.len() < 4 {
                eprintln!("Usage: {} set-type <name> <type>", args[0]);
                process::exit(1);
            }
            if let Some(j) = mgr.jobs.get_mut(&args[2]) {
                j.backup_type = parse_type(&args[3]);
                mgr.save()?;
                println!("Type set");
            } else {
                eprintln!("Job not found");
                process::exit(1);
            }
        }
        "set-schedule" => {
            if args.len() < 4 {
                eprintln!("Usage: {} set-schedule <name> <schedule>", args[0]);
                process::exit(1);
            }
            if let Some(j) = mgr.jobs.get_mut(&args[2]) {
                j.schedule = parse_schedule(&args[3]);
                mgr.save()?;
                println!("Schedule set");
            } else {
                eprintln!("Job not found");
                process::exit(1);
            }
        }
        "set-retention" => {
            if args.len() < 4 {
                eprintln!("Usage: {} set-retention <name> <n>", args[0]);
                process::exit(1);
            }
            if let Some(j) = mgr.jobs.get_mut(&args[2]) {
                j.retention = args[3].parse()?;
                mgr.save()?;
                println!("Retention set");
            } else {
                eprintln!("Job not found");
                process::exit(1);
            }
        }
        "run" => {
            if args.len() < 3 {
                eprintln!("Usage: {} run <name>", args[0]);
                process::exit(1);
            }
            let snap_id = mgr.start_backup(&args[2])?;
            mgr.save()?;
            println!("Backup started: {}", snap_id);
        }
        "complete" => {
            if args.len() < 6 {
                eprintln!(
                    "Usage: {} complete <snap> <size> <files> <verified>",
                    args[0]
                );
                process::exit(1);
            }
            let size: u64 = args[3].parse()?;
            let files: u64 = args[4].parse()?;
            let verified = args[5] == "true" || args[5] == "1";
            mgr.complete_backup(&args[2], size, files, verified)?;
            mgr.save()?;
            println!("Backup completed");
        }
        "snapshots" => {
            let job_filter = args.get(2).map(|s| s.as_str());
            for s in mgr.list_snapshots(job_filter) {
                println!(
                    "{} job={} type={:?} taken={} size={} files={} verified={}",
                    s.id, s.job, s.backup_type, s.taken_at, s.size_bytes, s.file_count, s.verified
                );
            }
        }
        "delete-snapshot" => {
            if args.len() < 3 {
                eprintln!("Usage: {} delete-snapshot <id>", args[0]);
                process::exit(1);
            }
            if mgr.delete_snapshot(&args[2]) {
                mgr.save()?;
                println!("Snapshot deleted");
            } else {
                eprintln!("Snapshot not found");
                process::exit(1);
            }
        }
        "enforce-retention" => {
            if args.len() < 3 {
                eprintln!("Usage: {} enforce-retention <job>", args[0]);
                process::exit(1);
            }
            let removed = mgr.enforce_retention(&args[2]);
            mgr.save()?;
            println!("Removed {} snapshots", removed);
        }
        "stats" => {
            println!("Backup Statistics:");
            println!("  Jobs: {}", mgr.jobs.len());
            println!("  Enabled jobs: {}", mgr.enabled_jobs().len());
            println!("  Snapshots: {}", mgr.snapshots.len());
            println!("  Total size: {} bytes", mgr.total_size_bytes());
        }
        "path" => println!("{}", state_path().display()),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            process::exit(1);
        }
    }
    Ok(())
}
