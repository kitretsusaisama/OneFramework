# KELSON Unified Framework Architecture & SDLC Forensics

- Version: `4.0.0`
- Root: `/workspaces/OneFramework`
- Generated: `2026-11-28T21:46:10.459123+00:00`
- Git branch/HEAD: `main` / `47e95cd06273267a30f08e393716ebe957b23f89`
- Cargo metadata: `available`

## Executive summary

- Directories: **2121**
- Files: **10922**
- Tracked files seen: **2429**
- Untracked files seen: **8493**
- Ignored files seen: **7365**
- Duplicate groups: **204**
- Rust heuristic edges: **908**
- Textual path-reference edges: **430**
- Scan errors: **0**
- Architecture nodes/edges/symbols: **52224 / 69391 / 37018**
- Candidate layer violations / dependency cycles: **21 / 1**
- KF/P milestone references / distinct IDs: **9339 / 231**
- Security-control / qualification signals: **1182 / 306**
- SDLC stages with artifact evidence: **9 / 9**
- Deletion-authorized paths: **0**

## Classification counts

| Classification | Count |
|---|---:|
| EMPTY_OR_UNSCANNED | 41 |
| GENERATED_REVIEW | 45 |
| KEEP_PROTECTED | 536 |
| UNKNOWN_REVIEW | 1499 |

## Deletion gate: blocked / qualification required

