# CareerCraft Windows release build

Build date: 2026-07-20. Target: Windows x64, Tauri 2 system WebView2, NSIS current-user installer.

## Reproducible build

From `tauri_app`:

```powershell
npm.cmd run build
$env:CARGO_TARGET_DIR="$PWD\src-tauri\target-final"
npx.cmd tauri build --features desktop
```

The dedicated Cargo target directory prevents release linking from blocking the normal test target. The first NSIS build downloads Tauri's pinned NSIS 3.11 package and `nsis_tauri_utils` DLL from official GitHub Releases; subsequent builds reuse the verified cache.

## Verified artifacts

| Artifact | Size | SHA-256 |
|---|---:|---|
| `release/CareerCraft-Setup-0.1.0-x64.exe` | 3,827,503 bytes (3.65 MiB) | `CD73AD499B95EF178AA82A23EFAF485F7341C876FCDEEFD7B2D18E8A7444EC46` |

Both artifacts are currently unsigned (`Authenticode: NotSigned`). Public distribution requires an Authenticode certificate and CI signing step; signing will change the hashes above.

## Gates completed

- `cargo test --all-targets --offline`: 105/105 passed.
- `cargo llvm-cov --lib --summary-only`: 86.73% line coverage.
- `cargo check --features desktop --offline`: passed.
- Frontend: 39/39 tests passed; 100% statement/line and 88.75% branch coverage.
- `npm.cmd run build`: TypeScript and Vite production build passed twice.
- `npx.cmd tauri build --features desktop`: application and NSIS bundle passed.
- Windows resource manifest contains `Microsoft.Windows.Common-Controls` `6.0.0.0`; this prevents the `TaskDialogIndirect` loader error.
- Silent NSIS install, uninstall, and reinstall returned exit code 0.
- Uninstall preserved `%USERPROFILE%\.careercraft\career.db` byte-for-byte.
- Installed application opened a responsive `CareerCraft` window with a nonzero native window handle.
- Existing 9-table database migrated to schema 1–4; integrity `ok`, FK errors `0`, and the pre-migration backup was created.

## Cold-start and health smoke

For installed-build acceptance, use a clean Windows 10 and Windows 11 VM:

1. Start a stopwatch immediately before launching CareerCraft from the Start menu.
2. Stop it when the primary window is visible and its first local dashboard state is rendered; record p50/p95 over five cold launches after reboot. Target: <=2 seconds on the release reference machine.
3. From the WebView test harness call Tauri command `health`; require `{ "success": true, "data": { "healthy": true, "service": "careercraft-core" } }`.
4. Call `version`; require `0.1.0`.
5. Verify `%USERPROFILE%\.careercraft\career.db` opens, migrations 1/2/3/4 are recorded, and offline persona/experience CRUD works.
6. Close the window and verify the process exits. Reopen from the installed shortcut, then uninstall and confirm user data follows the documented retention policy.

The local interactive smoke proves primary-window creation. Cold-start p50/p95, WebView2 missing/damaged scenarios, SmartScreen, and Defender must still be run against the signed installer on clean VMs.
