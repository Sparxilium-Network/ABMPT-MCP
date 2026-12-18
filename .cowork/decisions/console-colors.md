# GUI 主控台保留顏色

2026-12-18。ABMPT-GUI session 轉達使用者的同意：「要，兩邊一起改」，回答的是服務端與 GUI 是否要一起修改，讓主控台保留顏色。

## 做法
- 伺服器改用 `-Dterminal.ansi=true` 啟動（原本是 false）。TerminalConsoleAppender 在 jline 關閉時，靠這個屬性決定是否輸出 ANSI，所以 stdout 雖然是管線也會帶顏色。
- `ProcHandle::recent` 改存原始行，容量從 300 行增加到 1000 行。`tail` 回傳去色後的行；新增的 `tail_raw` 保留顏色。開機偵測、`boot_lines`、統計、`instance_start` 回報的錯誤都還是用去色後的文字。
- `logs_tail` 與 `console_command` 新增選填參數 `colors`，預設 false，AI 看到的輸出和以前完全一樣。
  - `logs_tail` 在 `colors=true` 且實例執行中時，改從即時輸出讀取，第一行為 `# console: …`；其他情況照常讀 latest.log。latest.log 沒有顏色，因為伺服器寫檔時會去掉。
  - `console_command` 在 `colors=true` 時，RCON 回覆保留 `§` 顏色碼。
- `logs::Entry` 在 `text` 之外另存 `raw`，篩選與等級判斷用 `text`，輸出時依 `colors` 選擇其中一個。

## 實測
- 在 Windows 直接以相同參數跑 Paper 26.4.1（ALPHA，只是用來測試）、Folia 26.3、Velocity 4.4.1：stdout 有 ANSI，latest.log 都沒有 ESC。
- 實際用到的序列：`ESC[33;1m`（WARN）、`ESC[31;1m`（ERROR）、`ESC[38;5;9m`、`ESC[0m`，以及不帶參數的重設 `ESC[m`。
  - 等級顏色的重設 `ESC[m` 會出現在**下一行的開頭**，所以 GUI 要逐行獨立解讀顏色，每行開頭先重設。
- 在本機起服務（純 HTTP、暫存資料夾、Paper）走完整流程：
  - `logs_tail` 不帶 colors 時沒有 ESC，帶了就有，第一行是 `# console:`。
  - 關機後帶 colors 會改讀 latest.log。
  - `console_command list` 正常，`instance_start` 開機偵測正常，`instance_stop` 結束碼為 0。
  - 測試後已停止服務。
