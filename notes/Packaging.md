# Windows x64 packaging

Use Rust 1.93 or compatible with the Windows SDK and an x64 linker. The GNU toolchain also requires windres on PATH or in WINDRES. The build script creates the multi-size icon for Explorer and the app window.

Close the launchers and run these commands at the repository root in PowerShell.

```powershell
cargo test --locked --release
.\package.ps1
.\bundle.ps1
```

The package script locates the WebView2 x64 loader from the locked dependency and checks its pinned hash. The bundle script writes a manager ZIP and a player-only ZIP under dist from an explicit file list. Both use the same executable. The Battlefront Play filename selects player-only mode. No profile is published.

## Releasing

Bump the Cargo version and lockfile together. Rebuild with local compiler paths remapped before publishing. Tag a stable release as vMAJOR.MINOR.PATCH and attach **Battlefront-Command-Windows-x64.zip** and **Battlefront-Play-Windows-x64.zip**. Keep the manager executable and DLL at the root of the first archive. The updater uses Windows PowerShell and the public GitHub Releases API. It rejects missing digests, unstable tags, downgrades, unexpected archives and loader changes.

After publishing, verify that the updater retrieves the release and extracts the exact local binary without replacing the app.

```powershell
cargo test --release --locked public_release -- --ignored --nocapture
```
