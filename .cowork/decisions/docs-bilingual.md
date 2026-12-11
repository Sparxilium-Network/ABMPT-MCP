# 文件改為英文為主、另有繁體中文版

## 決定（2026-12-12）

- 使用者要求 README 改成 ABMPT-AdvancedDummy 的樣式（置中圖示、標題、「English | 繁體中文」切換），並且「都以英文為主，但做兩份」，中文放在 `docs/zh-tw/`。
- 英文：`README.md`、`docs/*.md`、`assets/README.md`。繁體中文：`README.zh-TW.md`、`docs/zh-tw/*.md`、`assets/README.zh-TW.md`。路徑沿用原檔名，所以 setup.sh、程式註解中指向 `docs/*.md` 的連結仍然有效（現在指向英文版）。
  - 與 AdvancedDummy 的差異：它把中文放在 `docs/X.zh-TW.md`；這裡依使用者指定放在 `docs/zh-tw/`。
- 標題用 repo 名稱 `ABMPT-MCP`，圖示用 `assets/icons/abmpt-256.png`；全名 Agent Based Minecraft Plugin Test（ABMPT）移到第一段。
- 標頭：英文 `> Last modified: YYYY-MM-DD | Base commit: `hash``，中文維持原格式；語言切換列放在標頭下一行（README 在置中區塊內）。
- 錨點：英文文件的章節錨點是英文（例如 `#velocity-networks`、`#java-versions`、`#host-user-access`），中文版維持中文錨點，兩邊各自連到同語言的文件。
- `.cowork/`、`mcp-server-requirements.md` 仍只有中文（內部紀錄與需求來源）。

## 翻譯時順便修正

- 中文 MCP-TOOLS「服務資訊」表格原本是兩欄，`java_install` 那列卻有三欄；改成三欄。
- 中文 GUI.md 寫「兩個視窗的大小」，設定已改成主視窗內的頁面；改為主視窗。
- 中文 PROJECT-DEV.md 的過時內容：沒有 `java.rs`／`fill.rs`、Java 段落仍寫「目前固定使用預設版本」、GUI 段落仍寫兩個視窗與舊的 LogView 捲動規則、`ui/` 沒列 `scroll_bar.slint`；都已更新。

## 驗證

- 以腳本檢查 12 份 README／docs 的所有相對連結與錨點（GitHub 的錨點規則）：0 個問題。
- 沒有在 GitHub 上實際預覽排版。
