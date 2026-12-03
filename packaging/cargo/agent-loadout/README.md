# agent-loadout is now Surjection

Loadout was renamed to **Surjection**. Install it with:

```
cargo install surjection
```

Its command is `surject`. This last release of `agent-loadout` only installs
the old `loadout` command, which forwards every argument to `surject`, so
client entries and scripts written by Loadout 1.0.x keep working. Your data
moves over the first time `surject` runs.

- Website and docs: https://surject.dev/
- Source: https://github.com/DailenG/surjection
