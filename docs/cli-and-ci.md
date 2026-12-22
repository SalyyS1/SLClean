# Command line, CI and MCP

The same binary runs without a window. Every command only reads, except `--clean-safe` when you add `--confirm-delete`.

## Commands

SLClean can also run headlessly from PowerShell, Command Prompt, or CI scripts without opening a WebView2 window:

```powershell
# Export read-only parallel cache + build artifact audit as JSON, SARIF, HTML, and CSV
.\SLClean-portable.exe --scan-json --include-artifacts --sarif audit.sarif --report-html audit.html --report-csv audit.csv --out disk-audit.json

# Group build artifacts by project with .git HEAD/refs mtime inactivity detection (SLC009)
.\SLClean-portable.exe --scan-projects --stale-days 30 --sarif projects.sarif --report-html projects.html

# Detect empty leaf folders and dangling symlinks/shortcuts safely (SLC010)
.\SLClean-portable.exe --scan-hygiene --sarif hygiene.sarif

# Inspect persistent Clean Run Ledger & lifetime bytes freed
.\SLClean-portable.exe --ledger

# Preview Safe caches eligible for cleanup (read-only dry-run by default)
.\SLClean-portable.exe --clean-safe --dry-run

# Clean only Safe caches (records into clean-ledger.json; requires --confirm-delete; optional --trash)
.\SLClean-portable.exe --clean-safe --confirm-delete --trash

# Dump all compiled static detection rules as JSON
.\SLClean-portable.exe --list-specs
```

---

## In CI

SLClean ships a headless command-line interface and a composite GitHub Action (`action.yml`) built for CI runners, self-hosted build agents, and automated maintenance without a desktop session:

```bat
# Scan project roots for orphaned Python venvs (broken pyvenv.cfg interpreter), manifest-less node_modules, and stale Cargo targets
.\SLClean-portable.exe --scan-envs --stale-days 30 --sarif envs.sarif --out envs.json

# Reclaim verified orphan environments (broken interpreter or missing project manifest) while guarding WSL2/Docker .vhdx disks
.\SLClean-portable.exe --scan-envs --reclaim-orphans --confirm-delete --out reclaim.json

# Audit duplicate Hugging Face, Ollama, and build artifact blobs with zero-read CAS fastpath
.\SLClean-portable.exe --scan-dupes --trust-cas-names --out ai-dupes.json

# Audit AI coding agent residue, ephemeral test caches, and stale installers
.\SLClean-portable.exe --scan-ai-junk --stale-days 14 --sarif ai-junk.sarif --report-html ai-junk.html

# Research local AI coding sessions across Claude Code, Codex, Antigravity, Gemini CLI, Cline, Roo Code, Copilot Chat, Cursor, Continue, Windsurf, and Aider
.\SLClean-portable.exe --scan-ai-sessions --stale-days 14 --sarif ai-sessions.sarif --report-html ai-sessions.html --out ai-sessions.json

# Enforce a minimum Disk Health Doctor grade (A-D) and export HTML + SARIF + shields.io badge JSON
.\SLClean-portable.exe --doctor --fail-below-grade B --sarif health.sarif --report-html digest.html --badge-json badge.json

# Inspect live physical RAM usage, commit charge, and top processes
.\SLClean-portable.exe --memory-status --out memory.json

# Fail CI runner with exit code 3 if reclaimable disk bloat exceeds threshold
.\SLClean-portable.exe --scan-json --include-artifacts --max-reclaimable-gb 15 --sarif slclean.sarif

# Preview exact Safe caches eligible for cleanup (read-only dry-run by default)
.\SLClean-portable.exe --clean-safe --dry-run

# Inspect all compiled static catalog rules as structured JSON
.\SLClean-portable.exe --list-specs
```

### Composite GitHub Action (`uses: SalyyS1/SLClean@v0`)

Use the floating major tag `@v0` to track compatible updates, or pin an exact release tag such as `@v0.71.0`:

