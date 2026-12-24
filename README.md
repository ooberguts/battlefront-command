<img src="assets/icon.png" width="80" alt="Battlefront Command compass">

# Battlefront Command

A Windows x64 launcher and LAN server manager for **Star Wars Battlefront (Classic, 2004)**. Play on the host with the Steam edition while a separate GOG install runs the dedicated server. Built with Rust, Bevy App and ECS, Tao and WebView2.

[Download Command for Windows](https://github.com/ooberguts/battlefront-command/releases/latest/download/Battlefront-Command-Windows-x64.zip) · [Download Play for family PCs](https://github.com/ooberguts/battlefront-command/releases/latest/download/Battlefront-Play-Windows-x64.zip) · [Release notes](https://github.com/ooberguts/battlefront-command/releases/latest)

## Start here

1. Extract the whole ZIP to a writable folder. Keep **WebView2Loader.dll** beside each launcher. Install [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) if needed.
2. Open **Battlefront Command.exe**. It starts on **Play**. Use **Game files** to install, locate or verify your licensed Steam game. The app includes no game files.
3. To join a game, check the name on **Play**, launch Battlefront, then choose **Multiplayer → LAN** in the game. The launcher finds names, but the final join happens in Battlefront.

## Host and play on one computer

1. Install the original 2004 game separately from Steam and GOG. Open **Hosting**. It prefers a detected GOG server on first setup. To locate it manually, select **GOG → Browse** and choose the game folder or GameData. The selection is saved. **Server only** can run the GOG copy without starting Steam.
2. Sign in to Steam to play locally. Use **Edit → Family** for team selection, friendly fire off and 16 bots per team. Save the profile, select **Host & Play** and stay at profile selection or the main menu. The server starts about 15 seconds after the Steam player opens. If you already opened Multiplayer, back out first. The LAN browser can occupy the server ports.
3. Wait for **LAN ports open**, then switch back to your player and select **Multiplayer → LAN → Family LAN**, or your configured name. Choose **Rebels** in Galactic Civil War and **Republic** in Clone Wars. Players can still pick the opposing team.
4. Keep the manager open. Use **Hosting → Stop server** to end the match while leaving the player running. If you close the local player, stop the server before using Host & Play again.

**Steam** is also available as the hosting source. It launches the same game in dedicated mode with its own Steam app ID 1058020 set for that process. Steam may show the game running while the server is open. The launcher doesn't use SteamCMD. See [host troubleshooting](notes/Host-and-play.md).

## Family PCs

Copy the entire **Battlefront Family** folder, download Play, or use **Hosting → Export player folder** to include a custom server name. Open **Battlefront Play.exe** on each player PC. The family launcher has no hosting controls.

Use matching game versions and maps on the same private network. Avoid guest Wi-Fi isolation. Check private-network firewall access for Battlefront on UDP 3657 and 3658. The launcher uses UDP 3657 for discovery before the game opens. Open ports alone do not confirm that a remote player can join.

**Game files → Install local map** imports an extracted, trusted map into the Steam player's AddOn folder. It does not install into GOG or modify the built-in server rotation. Use matching content across all PCs.

## Updates

Select **Check for updates** at the bottom of either launcher. This contacts GitHub on demand. A newer stable version requires confirmation. Stop hosting and save any edits first. The launcher checks the Windows ZIP against the size and SHA-256 digest from the GitHub release, compares the loader and replaces only the running launcher. It keeps a versioned backup beside the app. Update each family launcher separately. If the loader changes, use a fresh full ZIP. These community builds are unsigned.

Profiles are stored under `%LOCALAPPDATA%\BattlefrontCommand`. The family launcher also reads `Family LAN.txt` beside its executable.

## Development

See [building and packaging](notes/Packaging.md) for toolchain requirements, tests and release filenames. This is an unofficial utility for owners of the game, unaffiliated with Lucasfilm, Disney, EA, Steam or GOG.

[LAN protocol reference](https://lancommander.app/GameServers/StarWarsBattlefront/) · [Hosting options](https://steamcommunity.com/sharedfiles/filedetails/?id=2086127943)
