# GUI 翻譯改為 MISF 式 JSON 與 key

日期：2026-12-08，分支 `feat/gui-i18n-json`。使用者要求「翻譯的文本和方式參考MISF的JSON」。

## 使用者的決定
- 語言選項：保留「跟隨系統／繁體中文／English」三個（MISF 只有兩個、預設繁中），預設仍跟隨系統。
- 文字：只參考 `host.start_description` 這種 key 方式；現有中英文字原封不動，不改成 MISF 的用詞或標點習慣。

## MISF 的做法（`C:\code\MISF-Management-Terminal\app`）
- `locales/zh-tw.json`、`en-us.json`，key 為 `群組.名稱`，具名參數 `{name}`；`include_str!` 內嵌，`OnceLock<BTreeMap>` 快取；找不到時退回 zh-TW，再退回 key。
- Slint global `T { in property <int> language; pure callback lookup(key, language); get(key) }`，Rust 接 `on_lookup`；`language` 是參數，所以改變時文字重新求值。
- 測試：兩邊 key 相同、不為空、參數名稱相同；原始碼中 `t.get("…")`／`T.get("…")` 的 key 都存在。
- MISF 的 Slint 不做參數替換，帶參數的文字都在 Rust 組好。

## ABMPT 的做法與差異
- 242 則文字加上 21 則經由變數傳入的（資訊欄標籤、TPS 圖標題、開機摘要），共 263 個 key，群組如 `list`、`detail`、`console`、`plugins`、`files`、`props`、`confirm`、`create`、`reset`、`delete`、`conn`、`token`、`core`、`prefs`、`about`、`trust`、`ssh`、`window`、`host`、`fact`、`chart`、`action`、`state`、`common`。舊表中已不用的 2 則（`(choose a key)`、`Open Settings (top left) to connect.`）刪除。
- ABMPT 的 `.slint` 有 11 處帶參數（確認視窗、重置／刪除標題等），所以 `T` 多一個 `format(key, [名稱, 值, …])`（`lookup-format` 由 Rust 依名稱替換），與 Rust 的 `trf("key", &[("name", &值)])` 一樣用名稱，翻譯可以調換參數順序。
- 原本 Rust 的 `{}` 依順序填入；轉換時依英文原文的順序給名稱，中文也依原本順序對應，翻譯內容不變。
- 測試多一項反向檢查：每個 key 都有在原始碼中出現（掃描 `"群組.名稱"` 字串，群組取自 catalog）。
- 移除 `gui/lang/`（.po）、`build.rs` 的 bundled translations 與 `select_bundled_translation`；切換語言改為設定兩個視窗的 `T.language`，立即生效。

## 實測發現
- 轉換腳本的 Rust 正規式第 1 組是函式名稱，第一次跑時把 `tr` 當成英文原文而中止（此時 .slint 已轉完，重跑時略過）；修正後另有兩個問題：參數清單後多一個 `]`，以及 `trf` 參數內巢狀的 `tr` 被重複處理，三行手動修正。
- 測試掃描 key 時以 `"` 切開取奇數段，`'"'` 字元常值會讓奇偶錯位，`core.upload_dialog` 被誤判為未使用；改為檢查每一段。`"ssh.rs"`、`"settings.slint"` 這類檔名也排除。

## 驗證
- GUI `cargo test` 23 項（含 `catalogs_match`、`every_key_is_known_and_used`、`formats_in_both_languages`），clippy（含 capture）無警告。
- capture 截圖：中文淺色與英文深色的主視窗與設定各頁文字正確，`about.version` 經 `T.format` 顯示「Version 0.1.0」。
- 未驗證：需要連線才出現的畫面（確認、重置、刪除、建立對話框、狀態列訊息）沒有截圖，只靠單元測試與 key 檢查；執行中切換語言沒有實際操作確認。
