# Hosting on a player PC

The Steam edition can hand a dedicated launch to a different process. Exit code 53 during startup can indicate a handoff. Check Steam for an argument confirmation. The manager waits for a replacement whose executable path, dedicated arguments and both LAN ports match the requested server. It never stops a process by name alone.

For separate hosting, select GOG in Hosting. The manager checks for Galaxy.dll, the core and mission files, and a distinct installation without Steam DLLs. It removes inherited Steam game ID variables from the server environment. Keep the Steam game at the main menu during startup. A player already inside Multiplayer may bind both ports by itself.

A ready indicator means the server process owns UDP 3657 and 3658. To test a full game, join in Battlefront from the host player and another PC and verify that both players can spawn. Use matching game versions and maps. If the LAN browser shows no games, try Find games on the second PC before opening Battlefront.

## Optional integration checks

Use a private LAN. The first check starts a temporary GOG dedicated process and closes it after checking the ports and reconnection. The second requires Steam signed in and the player closed. It starts the player and the selected default server, then leaves the player open. Run each separately.

```powershell
cargo test --locked --release live_gog_server -- --ignored --nocapture
cargo test --locked --release live_pair_smoke_test -- --ignored --nocapture
```