```yaml
- name: Audit runner environments and enforce 15 GiB bloat ceiling
  id: slclean
  uses: SalyyS1/SLClean@v0
  with:
    mode: scan-envs
    stale-days: "21"
    max-reclaimable-gb: "15"
    sarif: slclean.sarif
    report-html: slclean-report.html
    badge-json: slclean-badge.json

- name: Upload SARIF to GitHub Code Scanning
  if: always()
  uses: github/codeql-action/upload-sarif@v3
  with:
    sarif_file: ${{ steps.slclean.outputs.sarif-file }}
```

### Action Inputs

| Input | Default | Description |
|---|---|---|
| `mode` | `scan-envs` | Audit mode: `scan-envs`, `scan-dupes`, `scan-projects`, `scan-hygiene`, `scan-ai-junk`, `scan-ai-sessions`, `doctor`, `memory-status`, or `scan-json` |
| `stale-days` | `30` | Inactivity threshold in days for `scan-envs`, `scan-projects`, and `scan-ai-junk` |
| `max-reclaimable-gb` | `""` | Optional GiB ceiling; exits with code `3` and emits `SLC005` if exceeded |
| `fail-below-grade` | `""` | Optional minimum Disk Health grade (`A`, `B`, `C`, or `D`) for `doctor` mode |
| `reclaim-orphans` | `false` | Delete verified orphan environments (broken interpreter or missing manifest) in `scan-envs` mode |
| `sarif` | `slclean.sarif` | Output path for OASIS SARIF v2.1.0 report |
| `report-html` | `""` | Optional output path for a self-contained dark-mode HTML audit report |
| `badge-json` | `""` | Optional output path for a shields.io Endpoint Badge JSON file |
| `out` | `slclean-report.json` | Output path for structured JSON report |
| `version` | `latest` | SLClean release tag to download on Windows runners (`latest` or exact tag such as `v0.70.1`) |

### Action Outputs

| Output | Description |
|---|---|
| `sarif-file` | Path to the generated OASIS SARIF v2.1.0 report |
| `report-file` | Path to the generated structured JSON report |
| `html-file` | Path to the generated HTML audit report (when `report-html` is set) |
| `badge-file` | Path to the generated shields.io Endpoint Badge JSON (when `badge-json` is set) |

### SARIF Rule Mappings (OASIS SARIF v2.1.0)

When `--sarif <FILE>` is provided, SLClean emits standards-compliant OASIS SARIF v2.1.0 across 20 rules (`SLC001`-`SLC020`) for GitHub Code Scanning:

| Rule ID | Name | Category | Default Level |
|---|---|---|---|
| `SLC001` | SafeCacheReclaimable | Cache | note |
| `SLC002` | RebuildableCacheBloat | Package | note |
| `SLC003` | ProjectBuildArtifact | Artifact | note |
| `SLC004` | DuplicateModelOrArtifactBlob | Duplicate | warning |
| `SLC005` | DiskBudgetExceeded | Budget | error |
| `SLC006` | OrphanedOrStaleLanguageEnvironment | Environment | warning |
| `SLC007` | StaleToolchainBuildTarget | Toolchain | warning |
| `SLC008` | DormantContainerLayerOrGuardedVhdx | Container / VHDX | note |
| `SLC009` | StaleProjectArtifacts | Project | warning |
| `SLC010` | BrokenShortcutOrEmptyDir | Hygiene | note |
| `SLC011` | CriticalLowDiskSpace | Disk Health | error |
| `SLC012` | WarningLowDiskSpace | Disk Health | warning |
| `SLC013` | LowDiskHealthGrade | Disk Health | warning |
| `SLC014` | HeavyWindowsStartupItem | Startup | warning |
| `SLC015` | BrokenWindowsStartupTarget | Startup | warning |
| `SLC016` | AiAgentResidueOrWorktree | AI Residue | warning |
| `SLC017` | EphemeralTestJunkOrCrashDump | Test / Crash Junk | note |
| `SLC018` | LeftoverInstallerPackage | Installer | note |
| `SLC019` | DocumentsAiTestResidue | Documents Residue | warning |
| `SLC020` | AbandonedOrOrphanedAiSession | AI Sessions | note |