| Directory | Decision | Blockers |
|---|---|---|
| `.git` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.github` | BLOCKED | tracked_files_present, git_history_activity |
| `_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4-FULL` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `artifacts` | BLOCKED | tracked_files_present, git_history_activity |
| `automation` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `benchmarks` | BLOCKED | tracked_files_present, git_history_activity |
| `config` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `conformance` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `database` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docker` | BLOCKED | tracked_files_present, git_history_activity |
| `docs` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `fixtures` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `framework` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `fuzz` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `install` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `lang` | BLOCKED | tracked_files_present, git_history_activity |
| `platform` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `reports` | BLOCKED | tracked_files_present, git_history_activity |
| `resources` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `routes` | BLOCKED | tracked_files_present, git_history_activity |
| `runbooks` | BLOCKED | tracked_files_present, git_history_activity |
| `scripts` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `specs` | BLOCKED | tracked_files_present, git_history_activity |
| `target` | BLOCKED | static_reference_evidence, test_or_fixture_path |
| `tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tooling` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tools` | BLOCKED | tracked_files_present, git_history_activity |
| `trust` | BLOCKED | tracked_files_present, git_history_activity |
| `xtask` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `your-app` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `.git/hooks` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/info` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/logs` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/refs` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/cache` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/tmp` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/cache/locks` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/cache/locks/refs` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/cache/locks/refs/heads` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/lfs/cache/locks/refs/heads/main` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/logs/refs` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/logs/refs/heads` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/logs/refs/remotes` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/logs/refs/remotes/origin` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/00` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/01` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/02` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/03` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/04` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/05` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/06` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/07` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/08` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/09` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/0f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/10` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/11` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/13` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/14` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/15` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/16` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/17` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/18` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/19` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/1f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/21` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/22` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/23` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/24` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/25` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/26` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/27` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/28` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/29` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/2f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/30` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/31` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/33` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/34` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/35` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/36` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/37` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/39` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/3f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/40` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/41` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/42` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/43` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/44` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/45` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/46` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/47` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/48` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/49` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/4f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/50` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/51` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/52` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/53` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/54` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/55` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/56` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/57` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/58` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/59` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/5f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/60` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/61` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/62` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/63` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/64` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/65` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/66` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/67` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/68` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/69` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/6f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/70` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/71` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/73` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/74` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/75` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/76` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/77` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/78` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/79` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/7a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/7b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/7c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/7d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/7f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/80` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/81` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/82` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/83` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/84` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/85` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/86` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/87` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/88` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/89` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/8f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/90` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/91` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/92` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/94` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/95` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/96` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/97` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/98` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/99` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/9f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/a9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/aa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ab` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ac` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/af` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ba` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/bb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/bc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/bd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/be` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/bf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/c9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ca` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/cb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/cd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ce` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/d9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/da` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/dc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/dd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/de` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/e9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/eb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ee` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/f9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/fa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/fb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/fd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/info` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/objects/pack` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/refs/heads` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/refs/remotes` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/refs/tags` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.git/refs/remotes/origin` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `.github/workflows` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-cache-memory` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-cache-redis` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-mail-smtp` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-messaging-redis-streams` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-persistence-mysql` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-persistence-postgres` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-push-fcm` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-ratelimit-redis` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-search-pgvector` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-session-redis` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-sms-msg91` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-storage-local` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-storage-memory` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `adapters/keel-storage-s3` | BLOCKED | tracked_files_present, git_history_activity |
| `adapters/keel-webhooks` | BLOCKED | tracked_files_present, git_history_activity |
| `artifacts/no-rebuild` | BLOCKED | tracked_files_present, git_history_activity |
| `automation/keel-analyzer` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `automation/keel-codegen` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `automation/keel-analyzer/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `automation/keel-codegen/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `config/profiles` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `conformance/ai-fixture` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/compatibility` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/contracts` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/deployment` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/evidence` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/fixtures` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/host-fixture` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/keel-arch-validation` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/kf00` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf01` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf02` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf05` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf06` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf09` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf12` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/kf13` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/performance` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-13` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-14` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-15` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-16` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-17` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/phase-18` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/recovery` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `conformance/runtime` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/schemas` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/sdk-fixture` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/security` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `conformance/tenancy` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `conformance/upgrade-fixture` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `conformance/evidence/benchmarks` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/evidence/collapse-baseline-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/evidence/kernel-browser` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/fixtures/compile-fail` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/compile-fail/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/compile-fail/tests/fail` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/compile-fail/tests/pass` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-001-single-file` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-002-multi-file` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-003-diagnostics` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/runner` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-001-single-file/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-001-single-file/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-002-multi-file/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-002-multi-file/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-002-multi-file/src/nested` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/auto-003-diagnostics/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/fixtures/managed-source/runner/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `conformance/host-fixture/src` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/host-fixture/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/keel-arch-validation/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/sdk-fixture/src` | BLOCKED | tracked_files_present, git_history_activity |
| `conformance/sdk-fixture/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `conformance/upgrade-fixture/src` | BLOCKED | tracked_files_present, git_history_activity |
| `crates/adapters` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/application` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/build` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `crates/control` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/kernel` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/platform-services` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/release` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, security_sensitive_path, test_or_fixture_path, git_history_activity |
| `crates/runtime` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/testkit` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/adapters/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/tests` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/adapters/src/cache` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/coordination` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/data` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/database` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/identity` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/adapters/src/infra` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/messaging` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/storage` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/workflow_job_bridge` | BLOCKED | tracked_files_present, git_history_activity |
| `crates/adapters/src/database/mysql` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/database/postgres` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/database/mysql/workflow_storage` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/database/mysql/workflow_storage/operator_recovery` | BLOCKED | tracked_files_present, git_history_activity |
| `crates/adapters/src/database/postgres/workflow_storage` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/adapters/src/database/postgres/workflow_storage/operator_recovery` | BLOCKED | tracked_files_present, git_history_activity |
| `crates/application/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/application/src/composition` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/src/lifecycle` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/src/manifest` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/src/modules` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/src/plan` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/application/src/sdk` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/build/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/control/src/activation` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/control/src/application_registry` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/catalog` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/cli` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/deployment` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/extension` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/fencing` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/control/src/fleet` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/infrastructure` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/marketplace` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/organization` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/regions` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/remediation` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/control/src/rollout` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/kernel/src/agent` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/cancellation` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/clock` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/data` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/digest` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/domain` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/error` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/extension` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/identity` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/kernel/src/infra` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/lifecycle` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/limits` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/kernel/src/version` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/platform-services/src/ai` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/authorization` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/platform-services/src/cache` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/compliance` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/configuration` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/connectors` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/data` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/events` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/extension` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/governance` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/identity` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/platform-services/src/jobs` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/knowledge` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/metering` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/notifications` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/observability` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/persistence` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/realtime` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/reconciliation` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/recovery` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/platform-services/src/retrieval` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/routing` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/platform-services/src/tenancy` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/platform-services/src/workflows` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/release/src` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/release/tests` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, test_or_fixture_path, git_history_activity |
| `crates/release/src/compatibility` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/release/src/manifest` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/release/src/provenance` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/release/src/signing` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, git_history_activity |
| `crates/release/tests/common` | BLOCKED | tracked_files_present, static_reference_evidence, security_sensitive_path, test_or_fixture_path, git_history_activity |
| `crates/runtime/examples` | BLOCKED | tracked_files_present, git_history_activity |
| `crates/runtime/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/runtime/src/agent` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/component` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/engine` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/generation` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/job` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/query` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/request` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/routing` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/serving` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/runtime/src/wasm` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `crates/testkit/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `crates/testkit/src/browser` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src/clock` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src/conformance` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src/fakes` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src/faults` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `crates/testkit/src/fixtures` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `database/migrations` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `database/migrations-mysql` | BLOCKED | tracked_files_present, git_history_activity |
| `database/migrations-pairs` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `database/provisioning` | BLOCKED | tracked_files_present, git_history_activity |
| `database/rls` | BLOCKED | tracked_files_present, git_history_activity |
| `database/seeds` | BLOCKED | tracked_files_present, git_history_activity |
| `database/tenant-migrations-mysql` | BLOCKED | tracked_files_present, git_history_activity |
| `docker/postgres-init` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docs/compatibility` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/decisions` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/developer-guide` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/engineering` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/handbook` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/operations` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/runbooks` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/security` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `docs/architecture/constitution` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/foundation` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/constitution/v1` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/constitution/v2` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/constitution/v2/ADRs` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/foundation/v1` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/architecture/foundation/v2` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/delta-grade-2026-10-23` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kdef-v3-adversarial-execution-plan-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-laravel-competitor-audit` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docs/audits/kelson-laravel-forensic-2026-10-21` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docs/audits/kelson-p00-baseline-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p02-governance-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p03-ingress-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p04-security-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p05-resource-lifecycle-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p06-database-orm-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p07-jobs-events-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p08-wasm-modules-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-p09-control-plane-2026-11-13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/mnc-readiness-2026-10-23` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/mvvc-first-2026-10-23` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-laravel-competitor-audit/catalog` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docs/audits/kelson-laravel-competitor-audit/checklists` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-laravel-competitor-audit/schemas` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-laravel-competitor-audit/templates` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/audits/kelson-laravel-forensic-2026-10-21/RAW-EVIDENCE` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `docs/audits/kelson-p00-baseline-2026-11-13/evidence` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF01` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF02` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF03` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF04` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF05` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF06` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF07` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF08` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF09` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF10` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF11` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF12` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF13` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF14` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF15` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF16` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF17` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF18` | BLOCKED | tracked_files_present, git_history_activity |
| `docs/refactor/P0/RF02/ADRs` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/app-appointments` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-counter` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-echo` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-oauth2` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-orders` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/enterprise-app` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-example-minimal` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/keel-example-reference` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/keel-host-demo` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/keel-host-worker` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `examples/minimal-app` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/modular-erp` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/multi-tenant-saas` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/app-appointments/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-appointments/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-counter/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-counter/src` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/app-echo/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-echo/src` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/app-oauth2/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-oauth2/src` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/app-orders/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/app-orders/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/keel-example-minimal/src` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-example-minimal/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `examples/keel-example-reference/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/keel-example-reference/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `examples/keel-host-demo/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/keel-host-demo/tests` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `examples/keel-host-demo/views` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-host-demo/src/routes` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-host-demo/views/dashboard` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-host-demo/views/pages` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-host-demo/views/dashboard/ops` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/keel-host-worker/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `examples/multi-tenant-saas/src` | BLOCKED | tracked_files_present, git_history_activity |
| `examples/multi-tenant-saas/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/applications` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/events` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/manifests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/policies` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/releases` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `fixtures/schemas` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `framework/keel` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `framework/keel/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `fuzz/corpus` | BLOCKED | tracked_files_present, git_history_activity |
| `fuzz/fuzz_targets` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `fuzz/corpus/config_dotenv_parse` | BLOCKED | tracked_files_present, git_history_activity |
| `fuzz/corpus/cron_expr` | BLOCKED | tracked_files_present, git_history_activity |
| `fuzz/corpus/manifest_parse` | BLOCKED | tracked_files_present, git_history_activity |
| `fuzz/corpus/route_pattern` | BLOCKED | tracked_files_present, git_history_activity |
| `fuzz/corpus/wasm_instantiate` | BLOCKED | tracked_files_present, git_history_activity |
| `install/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-adapter-kit` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-agents` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-application-host` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-audit` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-buffer` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-cache` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-client` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-command` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-composition` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-configuration` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-context` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-contract` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-contracts` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-core` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-deployment` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-elevation` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-engine` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-entities` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-events` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-export` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-feature-flags` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-http` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-http-client` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-identity` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-integrity` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-jobs` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-lifecycle` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-logging` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-mcp` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-metrics` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-notifications` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-ownership` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-pipeline` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-policies` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-query` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-realtime` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-registry` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-repo-appointments` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-repo-consents` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-repo-oauth2` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-repo-orders` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-runtime-control` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-runtime-data-plane` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-scheduler` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-scopes` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-sdk` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-search` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-sessions` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-storage` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-telemetry` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-tenancy` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-tokens` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-tools` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-tracing` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-transaction` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-validation` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `platform/keel-views` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-wasm` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-adapter-kit/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-agents/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-application-host/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-audit/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-buffer/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-cache/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-client/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-command/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-composition/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-composition/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-configuration/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-context/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-contract/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-contract/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-contracts/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-core/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-deployment/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-elevation/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-engine/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-entities/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-events/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-export/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-feature-flags/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-http/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-http-client/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-identity/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-integrity/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-integrity/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-integrity/src/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-jobs/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-jobs/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-lifecycle/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-logging/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `platform/keel-mcp/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-metrics/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-notifications/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-ownership/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-pipeline/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-policies/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-query/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-query/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-realtime/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-registry/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-repo-appointments/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-repo-appointments/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-repo-consents/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-repo-consents/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-repo-oauth2/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-repo-orders/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-repo-orders/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-runtime-control/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-runtime-control/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-runtime-data-plane/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-scheduler/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-scopes/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-sdk/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-sdk/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-search/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-sessions/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-storage/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-telemetry/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-tenancy/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-tokens/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-tools/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-tracing/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-transaction/src` | BLOCKED | tracked_files_present, git_history_activity |
| `platform/keel-validation/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-views/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-views/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-wasm/fixtures` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-wasm/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `platform/keel-wasm/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `platform/keel-wasm/wit` | BLOCKED | tracked_files_present, git_history_activity |
| `resources/views` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `resources/views/errors` | BLOCKED | tracked_files_present, git_history_activity |
| `resources/views/pages` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `runbooks/capacity` | BLOCKED | tracked_files_present, git_history_activity |
| `runbooks/database` | BLOCKED | tracked_files_present, git_history_activity |
| `runbooks/deployment` | BLOCKED | tracked_files_present, git_history_activity |
| `runbooks/incident-response` | BLOCKED | tracked_files_present, git_history_activity |
| `runbooks/recovery` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `runbooks/release` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `runbooks/security` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `scripts/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `specs/architecture` | BLOCKED | tracked_files_present, git_history_activity |
| `specs/build-system` | BLOCKED | tracked_files_present, git_history_activity |
| `specs/compatibility` | BLOCKED | tracked_files_present, git_history_activity |
| `specs/contracts` | BLOCKED | tracked_files_present, git_history_activity |
| `specs/release` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `specs/runtime` | BLOCKED | tracked_files_present, git_history_activity |
| `specs/security` | BLOCKED | tracked_files_present, security_sensitive_path, git_history_activity |
| `target/debug` | BLOCKED | static_reference_evidence, test_or_fixture_path |
| `target/tmp` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint` | BLOCKED | test_or_fixture_path |
| `target/debug/build` | BLOCKED | static_reference_evidence, test_or_fixture_path |
| `target/debug/deps` | BLOCKED | test_or_fixture_path |
| `target/debug/examples` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/incremental` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-0caf68da97315a27` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-24c78b4141256d05` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-2cf523240f0e2819` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-2dd81d38e7d74c80` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-49ef9975176da972` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-54a2cab20a286c13` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-58272ed773f412cf` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-5a1b72993761a9db` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-5d71aa0378598f42` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-61bcc8dffa531294` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-6c020740c58a078d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-73a908d5e8ba19c4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-801dddd2732f9528` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-939f994a891a99f0` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-a5381fbba0b0b85a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-b67e143cb5f65b9c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-b85f587809ce8a8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-c481ddbaa98cecb8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-c566b31ebf52fc26` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-cf7f9e4e668b4157` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-d21053987576fab8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-d9fd57f5b34ff9e7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/adapters-e04edc797d5f2e63` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-f5d80494af82bf92` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-fc550bf74233bca0` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-fe7ce2a204a4060b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-feb1a4555746a94a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/adapters-fee4af907730715f` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/aead-4979ed80f3dfc500` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aead-879ac91714544fc5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aes-881974bbeb3861ae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aes-c7cee06e1691cb45` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aes-gcm-5c56828fa0cec726` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aes-gcm-d233971d429df169` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aho-corasick-4bda1f880b90fe86` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/aho-corasick-ae17d7493ff7e78d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/allocator-api2-7e4332a1b74d34a2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/allocator-api2-c3811b3525727b29` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anstream-16e444b4b005d2a5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anstyle-486c126e3794b580` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anstyle-parse-86fabd59572a982e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anstyle-query-5d8986f9f84c7ffc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anyhow-05240621418cb859` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anyhow-381aee7467e80e8e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anyhow-9cc894e430d9ab7b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/anyhow-c507c5812e0530e8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/application-04a66903bb658271` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/application-115263200f4f054c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-2675896c001bf0c2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-382f8a684088983d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/application-4325981359f75e3b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-5f81311fc40b3df3` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-b161313ecdf1b230` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-d3c86df4d63de053` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/application-ee6301501aea8a20` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/application-f9f7b121b44239b8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/arbitrary-1d717207ac0ba5f0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/arbitrary-f36ef7c4d7eb7150` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/arc-swap-2e7bc0b205e3ef44` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/arc-swap-5d0eb9e453367e8d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/argon2-2e0364dd9f68421a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/argon2-8d1124906d12bc6e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/async-lock-100fdfed7ddb1894` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/async-lock-18e2fa3f6817cdfe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/async-trait-0b9f36251a2d5a8f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/atoi-28be1d40105e15cb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/atoi-31b9ff261765a70d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/atomic-waker-305244ae31832a42` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/atomic-waker-e449ce935ef775bc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/autocfg-1b51a0f68ec381b7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/axum-52d7fd1364f8b537` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/axum-6a4110e93541354d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/axum-core-31170d945963e74e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/axum-core-bbb3d5770bc6c9ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64-344c24f81c3a8fba` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64-5c3d6d6b0ac03201` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64-ba27e780705be50e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64-d0eba2cdd0d1595b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64-fa5b305d9720b004` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64ct-0f76f7ed62440efd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/base64ct-8e470a59c886571a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bitflags-9dbd9ced4978d94e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bitflags-bbdcc270a1558e6e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bitflags-df8555e59c2fbfe2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/blake2-2b2445d8d26c86de` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/blake2-d2c13a863223f913` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/block-buffer-6e2d008d9b94d79f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/block-buffer-a45413209431cdcf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/build-0a83b77f81c35df9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/build-4c064d1d4f8e343c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bumpalo-33d8a9f7f5d5af20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bumpalo-7eeea0f8fd6d8e90` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/byteorder-29090b963b7dea35` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/byteorder-3149c17522ceadbc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bytes-721b50e95633d026` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/bytes-cdae44037f3d0ff2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cc-ee4d50168b43460e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cfg-if-1c7db56f5cf186a1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cfg-if-3bac0b9d56c6c6d2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cipher-4be0cc115e6aba7f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cipher-fb0f3cb8d618f715` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/clap-08822ffa42f3847c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/clap_builder-23a0b2c020a07ef7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/clap_derive-90552cff14afa3ed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/clap_lex-b4e40c0d14beaa4c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cobs-07652b0a6b545eec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cobs-8e2b5c6c956cb1e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/colorchoice-4e02a5153eba693f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/combine-452814724f142516` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/combine-fc46891795ea3c8c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/const-oid-d123252fc16679e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/const-oid-ed8192e9701f6281` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/control-0acdb8c29bf5e7cd` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-2bc20cad814501d6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-3334ee6685b3283d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-3847de46ea045ade` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-393d290ab5507670` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-3f7a2f716f75cb67` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-41328ea10b57700d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-42c2c75d56ed3af6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-513e7a14214b8b11` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-524a55e2e4a13f7c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-5c6a66c235e9f427` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-6f0ddd103f665f1a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-7294a12c137c778e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-7443f3c14d911327` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-7efe720566de1e48` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-8a5587de076a77b8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-8e224ac65d36ba3a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-95100324f153c4b7` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-95fb56548d061dec` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-9e7625ebe6d3b2de` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-a0bd3518fcd94d0f` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-a7a797506d02f68f` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-a9d2dc1b1795a43e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-ba63f3964352c92b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-ba96582e9ec40b3a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-c851b233c31db986` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-cbd28883cb0a9ca8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/control-ccf936c681446a97` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-d1854e33c2cd72ed` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-d274d6c1d7c7bc1f` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-dad5daff2400ce74` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/control-e78c8c9f49855f72` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-e7e7823d6f2b7ec8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-f39cd5783eb794d0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/control-f53f81ab02ee1f01` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-f61de22fe635bdf2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/control-f88b7e4846106dff` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-fa0f92edeb3d6a7b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-fa86825265c4cc42` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/control-fe089fbe954665e6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/core_detect-4dbee821d66df71b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/core_detect-5de9971ef9436aea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cpufeatures-1836d6cb0170be66` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cpufeatures-88810dda4f891cfe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-assembler-x64-5f9e52ef3b8959ad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-assembler-x64-6635b8ac2bbe3afd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-assembler-x64-a1a53ee28f61845a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-assembler-x64-e1bea2ac89b20d49` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-assembler-x64-meta-1b797b8f09903dd5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-bforest-91d9d9dc1ce89fa3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-bforest-ace50aff4a9491df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-bitset-44c9923a315747ce` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-bitset-b09986a9a833af48` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-bitset-f0ac0ee5187b62ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-55dcdacda4d579b1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-5c1c0610894f8401` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-addf8b573ac4a5ae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-d7ed114a4990b2c0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-meta-e6d26c6de2c5ad1e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-shared-10d39dfe05e6725f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-codegen-shared-f2e2ed6572abca28` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-control-933bbbbb2701bf4b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-control-c803fad19207f1e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-entity-43868daaffa3be96` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-entity-c65560039359d896` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-frontend-358abe77ae1d2a9c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-frontend-c732bd008c0d8d98` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-isle-28f515afda5b1dea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-isle-7a737d773922bb0a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-isle-d10cf1d8cbad9577` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-native-08a62086811cf3fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-native-d8193d00499ce143` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/cranelift-srcgen-4b1a344df17b504d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc-3237035f3ecae4db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc-7ef888b3cbab6034` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc-catalog-8493f6831d517d82` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc-catalog-bab9fb3908613871` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc32fast-63e0e6c58feef6c3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc32fast-69fc9c47b18aea32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc32fast-89fdee0383833b2a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crc32fast-acda8b63e80e29b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-channel-0bc3707359df97f0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-channel-c14209a682009b2e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-epoch-10ae771644ec5983` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-epoch-1979691ef58a8705` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-epoch-388170281d10e514` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-epoch-b72c49c8218b833e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-queue-3b5a50446b49567a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-queue-877e0815fc3fdc38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-queue-ee16b4eb934d5566` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-647a644f8f7eadc1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-8c4bea1882e27c6d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-9d5dd57a64634b3f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-c04d94186ad5988c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-c151f53851466cbb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-cc1556517e072265` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crossbeam-utils-d6b15cae35d35f2c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crypto-common-8734a31b5b6bc079` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crypto-common-8f04aa61df7be2b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/crypto-common-acbb251a6a94d83a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ctr-552f421a1e6dea08` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ctr-9429b784e50b60bb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/data-encoding-359924cc41217b65` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/data-encoding-573ca347179cc4db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/der-dfec1ffd2fb27520` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/der-ee63da51bd06bc93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/deranged-27d2bae24e84d6cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/deranged-7f8e09e46d8a4eed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/deranged-ade7ac0f7bf06985` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/digest-3776293158e67590` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/digest-ab0be41b02660d56` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/digest-d4715ab0e7b3cf0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/displaydoc-b05cde1d01c10054` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/dotenvy-023c68070aefe51c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/dotenvy-89db67799a260560` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/either-1ce94a314c961772` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/either-807998324055f91c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/either-a10edf91cba7f049` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/encoding_rs-6a88bf60c6955512` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/encoding_rs-bf095545f5c60db6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/encoding_rs-ddf325765639a77b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/encoding_rs-f48c6d8738cb43d2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/equivalent-39654092ff4c334f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/equivalent-5c486a4961edc608` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/errno-41eea11a8eb510e4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/errno-60314c26db7f32fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/event-listener-7e185b3def3d7e83` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/event-listener-caff6934ce3157a6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/event-listener-strategy-11bffd5f9be16df5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/event-listener-strategy-733efd5cb9ad5f4a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/find-msvc-tools-d8f88bfe47ded9fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/foldhash-61cfac53c84210db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/foldhash-e5201486765a384a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/form_urlencoded-9e56e9105070b64b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/form_urlencoded-a3e540e4ce0b211d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/form_urlencoded-ed6061339eee25aa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-channel-5b8bc471551036b6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-channel-d1c120a081523d74` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-channel-ec4397ff30346fe0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-core-783ee31031037aec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-core-badd0026589af377` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-intrusive-523f1d682183900f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-intrusive-7419131b3b5a546e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-intrusive-d87f9c44093bdcdb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-io-0742d2bb38918d70` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-io-40206e11f62e76c0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-macro-e3e3aec5de126f3c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-sink-024f49627109f002` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-sink-47f950b92d4c392e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-sink-ff920fddcd986766` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-task-0bc0a1821a2e9229` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-task-d3c4ee90a27fe089` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-util-05d3401670ccb237` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-util-3a1367c979a95504` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/futures-util-afcf6be8d73f1aaf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/generic-array-866f963718fb90c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/generic-array-8ca94f3b1184fbd1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/generic-array-96cc3a3a25da9cf6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/generic-array-d0cf2c0e394e06df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-01bbadfba34eef44` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-147662748a798392` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-22399f75fdcc1702` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-2fd1ad581777f016` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-4509c0e0795eb1ce` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-60f1d051947c4448` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-ca14ebd74121b723` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-ce86e066f7769866` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-e1431ea66fae28ae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/getrandom-f53e3a9876f20ee3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ghash-0d39d38a69ead603` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ghash-6df3f34d8984b33e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/gimli-272e9a0bda85f6d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/gimli-332dbbd61ffc7fa7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashbrown-2807715dca601575` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashbrown-3094f0d32596d951` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashbrown-42950ab9d7572c20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashbrown-ab0e760b7b0a0335` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashlink-2ffaea1fcf31aa57` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hashlink-7a6087f8c756f184` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/heck-8fff4e4500a763ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hex-1bc03ee7d4fb1e55` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hex-93cb3948fdf7ab15` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hkdf-41432af4cb72153d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hkdf-cb2f97d1038651bb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hkdf-ec8380f1393347ed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hmac-53b6f575057fad69` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hmac-d131f36a7b9a72b6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hmac-e45c35cdf44dacf0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/home-3a45391e75ae91ab` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/home-e6ceae314eaa65e8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-5c07ec539dd6bee8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-5d937f53088f958e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-body-1129acf7340c1c18` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-body-b3d233f87304e98f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-body-util-201a286dea745ae8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/http-body-util-e39ae63bb344396a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httparse-382f71a69fd02231` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httparse-9a121d4ec4dc6c59` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httparse-9e22d89c474fbc31` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httparse-c5113b6232099b78` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httpdate-65b892c6f7a3a48f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/httpdate-caef61d62b08253d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-1072d71e2274ca2b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-be96f6f2d02b1399` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-rustls-83d872f91a51b260` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-rustls-b22a6c0e9f93e81f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-util-261ad7e398be9e12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/hyper-util-8fddd8cf1041eed5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_collections-9fb2d6005a5c57f8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_collections-f79e8b2f247c2685` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_locale_core-74bda73cf52afca4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_locale_core-f2c422c2463990c7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer-1001633176160c43` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer-56ee5bb9edb73e37` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer-d435ac44b6ac3b12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer_data-255f05cbdda5bf7a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer_data-52e5c75aa7016ec3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer_data-a6987fcd93988f3c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_normalizer_data-fc4b57bb9842d4c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties-3ffc018dd80a4c84` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties-7b0847ee1c7404a5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties_data-04f4bc40284d1992` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties_data-362d0943752dc9fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties_data-7bdd6283016df5b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_properties_data-b4ff1c59889d3cb5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_provider-4e7b7eed4725face` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/icu_provider-eeaa1fffcf1af585` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna-7b3994d2061b8bba` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna-8868f54630d2a459` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna-955f257d1cbfed57` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna_adapter-187f22fe401dae5a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna_adapter-80042fa5f33776ec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/idna_adapter-d8a07ccc2e10ba6f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/indexmap-377c0a8527e16bfd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/indexmap-565d7e866a3cebcb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/indexmap-a4d6c58f9e29036c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/inout-4a207c9f639fc27a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/inout-8f1e04b5c3bba9e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ipnet-08ef7739a57e49f1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ipnet-a46f4795e604b9a2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/is_terminal_polyfill-a7d0e9757b4e3db6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itertools-285302165b00079f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itertools-7c8827ae6c743471` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itertools-a63d0e78ffc123b0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itertools-d1d5d8fd65404f35` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itoa-31104db6f9c5118d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/itoa-421dff8fa835cfcb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-2ad7d6ec037eaee7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-99770a4783b87aac` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-adapter-kit-19bfc02bdceacc20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-adapter-kit-25dd75eab76223d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-adapter-kit-47f441e3bc3165ce` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-agents-5a79907d5e5a9db5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-agents-c59fb600b7d38400` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-analyzer-03da96f1e6e69fa5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-analyzer-c1ae432b6e3cd058` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-application-host-35c620a6c7a6fb0d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-application-host-67211511f45cf84e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-application-host-79e00f2a9bcb9488` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-arch-validation-a80bf1f41ec68e36` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-audit-333c4bee301b12cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-audit-d181f1c6ae3200cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-buffer-853c2064b87487a8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-buffer-b0cfc4d0a24a0cff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-buffer-d225f5dc0f19b4fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-cache-150a4a6c75b19537` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-cache-289265a83020c7a6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-cache-5ed3e063dbed38c1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-client-13643f71b947c60a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-client-5542c05bee256aa3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-codegen-265b16542b88d489` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-codegen-c6efa8c02601b139` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-command-341b10e4797cd3f4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-command-898689b2c88ad96b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-command-f536d92548e2e48d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-composition-1b48363b0cfa6a46` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-composition-2d45b37d3f954344` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-composition-e00e80303322d3ec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-configuration-28dbf8fe9de1b4b6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-configuration-c5d699d587ea4747` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-configuration-fac84369bf8eec81` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-console-5ff1f6f48dd0b874` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-console-fc4d7e830f53a96f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-context-6df2068e6bde2a90` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-context-6f1d53748a5c61e9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-context-a251af52530de368` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contract-19280bbd34157778` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contract-5f12bc656de4b04c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contract-9bd9b02e8912a9b0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contract-e809969b7502c444` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contracts-0cb763038b59e8d3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contracts-4a26eb3fe73d89e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-contracts-7fecb925270b0b8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-core-05c183b48a6703c1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-core-7ab0ba5fbdc1ec94` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-core-aea8c249ceb90573` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-deployment-5f340a876a7dfcd1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-deployment-b07b5e59adbc8b3f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-elevation-024b27427a65d2ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-elevation-52b51da4c9ce50d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-elevation-efb62b5ae945e112` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-engine-2848434c7ee4f56a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-engine-64a6fba5a3128fa6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-engine-f560e42c0b7342d1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-entities-7dcb667c4c48460e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-entities-a56ea72da235751b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-entities-e0428ebae4615f58` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-events-15f5715cad36c230` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-events-67c74e1683357aa7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-events-a135ec5ad9b1f16f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-export-1d4b38ca0e2efbd1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-export-3ad308b6c432ed84` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-export-d494e4ba1e2ed222` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-feature-flags-6da713b48a3d1c92` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-feature-flags-7da9cae2d866e340` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-feature-flags-cef7bfe0c205f4da` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-04bc35b1aaf22ee5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-083550e2e38c5bb5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-0c229a9c583087c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-10516a4d4641505e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-12d38ca6a3b3d033` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-212d7f9c63daced8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-2410241c90dd3a12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-2a54e9dc6041363b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-398a1fb0846c6e0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-3b7a2f2685e92d00` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-3c929a507e49de8b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-445487ebcda5301e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-45cf93e43aea087f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-460529d4dc72b1b7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-4824ec3e62c848fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-534f3c9ccc9fcc0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-57416df79c112da4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-5bc9e6fb88a4148b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-5d49f4c546ae7865` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-623a6cf0afe5d960` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-63037efef2b6d114` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-6632de222fcc3031` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-664716613ea46a65` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-67088c16bb11e0fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-673383f3ebc22d6d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-6dfe078823fb4cfe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-6f5d48480880ec8e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-752d48e1c5abcba7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-77a8fb687a498113` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-785ce32c7bacbb3d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-7a5b96d6b4e502df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-7b98f0b1327ea341` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-8375bd77b52c7078` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-85f0691ca5979b64` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-90150388c0d064e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-9ddb4ab86f2b1ecf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-9e65020b80175e27` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-9f7d4e84ec2edf96` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-a0989611e3d250a7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-a29eea908d9618e2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-a64955967822b601` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-af9b9fa1184c9e92` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-b3c02be5a710e59d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-b80f63e08f01f5e4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-c26d1750d8403c5b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-c7b8c1334f75146c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-c98ae2ccd8d7f9f2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-c9f9e49a93037f4a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-cf476f81bbac9184` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-d05bf50aa9dcc849` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-d72f430d8f42bba9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-ddeecd7cd7f4894b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-dfca884df0e26bf3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-e0ea48514015c474` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-e41a6fd6cfb58de0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-e9c383fba185f004` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-ee1daafa0a8eace0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-demo-f98216b949bca699` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-worker-02eebd209839208d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-worker-613b31feb5f49d3a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-worker-cb71b48ac00acced` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-host-worker-f3560154c36904a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-http-651dc30bb74f7949` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-http-client-d5ea7bb6af2bca91` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-http-client-e7b5514e546ef3d0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-http-d7fa7fbcf2d3269b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-http-fb3ef78d22421995` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-identity-0eaf45b521316dcb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-identity-14f5996890d1ba2a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-identity-8f194512367742de` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-integrity-25f9bba81d23ca59` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-integrity-2948ea46c44ef629` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-integrity-56682b80b756e5fa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-integrity-68c543ae577a532a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-integrity-b47191047a11fd9a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-jobs-269a6d76d906d7c1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-jobs-2cb2e1748e8de3ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-jobs-53c4a949546a0fa8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-jobs-5654a6cb768ad224` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-lifecycle-24e11a6fff4a3a12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-lifecycle-7fe2db7725386eb3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-lifecycle-f8d6543aa4cb08cd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-logging-79ba876b99ebed55` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-logging-8a3d90da18866061` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-logging-d5a3b793227b5064` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-mcp-727effcde00b47a7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-mcp-b6cb06757a1fe109` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-metrics-3a988a2e42acba9c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-metrics-4e4b19379cb4552e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-metrics-f0ddb7eee34f96cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-module-marker-45f4eb7719ddc6ac` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-module-marker-dec5c335b16f6ed9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-notifications-2b8e0f6f1c6a5f0e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-notifications-6ec3332682d761cb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-notifications-a0adbb6aa2c5c512` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-ownership-0c63f01c7383faaa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-ownership-b5f0cadb1f2cb69c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-pipeline-668014d374486222` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-pipeline-a9f51d138585cd81` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-pipeline-da6313850eabcd3b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-policies-28edd5c71888cefd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-policies-4c06777c4922432d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-policies-6e5bc0d717468186` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-query-88b78537976fdc55` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-query-9c7a966885ccfdb7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-query-a5d16b4b11b9ca5d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-query-b0375280ecbf52c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-query-ecd06ef6fc6b8e38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-realtime-09620ede24732d3a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-realtime-4a0e1d741407d16b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-realtime-70d9cb4dc935edfa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-registry-7baf4333357a8782` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-registry-d10f96a81a707e6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-registry-dd427e034d3d27eb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-appointments-0f1c8dbe2b4d4901` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-appointments-89613004eadb1766` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-appointments-d04605177737a38d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-appointments-e8069eff87d50171` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-appointments-f694b93e03405392` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-consents-62a37ac6e36ffe16` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-consents-7fefe068d461d87c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-consents-dfbd7baf3e09b138` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-consents-e1b798301968493d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-oauth2-34406155be3898a8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-oauth2-4816edefe94f3f1d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-oauth2-8d0b609cf07e006c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-orders-3dcece0b44e38474` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-orders-4e82051726ef1b1a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-orders-5f070dee9a059308` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-orders-6ea59666f5482189` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-repo-orders-fd20939d3553721c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-control-2fd7b271c9c3886c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-runtime-control-3795097485da9e47` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-control-3b65bb882e422d8c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-runtime-control-450d261261ac992d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-runtime-control-5ca0ff3ed96dd831` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-control-c1c8bb2c36371e20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-control-d943c86afb074569` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-data-plane-c7cef430bbfbaa93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-data-plane-e9c8adfca76c4d73` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-runtime-data-plane-f04c96551b121140` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scheduler-3f222c75664d41dc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scheduler-5e0c308ecaa4a0fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scheduler-e25d16801b986332` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scopes-10cd46248c9b32ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scopes-4331e644ac958c2e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-scopes-9062b19a1924da23` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sdk-02a0fc9ba8cc63ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sdk-ef76972ff9e1a68c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sdk-f0e3c8952dc7f1e7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-search-151f52b596ae2d32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-search-89db9256a51c30b8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sessions-2b7822bceb821ed5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sessions-52727aa0f09c7b65` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-sessions-71ef9ba0113f4abd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-storage-1235af08f2468b48` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-storage-6fa054b101e57530` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-storage-b8e87dfa9557f53a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-telemetry-5a869a23e2704bf1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-telemetry-9b7197b615e09258` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-telemetry-d06d02f263e818b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-templates-537d6c6363362f6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-templates-b41c97c7319508c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tenancy-5e221ef33cee6d60` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tenancy-734464db81965268` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tenancy-c33f0f179af5ccef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-testkit-5e47f623ccf9a005` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-testkit-69000c70d5e297eb` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-testkit-8cf4b2b2bac9bdf0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-testkit-a0ad6030bc7108fa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tokens-0f8c55e2c4c95efd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tokens-26317be7c64efda8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tokens-fdcb1544e1d52316` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tools-5c3fc43d46dde0ad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tools-a43e4b5d6a22c8e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tracing-080551966ede310a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tracing-6b4712c1631e8a0e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-tracing-ea0999c379bb98d3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-transaction-6247118537614587` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-transaction-a20428a2332919df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-transaction-a89d8a7f00d34b1f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-validation-49de565e4e3d6515` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-validation-7d0ea2656cabd3bc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-validation-97b15556df4d24d2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-views-06dcfa48dd069056` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-views-0d88997a31446c3f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-views-79470f5d7fe53178` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-views-9a3ef5b3b9ecd6af` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/keel-views-e2e3f7b0ae050981` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-wasm-1c54dc3f9f4b4abe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-wasm-ab436ac92d5ad64b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-wasm-bc8df363f3b8940a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-wasm-d3eb4ba6af7aa38d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/keel-wasm-fd1f1d4fe77d3a76` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kelson-cli-048d095678a6c4c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kelson-cli-6018285d7ce3eac5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kelson-cli-b00c59c4597593e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kelson-cli-bb59445a97cd35bd` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kelson-cli-d0a3c960ed714759` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kernel-00756e77e37477ad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kernel-1c975db236c11fba` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kernel-1f4e67dddceb9e23` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-203c852c74175497` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-3ab7adbd32abf3d3` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-3c326051eb1e6cf9` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-4054848f4de4a6ed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kernel-64992827c6116bd0` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-87472743286b334b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-a0e76361fe148ef0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/kernel-a8e98fbf325f726e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/kernel-efda5bfdfdb5deb1` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/lazy_static-2a2785db929aba89` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/lazy_static-a1572293c4f6600d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/lazy_static-dbfdf8487d64c28f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/leb128fmt-1881be15ef0f0755` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/leb128fmt-46e3636b23bd7a47` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libc-195098d2ac81300c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libc-2577f0b9fda39589` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libc-3132f14de7fc73ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libc-6120850658c2e9db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libm-0bd5074fff924b44` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libm-20f79402e5a598b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libm-d74edf60525b0680` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/libm-dd27da344431d2e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/linux-raw-sys-403b09732914e156` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/linux-raw-sys-d64a2cf48f06e2b1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/litemap-6afe2d505da0b8f6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/litemap-e4847ac6009f0f0d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/lock_api-52bb83f4168e48fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/lock_api-98dca170be1770a4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/log-78282deaabaa79ba` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/log-913ef0fe8739bba8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/log-f05db966a177f4fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/matchers-7c2491f856416c8b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/matchers-c3598289e859c5ac` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/matchit-3b34c8ffdccf369f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/matchit-f0f6ed0faa54924c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/md-5-1220ca056151c7b0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/md-5-2eb072550ce223f8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/md-5-d667309b4b8cde5f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/memchr-48092a710fb95432` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/memchr-6f546e9e0c7a1db6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/memfd-721c17832ef3876b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/memfd-b04a0268554127b2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/mime-1ead9d6d66567782` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/mime-4726029e3f108f6d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/mio-40cccbf98e09188f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/mio-5cc24855010c3177` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/moka-7a3996beed8d9f08` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/moka-db1d0421705a003b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/multer-27d966d17da50d9f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/multer-615185af08491525` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/multer-a435b9277d14821f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/multer-e2cc6aa67d208fbb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/multiversion_no_op-5b40a270c485adae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/nu-ansi-term-6e0225a4fed952c5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/nu-ansi-term-af20484fd60ecf36` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-5d22aacbb42627b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-dig-103967b361e7c156` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-dig-486d36c80615e8c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-dig-6c206d5c42316bad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-dig-b4de7e546d213f21` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-dig-c6aa55483a25e8e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-bigint-fd1d91eb74b92a86` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-conv-72553d4867bf0d70` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-conv-cd92dfef5745ca5d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-integer-4650c714e535849b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-integer-817bec92f7e6ae30` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-integer-dccf286cfe77ebda` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-iter-16c415d44ae59fd8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-iter-2f46a41124edcda6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-iter-e4e93b89a318862a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-traits-561a7ccaaf00a15a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-traits-b76d4ceafb1d4441` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-traits-ca9541ca2663979a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/num-traits-cc9f0c0848a0f82d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/object-0a1ec52aa48be109` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/object-2a035865baf570e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/object-38645c22e3bc5bea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/object-ac800588a64d65d4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/once_cell-5cb51861de389657` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/once_cell-7021402d59c11780` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/opaque-debug-5832c9ce17d1fe58` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/opaque-debug-5f1404f8aeed93e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking-37a1e648f75195cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking-8b2d24c65dcaa285` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot-41753932ad51f106` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot-4715c2e0c20aedc0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot-8eaee3ce371a288d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot_core-1bde035a7e7fb438` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot_core-27975254dd91c8a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot_core-2bfedfbf7ab1494a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot_core-2d9dcb189af5ebf7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/parking_lot_core-c7d5954e236fbb12` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/password-hash-7de7932a796cfed9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/password-hash-f23d579d68c54727` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pem-rfc7468-31550502b8045d6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pem-rfc7468-49d15119e9d1c2bd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/percent-encoding-9551ec6cf316d64b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/percent-encoding-a98e1bc89279a562` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pin-project-lite-a2fd11d00a707129` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pin-project-lite-c782a9e0c9de6d9f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pkcs1-0c6daf0b92f374b7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pkcs1-364c6273232bfe5b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pkcs8-9bafdf477758e76c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pkcs8-c705028b14a52cda` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/platform-services-05edc36b579de45d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-074b9d28079ee04c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-0d3f3582362bdd21` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-0f3b8260e4c449eb` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-11b2c540f384ebe9` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-11e2adbbd05d122e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-1381f8f441c6701c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-142cfc0adc21b6b9` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-14fa5312581a0143` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-15492a5b6c964191` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-1b89a87f80120a41` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-237f8c6dfa8870aa` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-27686a3e93c400d1` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-30843f97618417ac` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-3250e5e94e088198` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-32a75e7c7d6c26f8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-3570b5f9bc6d6b54` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/platform-services-3b6d6d572828bef7` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-3e70da0f8f8d7273` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-3f804f1f8d0e649e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-4fb8c30278ab00d6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-511046e08a648259` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-660fe3a72b954aa2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-66aefaeb4f95d6d2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-750017ef474284cc` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-7737dc83ef5aed8f` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-82dc4eff9d94aa9e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-8456f7116273d3bf` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-89517eb1116f83e3` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-8aca1d654a393276` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-8cfe1e1d37749cfe` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-92bf0909df533866` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-98fa9d41e3adafaa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/platform-services-9a2bba10e4292df4` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-9d2889487c3dd2e4` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-9fa20748566142d2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-a3b0221ae6027027` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-a6150e668812fbed` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-ad1d3116448ba2ed` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-b2cd50e903f459ab` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-b8663e4b5b27bf5b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-b940b847d9d4106a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-bd171fb94db5b520` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-c285ddb3a54c4fff` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-c2a6f6cd40f77fb8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-c3720eeffc2814f2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-c5f9916c44d7a3cd` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-c71bd48af060e78b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-d0347492f5adc75e` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-d2721bb001009d64` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-d4ccb63e252b213f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/platform-services-e3c98da325d31d91` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-e602cb56ceb0461c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-e73d9c4befd57581` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/platform-services-ed9c8a0125a7cd20` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-ee83e33daf46fb1b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-f76d2f22d6f02457` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-fa9d8bd476577dbb` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/platform-services-fbb98c03a30fc2ae` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/polyval-538a4c29d2fce78b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/polyval-b1832ee5c5f35828` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/portable-atomic-34b83461749a5d59` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/portable-atomic-39d77fe1fa5ccc1b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/portable-atomic-c2edf45937ad78c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/portable-atomic-e41874a9102fbfa1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/postcard-a09282d0f0b22ae0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/postcard-c254b0c40f914757` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/potential_utf-6e77fcd8b5204f0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/potential_utf-c460b6aaa133d002` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/powerfmt-191f2ff05b4359aa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/powerfmt-dc6c2ef6967bb5f0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ppv-lite86-66a65caf3e7c366e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ppv-lite86-e00bb48754c8cf91` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/proc-macro2-2573c04f305df5c7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/proc-macro2-692d4d07c6531e7e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/proc-macro2-a150447164ca6220` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pulley-interpreter-4f00692a33fb1eb0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pulley-interpreter-91ea4f7bf1e83a08` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pulley-interpreter-9ef735c3b17ecd0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/pulley-macros-ffd2c76d110c70be` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/quote-03620d94920a0311` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/quote-4159feecddbdc1a3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/quote-66030d2b64db7443` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand-2badd3318b0d7a3b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand-4bf01c128d9faf16` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand-88faf7e7bb63f367` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand-d89ebe1a4da93123` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand-feb430171290cf3e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_chacha-637da8cf12edceb4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_chacha-6dad6a77133ed5f8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_chacha-75f780fb52d0c135` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_chacha-a3f261a060c217c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_core-1f8056bacb6f48f3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_core-962ab9edc3e6a158` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_core-d0ac2a237250bf27` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rand_core-f326c9755e1f41f1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/redis-2d9893f917c278a4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/redis-7b2c3f39f5222f4f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regalloc2-c4df2a397bcfd509` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regalloc2-f55e474babb28349` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-automata-416f1dca1e4d55ab` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-automata-a76ee19361392902` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-b09607c5091e7a20` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-f080edfa13ba9134` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-syntax-d98c16b557141d32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/regex-syntax-f428a924d1cc85f5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-1fa7cb275550c600` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-224645392f6d07b8` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/release-28b40f18de4b624a` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/release-2b123c20c874b0b8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-2f5542f7b2bf66d9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-3b21898f011e3c8f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-3b6805346affe02e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-3bf4a9e6c9407d51` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-47935cd40fb2fd6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-4cc1d6efffea3442` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-57b697667604d092` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-73f11a60cceb9c73` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-9fd13434767eec18` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-b99ac2eb6417334e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-dc86a0c973a38feb` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/release-dea658475fdf493b` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/release-e387e0e84d8b455d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/release-f552e4e08ff5d7e7` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/reqwest-1b470008f8bc969f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/reqwest-3aeafaf506058d3b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ring-026847875837e68f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ring-c223ee0119cc5a81` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ring-dfb9bf4bfe4e5acc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ring-e22a93936b35fc37` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rsa-356f2ef2e45e4cc4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rsa-7e15e1aa3be1bc8d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rsa-84fe73323ce56231` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/runtime-05ca20ec090a258c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/runtime-0df0b2e5dcec4608` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-16161596fe0d17f2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-1c91cff1cb5ab1a2` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-1ee924aafcaeadc9` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-41f85a6204dd5894` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-4bba57e6fd9d18d6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-513b68278de09a8d` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-54a90dca3bbfab57` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-57fc02f8057a70c9` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-6c5757013a5b9268` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-72cbc04c14128381` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/runtime-83ad42ee23e081df` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-85c0d97becc435ac` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-9164606f8070dacf` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-9b3a4ef9a6aa6f17` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/runtime-9f4b021c2971e6a6` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-a60f8d4ed1d4eed7` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-ac4663b8e4f63b50` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-b1a5b60e2fbbd811` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-c88f9aef651920aa` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-cc4944c2be669251` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-d5223f6efc4e8af9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/runtime-dcd197c6c17a2453` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-ec6ab548e6ee5b82` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-f30ebeee72aacd40` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-f3a4b417ae96e347` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/runtime-ff5db25e9018891c` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/rustc-hash-598bf690751d7ebd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustc-hash-5d82c89bb32c5414` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustix-6f5b0d8997cdf917` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustix-a89035861dba0e07` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustix-aa36885109fd8d9d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustix-b21282839d51bb8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-302da6ec6b1f68d4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-67e39f9c09c56e80` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-851e0d14afe79d1e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-9b4487c1e4526fad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-pki-types-b9ed895481f7248c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-pki-types-e2c8c06041fb1069` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-webpki-67ae46c616348c38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustls-webpki-9e699d5fa243dc5c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustversion-46d4207019b56684` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustversion-5be96c75645a51bd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/rustversion-5f9e8214d5692b03` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ryu-6b85edff952c7af0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/ryu-a8b51481bac73fdc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/scopeguard-d90e777cde6b9f91` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/scopeguard-fd85124784deae84` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/semver-dd6e32538d974b09` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/semver-e4d4200aac306dd4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde-45aaa51bf9d7086b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde-8acb1777fa1532b1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde-92d64c2aa3ec0a93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde-c4f6b834745ae302` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde-dd6778e07d6a07d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-1ab6eefb95794fd1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-2b12effa36c96018` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-484258c821dc75ef` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-a491ce06dba6bbbc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-b401d2abab6f7967` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-d34bd8fdc36b2b64` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_core-f5d7361e0cdc61f7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_derive-33f32c8cc6ce8198` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_json-59ce41c76949b700` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_json-63188e0a1555e282` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_json-a2fea6976875996e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_json-ab2049ad9122936b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_json-d4f4aea7c171ab93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_path_to_error-44502a0103315d4d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_path_to_error-bc0bc042ab5356af` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_spanned-56c2a0f3939b6a8b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_spanned-8098190f8099c495` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_urlencoded-bbc168be7e19a235` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/serde_urlencoded-db0617bd5336811a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha1-81113e86bc3ca731` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha1-ba9aeea58976a597` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha1-f23651221b086a6f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha1_smol-abcceed30de1a5e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha1_smol-c2386a94c8b47d24` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha2-3e91f40bb933aedd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha2-41a80b483f978ea8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sha2-ccc10a40a4691ac6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sharded-slab-b802c6bc5b784a63` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sharded-slab-f93b186773de8e2c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/shlex-09e1a0dda31b7867` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/signal-hook-registry-63abf7ffe8bb1a2b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/signal-hook-registry-9a2377cfd0068385` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/signature-10acb41ff90116a1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/signature-28323a6f6b266e32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/signature-f3445731d1b04f60` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/simdutf8-e9013b50d6929e3e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/simdutf8-f33e7dff6362579c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/slab-9027b3f86005f087` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/slab-ce799188f28961a4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/smallvec-55931890a5c48f1a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/smallvec-5e4f31a0191eb8bb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/smallvec-e16d6c093d3f6940` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/socket2-7c63777c9bd9ec9e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/socket2-f9b4e503b3d950b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/spin-2786fd78dd19e995` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/spin-6a0ff3ec4c4cb44f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/spin-a9eae379bbb374f9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/spki-1666b43f2bd59a38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/spki-16a20ccac7a150e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-core-1deb1cf42d2a56ca` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-core-6051ca5342a879ff` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-core-aaf42547ef0778a7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-d63d76a6028c3652` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-da6e8585764d53bd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-macros-95c5a73920956976` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-macros-core-f70884f057f52858` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-mysql-599edbd3ecfe5dc2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-mysql-6cb5591096bb50ce` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-mysql-eee3ebd9a6cc7d5a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-postgres-135f9f2df14b4d5d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-postgres-67db2ce2e79e98b5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sqlx-postgres-fc1ad5761e556ff0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/stable_deref_trait-54e424f7ff4089bf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/stable_deref_trait-c9098736ea4141c6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/stringprep-43a2630a322582df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/stringprep-d8653402c1adbd38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/strsim-d8c208ca538dd521` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/subtle-0bc4b4bc54121152` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/subtle-cbe616a60a997c97` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/syn-470408b85287bf48` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/syn-9f4abe0221094030` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sync_wrapper-5a3403a95d80e0a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/sync_wrapper-90a42bc636bd92e6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/synstructure-9e88682fe1cfe2ed` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tagptr-88325f2709559317` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tagptr-dde07b3a1714e70d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/target-lexicon-602b657b2ae55ac5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/target-lexicon-841d7fd86bcd7102` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/target-lexicon-afff2aa7e322b47f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/target-lexicon-da7879fecd7ff517` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/termcolor-0c4e30375c3014e6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/termcolor-452700bb26b7d88b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/testkit-14b5cc6777738cf7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/testkit-1ca134c9d6b22003` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/testkit-471f348c28217b92` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/testkit-4946b38bd5eb53cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/testkit-76d7acbba5f72145` | BLOCKED | test_or_fixture_path |
| `target/debug/.fingerprint/thiserror-2b58396d35bbe9e9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thiserror-42db828437d712d1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thiserror-5893be8786bcad33` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thiserror-9d1ede3ecef02fc7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thiserror-impl-3b2038d11200b03b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thread_local-01bc2f6b89d14736` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/thread_local-e6a583df7ccb7c69` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-3b011b96cb0f5251` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-7050addeac23d94a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-c9182a636a83e0cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-core-a1d4c3f8c974bf6a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-core-d21a204b449f2990` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/time-macros-7440320ab2653722` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tinystr-5ec96f0d9768aee3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tinystr-cda06a16d86ad6c2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tinyvec-3c516900a39d437c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tinyvec-3e5f123dd13c842d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-2e3ff016d88ded93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-39c53be5fcba951e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-f1f9fbe50eeddf1c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-macros-60c96843cbb457a6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-rustls-3c6207ecb0b2b969` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-rustls-643964aebadebf1f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-stream-9bc5dd0700c5f4a4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-stream-b7f96cc3eddd5278` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-stream-fbb2dc6fbe9b69a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-tungstenite-02961639b607b2d9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-tungstenite-be4b8b7f3085c52e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-util-c18485aa4a8a77fb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tokio-util-d7894a33c1386d5d` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml-3d470c9d181776d5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml-b86de3ebb30391b3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_datetime-b4ada7ada302dffc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_datetime-cd2337da0fd7e0cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_edit-7db97811658f1dd5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_edit-e40663c659075b8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_write-00f15ba01dbb3aa2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/toml_write-73d49e0fceb037ec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-59c146ed53738aea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-ee28ae6a06ea8be7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-http-41b7948b7c1a9a87` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-http-71615d1bce4b51c4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-http-c6672ab858ade17e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-http-ca2768afb42e37fb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-layer-e1a99a34db307fcb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-layer-ed2501fb210560cc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-service-50c06e2481a079fe` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tower-service-b00511a134ffa82b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-125603de58b28fa4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-5f3bbabaa5768663` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-attributes-f0bdef4f5ee386d3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-b30590ad30d7f1fd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-core-5fb0e60cc5f06fe4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-core-70233072fb0d50a6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-core-e4cff00766c82788` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-log-004de012a7a2f82f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-log-611d0aea0a27a43f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-serde-6fb1add9ddabbd28` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-serde-80592e3c0057685c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-subscriber-e385e6ace37280b4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tracing-subscriber-f042a5fabaf37c0c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/try-lock-706ade2abe2488ab` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/try-lock-f0424d5760cabe2b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tungstenite-1478bef8ecf63536` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/tungstenite-2820ac9df8bae9af` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/typenum-4e23f6727e84768e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/typenum-f5bd1ceb58a937e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-bidi-bb71b2d64e979032` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-bidi-d080673e0d876bf7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-ident-6715dff4fb368494` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-normalization-2a449a56be6cf3a2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-normalization-4eb7042cbca9c637` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-properties-3b0a8adea31f753e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-properties-b4c30500e34282ec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-width-1ec7799d1357c2e1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/unicode-width-d9776ea68a27f122` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/universal-hash-5d29c7f0c63764f0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/universal-hash-7bb2559590e3e0fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/untrusted-c3a0036c44c65c82` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/untrusted-e7e8897476a8715c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/url-4a932cd32b18d672` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/url-4d4cac4cc13daa72` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/url-7a0e210cfcc875f8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf-8-3e4deb24481b8047` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf-8-d1d8755a025ca339` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf8_iter-548cf8591e5153f9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf8_iter-edc5dfb36065479f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf8parse-c883d2fa958398e5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf_types-77ba6d0db72d2e05` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/utf_types-c1d6a9ea1ed317c4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/uuid-5e4a00477f89890c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/uuid-77bd4f682181eee0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/uuid-a4488e0771558a55` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/version_check-49171eaab68f862e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/want-3ab757c12751d554` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/want-8f20f19c4bb69686` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-0c283bb19521039a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-12421fe70a2b4318` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-1b978664b4521a4c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-7f1b3463a48742d5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-d1d7835a406c2b13` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasm-encoder-f6a2d60311aadfbf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmparser-1cd25324a35e418f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmparser-2d6a3e43d0eb8012` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmparser-2eb80ae6ba823616` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmparser-af0daecff0d28340` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmprinter-9a0439b5bcb47f58` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmprinter-a0be712d778db00a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-3bf71e84ccd22f7c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-92fb634c532a2321` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-adfe9f91cb38de25` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-environ-10f879cdc05571c2` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-environ-d2e23d78691ebd14` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-f04db2c4296e3d9a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-asm-macros-97b50ae1f1b2bb38` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-asm-macros-eff616c71fceefc7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-cranelift-6d37371d136c3dec` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-cranelift-9ba638d45bc3ec1b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-jit-icache-coherence-72ffa29befab0b15` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-jit-icache-coherence-b8ac980b9287bfb8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-math-71ab4b82860a3130` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-math-db265176300af10f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-slab-2a75e042f34a65cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-slab-a1157b31396f6e42` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-unwinder-14c6316707c2791e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-unwinder-364f7be91ce9d647` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-unwinder-70932fea7a5cffb3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-unwinder-abe82d8ab611c263` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wasmtime-internal-versioned-export-macros-53265fff78896b89` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wast-0f352d4d607874a8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wast-bcf51b0bb3136130` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wat-234b918aa065f3ad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/wat-77b47f51df2dd9d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/webpki-roots-16185e27f7890a56` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/webpki-roots-28586efe0b44fb94` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/webpki-roots-3b39329f21c4a821` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/webpki-roots-6eff7677d56afe4f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/whoami-523b39594d0391df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/whoami-b5899700ee74b9cf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/winnow-a411430d30dd877a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/winnow-e10a16aed8e156cd` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/writeable-26818881c0da41ca` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/writeable-72e3dcac60084b52` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/xtask-c9580f2776931de1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/xtask-ffd1c923e9947c5e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/yoke-0987b0c382e52eb1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/yoke-d2673d1274835e95` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/yoke-derive-3eb7d2dc418aaeaa` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerocopy-5f43252140cea222` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerocopy-b749b12c03213d25` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerocopy-c74974ec5108b356` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerocopy-f95347a7e8e597bb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerofrom-c2ed26b348d9e45c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerofrom-c7c6a14015dc9206` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerofrom-derive-e511d67e9048c58a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zeroize-6111c0426fc1a0d0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zeroize-d9194890f82e93e9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerotrie-bb4598b186714604` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerotrie-eb36a6fec2a5652f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerovec-b4d1250f6ddce8a0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerovec-cb72f55f569717fc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zerovec-derive-16659c0cc6545715` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zmij-2a8accd8d87b625b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zmij-6e6b3d5d937fffa7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zmij-a0d12d2996764065` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/.fingerprint/zmij-d2215435f1ee05c3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/anyhow-381aee7467e80e8e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/anyhow-9cc894e430d9ab7b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-assembler-x64-6635b8ac2bbe3afd` | BLOCKED | static_reference_evidence |
| `target/debug/build/cranelift-assembler-x64-e1bea2ac89b20d49` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-codegen-5c1c0610894f8401` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-codegen-addf8b573ac4a5ae` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-isle-28f515afda5b1dea` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-isle-d10cf1d8cbad9577` | BLOCKED | test_or_fixture_path |
| `target/debug/build/crc32fast-69fc9c47b18aea32` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crc32fast-acda8b63e80e29b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-epoch-10ae771644ec5983` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-epoch-b72c49c8218b833e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-647a644f8f7eadc1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-9d5dd57a64634b3f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-c04d94186ad5988c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-c151f53851466cbb` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/encoding_rs-6a88bf60c6955512` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/encoding_rs-ddf325765639a77b` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/generic-array-8ca94f3b1184fbd1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/generic-array-d0cf2c0e394e06df` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-01bbadfba34eef44` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-22399f75fdcc1702` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-2fd1ad581777f016` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-ca14ebd74121b723` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/httparse-382f71a69fd02231` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/httparse-9e22d89c474fbc31` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_normalizer_data-52e5c75aa7016ec3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_normalizer_data-a6987fcd93988f3c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_properties_data-04f4bc40284d1992` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_properties_data-7bdd6283016df5b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libc-2577f0b9fda39589` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libc-6120850658c2e9db` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libm-20f79402e5a598b9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libm-d74edf60525b0680` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/multer-615185af08491525` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/multer-a435b9277d14821f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-bigint-dig-486d36c80615e8c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-bigint-dig-6c206d5c42316bad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-traits-b76d4ceafb1d4441` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-traits-ca9541ca2663979a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/object-0a1ec52aa48be109` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/object-2a035865baf570e0` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/parking_lot_core-1bde035a7e7fb438` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/parking_lot_core-2bfedfbf7ab1494a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/portable-atomic-c2edf45937ad78c8` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/portable-atomic-e41874a9102fbfa1` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/proc-macro2-2573c04f305df5c7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/proc-macro2-a150447164ca6220` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/quote-03620d94920a0311` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/quote-66030d2b64db7443` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/ring-026847875837e68f` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/ring-dfb9bf4bfe4e5acc` | BLOCKED | test_or_fixture_path |
| `target/debug/build/rustix-6f5b0d8997cdf917` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustix-b21282839d51bb8a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustls-302da6ec6b1f68d4` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustls-9b4487c1e4526fad` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustversion-46d4207019b56684` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustversion-5f9e8214d5692b03` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde-c4f6b834745ae302` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde-dd6778e07d6a07d6` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-2b12effa36c96018` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-a491ce06dba6bbbc` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-b401d2abab6f7967` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-d34bd8fdc36b2b64` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_json-a2fea6976875996e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_json-d4f4aea7c171ab93` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/target-lexicon-602b657b2ae55ac5` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/target-lexicon-da7879fecd7ff517` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/thiserror-2b58396d35bbe9e9` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/thiserror-5893be8786bcad33` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasm-encoder-12421fe70a2b4318` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasm-encoder-f6a2d60311aadfbf` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmparser-2d6a3e43d0eb8012` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmparser-af0daecff0d28340` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-3bf71e84ccd22f7c` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-f04db2c4296e3d9a` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-internal-unwinder-14c6316707c2791e` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-internal-unwinder-abe82d8ab611c263` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zerocopy-5f43252140cea222` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zerocopy-b749b12c03213d25` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zmij-6e6b3d5d937fffa7` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zmij-d2215435f1ee05c3` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/anyhow-9cc894e430d9ab7b/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-assembler-x64-6635b8ac2bbe3afd/out` | BLOCKED | static_reference_evidence |
| `target/debug/build/cranelift-codegen-addf8b573ac4a5ae/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/cranelift-isle-d10cf1d8cbad9577/out` | BLOCKED | test_or_fixture_path |
| `target/debug/build/crc32fast-acda8b63e80e29b9/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-epoch-b72c49c8218b833e/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-c04d94186ad5988c/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/crossbeam-utils-c151f53851466cbb/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/encoding_rs-6a88bf60c6955512/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/generic-array-d0cf2c0e394e06df/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-22399f75fdcc1702/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/getrandom-2fd1ad581777f016/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/httparse-9e22d89c474fbc31/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_normalizer_data-52e5c75aa7016ec3/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/icu_properties_data-7bdd6283016df5b9/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libc-6120850658c2e9db/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/libm-d74edf60525b0680/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/multer-615185af08491525/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-bigint-dig-6c206d5c42316bad/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/num-traits-b76d4ceafb1d4441/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/object-0a1ec52aa48be109/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/parking_lot_core-2bfedfbf7ab1494a/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/portable-atomic-e41874a9102fbfa1/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/proc-macro2-2573c04f305df5c7/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/quote-03620d94920a0311/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/ring-dfb9bf4bfe4e5acc/out` | BLOCKED | test_or_fixture_path |
| `target/debug/build/rustix-6f5b0d8997cdf917/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustls-9b4487c1e4526fad/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/rustversion-5f9e8214d5692b03/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde-c4f6b834745ae302/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-2b12effa36c96018/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_core-d34bd8fdc36b2b64/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/serde_json-d4f4aea7c171ab93/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/target-lexicon-602b657b2ae55ac5/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/thiserror-5893be8786bcad33/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasm-encoder-f6a2d60311aadfbf/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmparser-2d6a3e43d0eb8012/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-f04db2c4296e3d9a/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/wasmtime-internal-unwinder-14c6316707c2791e/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zerocopy-b749b12c03213d25/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `target/debug/build/zmij-d2215435f1ee05c3/out` | REQUIRES_EXTERNAL_QUALIFICATION | No static blocker; external qualification still required |
| `tests/compatibility` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tests/end-to-end` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tests/failure-injection` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tests/integration` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tests/upgrade` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tooling/keel-console` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `tooling/keel-module-marker` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, git_history_activity |
| `tooling/keel-templates` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tooling/keel-testkit` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tooling/kelson-cli` | BLOCKED | tracked_files_present, cargo_package_root, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tooling/keel-console/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-module-marker/artifact` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-module-marker/src` | BLOCKED | tracked_files_present, git_history_activity |
| `tooling/keel-templates/project-template` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tooling/keel-templates/project-template/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template/e2e` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `tooling/keel-templates/starter-template/resources` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template/web` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template/resources/views` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-templates/starter-template/resources/views/errors` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-testkit/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/keel-testkit/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tooling/kelson-cli/src` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `tooling/kelson-cli/tests` | BLOCKED | tracked_files_present, test_or_fixture_path, git_history_activity |
| `tools/analyzers` | BLOCKED | tracked_files_present, git_history_activity |
| `tools/benchmarks` | BLOCKED | tracked_files_present, git_history_activity |
| `tools/ci` | BLOCKED | tracked_files_present, git_history_activity |
| `tools/generators` | BLOCKED | tracked_files_present, git_history_activity |
| `tools/validators` | BLOCKED | tracked_files_present, git_history_activity |
| `trust/examples` | BLOCKED | tracked_files_present, git_history_activity |
| `xtask/src` | BLOCKED | tracked_files_present, static_reference_evidence, test_or_fixture_path, git_history_activity |
| `your-app/apps` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `your-app/modules` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `your-app/apps/api` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `your-app/apps/api/src` | BLOCKED | tracked_files_present, git_history_activity |
| `your-app/modules/patients` | BLOCKED | tracked_files_present, static_reference_evidence, git_history_activity |
| `your-app/modules/patients/src` | BLOCKED | tracked_files_present, git_history_activity |

