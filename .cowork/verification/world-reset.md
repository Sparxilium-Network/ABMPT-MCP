# world_reset 測試

日期：2026-11-20。使用者要求「實作 world_reset，備份先不用」。

## 發現
- `reference-only/folia-26.3-26.jar` 產生的世界是 26.x 新格式：只有 `world/`，三個維度在 `world/dimensions/minecraft/{overworld,the_nether,the_end}`，沒有 `world_nether`／`world_the_end`。
- 每個維度資料夾有 `data/minecraft/world_gen_settings.dat`。維度資料夾存在但缺這個檔案時，Paper 開機會丟 `IllegalStateException` 並當機（第一版實作只保留 `paper-world.yml` 時發生）。
- Paper 載入時會改寫 `paper-world.yml`，自訂註解不會保留，設定值會保留。
- 部分重設後的維度不會在開機時預先生成地形，要等玩家進入。

## 結果（真實容器，HTTP 模式，Folia 26.3）
- 尚未有世界時 → 全部列在 missing，layout 為 none（修正前顯示 legacy）。
- `confirm=false`、執行中的實例、部分重設加 seed、不存在的維度名稱 → 都被拒絕。
- 只重設 nether → 保留 world_gen_settings.dat、game_rules.dat、paper-world.yml；開機正常、seed 不變。
- 重設 overworld＋end → 開機正常、seed 不變、`keep_inventory` 遊戲規則保留。
- 只重設 end，`paper-world.yml` 中的 `chunks.auto-save-interval: 1234` 開機後仍在。
- 完整重設加 seed 777 → 整個 `world/` 刪除、`deleted_config` 列出三個 paper-world.yml、`level-seed=777`；開機正常、`seed` 指令回傳 777、遊戲規則回到預設。
- `level-name` 改成 `plugins` → `plugins` 被略過（不像世界資料），沒有刪除任何東西。
- 稽核紀錄有 world_reset 的參數與結果。

未測：舊版三資料夾格式（手邊沒有舊版 Paper jar，只有單元測試）。
