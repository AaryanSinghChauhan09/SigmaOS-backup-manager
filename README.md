# SigmaOS-backup-manager

Backup job and restore point management for SigmaOS.

## Features

- **Backup Jobs**: Named jobs with sources, destination, type, schedule
- **Backup Types**: Full, incremental, differential
- **Schedules**: Manual, daily, weekly, interval-based
- **Snapshots**: Recorded restore points with size, file count, verification
- **Retention Policy**: Keep newest N snapshots per job
- **Verification**: Post-backup integrity checks
- **JSON Persistence**: `$XDG_STATE_HOME/sigmaos/backup-manager.json`

## CLI

```
sigmaos-backup-manager jobs
sigmaos-backup-manager add <name> <dest> <src...>
sigmaos-backup-manager remove <name>
sigmaos-backup-manager set-type <name> <full|incremental|differential>
sigmaos-backup-manager set-schedule <name> <manual|daily:H|weekly:D|interval:H>
sigmaos-backup-manager set-retention <name> <n>
sigmaos-backup-manager run <name>
sigmaos-backup-manager complete <snap> <size> <files> <verified>
sigmaos-backup-manager snapshots [job]
sigmaos-backup-manager delete-snapshot <id>
sigmaos-backup-manager enforce-retention <job>
sigmaos-backup-manager stats
sigmaos-backup-manager path
```

## Build & Test

```sh
cargo build
cargo test
```

## What's next

- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS-snapshot](https://github.com/AaryanSinghChauhan09/SigmaOS-snapshot) — Btrfs system snapshot and rollback controller — create, list, restore, delete, diff, and clean snapshots with pacman hook integration.
- [SigmaOS-timeshift](https://github.com/AaryanSinghChauhan09/SigmaOS-timeshift) — System snapshot and restore tool using rsync-style and Btrfs snapshot modes for SigmaOS
- [SigmaOS-storage-manager](https://github.com/AaryanSinghChauhan09/SigmaOS-storage-manager) — Storage device and filesystem management