## Unified framework architecture model

The model inventories repository, directory, file, package and source-symbol nodes; inferred dependency and object-model relations; bounded-context classifications; and SDLC artifact-presence signals.

### SDLC evidence inventory

| Stage | Artifact evidence | Status |
|---|---:|---|
| requirements_and_product_definition | 30 | evidence_present |
| architecture_and_design | 69 | evidence_present |
| implementation_and_build | 1249 | evidence_present |
| verification_and_validation | 1942 | evidence_present |
| security_and_compliance | 242 | evidence_present |
| release_and_supply_chain | 235 | evidence_present |
| deployment_and_configuration | 103 | evidence_present |
| operations_and_reliability | 113 | evidence_present |
| maintenance_and_evolution | 367 | evidence_present |

### Object model semantics

Rust trait supertraits, trait implementations and inherent impls are represented separately; they are not class inheritance. Class/interface inheritance and polymorphism markers in other languages are static signals, not compiler-verified behavior.

Architecture boundary output includes a layer dependency matrix, candidate inward/outward dependency violations and strongly connected components from explicit evidence edges. Treat these as review leads, not automatic refactor instructions.

KF/P milestone identifiers, textual security-control claims and qualification-artifact signals are retained as first-class traceability nodes. These are references and signals, not proof that a milestone is complete or a security guarantee is enforced.

## Required external qualification

No directory is safe to delete based on this report alone. Each candidate needs owner approval, complete dependency closure, all target/feature/platform builds, unit/integration/E2E/contract tests, installer and release validation, runtime plugin/WASM/dynamic-loader validation, DB/RLS regression, no-rebuild activation/restart/crash-recovery tests, downstream consumer review, and a separate reversible Git change.

## Interpretation limits

- Git history indicates prior activity, not current reachability; no history does not prove unused.
- Cargo metadata is a workspace snapshot and does not prove every feature/target/platform combination.
- Rust module and textual reference edges are heuristics; macros, proc macros, generated code, cfg, aliases, env vars and runtime discovery can be missed.
- CI/test path inventory does not prove tests execute or cover the candidate.
- Installer payloads, external repositories, downstream consumers and production runtime state require separate evidence.
- `REQUIRES_EXTERNAL_QUALIFICATION` is emphatically not `DELETE_APPROVED`.
