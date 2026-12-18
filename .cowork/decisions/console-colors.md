# GUI 主控台保留顏色

2026-12-18。ABMPT-GUI session 轉達使用者的同意：「要，兩邊一起改」，回答的是服務端與 GUI 是否要一起修改，讓主控台保留顏色。

## 做法
- 伺服器改用 `-Dterminal.ansi=true` 啟動（原本是 false），並加上 `-Dnet.kyori.ansi.colorLevel=indexed256`，讓 stdout 雖然是管線也會帶顏色。
  - TerminalConsoleAppender（Velocity、舊版 Paper）在 jline 關閉時，靠 `terminal.ansi` 決定是否輸出 ANSI。
  - Paper／Folia 26.x 改用 Pearl 主控台（`io.papermc.pearl`），顏色等級由 kyori ansi 的 `ColorLevel.compute` 決定。`terminal.ansi` 只能用來關閉顏色；沒有終端機時（容器內）預設為 NONE，只有 `net.kyori.ansi.colorLevel` 能強制開啟。
- `ProcHandle::recent` 改存原始行，容量從 300 行增加到 1000 行。`tail` 回傳去色後的行；新增的 `tail_raw` 保留顏色。開機偵測、`boot_lines`、統計、`instance_start` 回報的錯誤都還是用去色後的文字。
- `logs_tail` 與 `console_command` 新增選填參數 `colors`，預設 false，AI 看到的輸出和以前完全一樣。
  - `logs_tail` 在 `colors=true` 且實例執行中時，改從即時輸出讀取，第一行為 `# console: …`；其他情況照常讀 latest.log。latest.log 沒有顏色，因為伺服器寫檔時會去掉。
  - `console_command` 在 `colors=true` 時，RCON 回覆保留 `§` 顏色碼。
- `logs::Entry` 在 `text` 之外另存 `raw`，篩選與等級判斷用 `text`，輸出時依 `colors` 選擇其中一個。

## 實測
- 第一版只加 `terminal.ansi=true`。在 Windows 的 Git Bash 執行時有顏色，因為 Git Bash 有附著主控台，被判定為終端機。
  - ABMPT-GUI session 以隱藏視窗啟動服務時，WARN 行沒有顏色。
  - Linux 容器（eclipse-temurin:25-jre，`docker run -i`、沒有 TTY）裡的 Paper 26.4.1 也完全沒有 ESC。
  - 查看 Paper 內附的 log4j2.xml 與 Pearl、kyori ansi 的 class 後，加上 `net.kyori.ansi.colorLevel=indexed256`。
- 加上之後，在同一個沒有 TTY 的 Linux 容器測試：
  - Paper 26.4.1：stdout 72 行中 11 行有 ESC。
  - Folia 26.3：105 行中 13 行有 ESC。
  - Velocity 4.4.1：15 行中 2 行有 ESC。
  - 三者的 latest.log 都沒有 ESC，開機的 Done 行也正常。
- 在 Windows 直接以相同參數跑 Paper 26.4.1（ALPHA，只是用來測試）、Folia 26.3、Velocity 4.4.1（只有 `terminal.ansi=true`、有主控台）：stdout 有 ANSI，latest.log 都沒有 ESC。
- 實際用到的序列：`ESC[33;1m`（WARN）、`ESC[31;1m`（ERROR）、`ESC[38;5;9m`、`ESC[0m`，以及不帶參數的重設 `ESC[m`。
  - 等級顏色的重設 `ESC[m` 會出現在**下一行的開頭**，所以 GUI 要逐行獨立解讀顏色，每行開頭先重設。
- 在本機起服務（純 HTTP、暫存資料夾、Paper）走完整流程：
  - `logs_tail` 不帶 colors 時沒有 ESC，帶了就有，第一行是 `# console:`。
  - 關機後帶 colors 會改讀 latest.log。
  - `console_command list` 正常，`instance_start` 開機偵測正常，`instance_stop` 結束碼為 0。
  - 測試後已停止服務。
