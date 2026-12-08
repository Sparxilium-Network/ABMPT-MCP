# setup.sh 測試

日期：2026-11-20。方法：在拋棄式 Debian 13 容器（root）中，以替身的 `docker`／`curl`／`hostname`／`systemctl` 執行 `deploy/setup.sh`，並用 stdin 模擬輸入。沒有實際建置或啟動容器。

結果：7 個情境、32 項檢查全部通過。
1. 新安裝時拒絕 EULA → 非 0 結束，`.env` 仍為 false，沒有啟動服務。
2. 新安裝時同意並全部使用預設 → EULA true 並記錄時間與帳號、綁定區網 IP、SAN 含區網 IP／localhost／127.0.0.1、執行 systemctl enable、data 為 10001:700、.env 為 644、ca.crt 為 644、執行 compose up、token 建立且只顯示一次、版本號維持 1。
3. 已安裝時重跑並選預設的 Upgrade → 不再詢問 EULA、重啟服務、沒有 token 步驟。
4. `upgrade` 參數加上 stdin 為 /dev/null → 成功並重啟。
5. 重跑並選 Setup，綁定 0.0.0.0、自訂 SAN（不含 localhost）→ 自動補上 localhost 與 127.0.0.1；名稱重複的 token 被拒絕；EULA 那一行不會重複。
6. 新目錄執行 `upgrade` → 被拒絕。
7. 健康檢查一直失敗 → 印出 compose logs 並以 exit 1 結束。

另外：`bash -n` 語法檢查通過；`docker compose config` 確認 `.env` 的 `ABMPT_BIND_IP` 有套用到 3307 與遊戲埠的 host_ip。

未測：真實 Linux 主機上的完整執行（真實的 sudo、systemd、docker build、TLS 健康檢查）。shellcheck 未執行（本機沒有安裝）。

## 純 HTTP 模式（2026-11-20）
替身測試新增情境，總計 49 項全部通過：選 HTTP 並確認 → `ABMPT_TLS=off`、健康檢查走 http、不複製 ca.crt、顯示警告與 http 網址；再跑 Setup 切回 HTTPS → 選單顯示目前為 HTTP、改回 on、ca.crt 複製；選 HTTP 但不確認 → 維持 on；第 1 版 `.env` 執行 upgrade → 升到第 2 版並補上 `ABMPT_TLS=on`。
實際容器（`ABMPT_TLS=off`）：`/healthz` 走 http 正常、https 連線被拒、無 token 回 401、MCP initialize 與 `server_info` 的上傳說明為 http 且沒有 `--cacert`、錯誤 Host 回 403、上傳端點可用、`abmpt ca` 回報錯誤、log 中沒有 token。預設模式重測：https 正常、純 http 被拒、沒有 HTTP 警告。Windows 的 curl（Schannel）對自簽 CA 會報撤銷狀態未知，需加 `--ssl-no-revoke`，已寫進 CLIENT-SETUP.md。

## Host access 之後的更新（2026-12-02）
Host access 步驟（5269f21）多了 Readers、Writers 兩個提示，`.env` 升到第 3 版，舊的替身測試因輸入錯位而失敗（測試本身過時，不是腳本問題）。更新輸入順序與版本檢查，並在第 10 項檢查升級會補上 `ABMPT_HOST_READERS`／`ABMPT_HOST_WRITERS`：11 個情境全部通過（Debian trixie）。勾選清單本身的測試見 `decisions/host-access.md`。

## 建立 token 時印出 MCP 設定（2026-12-02）
使用者要求腳本最後直接給 `.mcp.json` 範例。使用者的範例中 `Authorization` 是 `abmpt_abmpt_...`，缺少 `Bearer ` 且前綴重複，服務只接受 `Bearer <token>`，因此輸出採 `"Authorization": "Bearer <token>"`。網址主機取 `ABMPT_TLS_SANS` 中第一個非 localhost／127.0.0.1／::1 的名稱（其他 Host 會被拒絕），沒有時用綁定位址，再不行用 localhost。HTTP 模式的 Next steps 也改顯示同一個網址。
替身測試新增檢查：HTTPS 網址、Bearer 前綴、type、ca.crt 信任提示（只在 HTTPS）、HTTP 網址；token 在輸出中出現 2 次（token 本身與設定）。57 項全部通過。

## 英文化（2026-11-27）
使用者要求 setup.sh 改為純英文。所有提示與訊息改為英文，替身測試的比對字串同步更新，並新增「輸出不含中文」檢查：50 項全部通過，`bash -n` 通過。

## whiptail 與 GUI（SSH）步驟（2026-12-08）
替身測試（Debian bookworm，stub docker／curl／hostname／systemctl）新增 GUI 步驟的輸入並調整舊情境，另加 4 個情境：啟用 GUI 並只勾選 Ed25519（選項被丟棄並提醒、RSA 列為不支援、檔案 600 屬 10001、`ssh/` 700）、重跑 Setup 保留金鑰並貼上 P-384 且改 port、貼 RSA 被拒且全部取消後關閉、選否後關閉。`.env` 第 1 版升級到第 4 版會補上 SSH 相關設定。18 個情境 95 項全部通過。
whiptail 本身以 expect 驅動完整 Setup 流程（比對字串只能用單一個字：whiptail 以游標移動畫空白），跑完金鑰寫入、`ABMPT_SSH=on`。`docker compose config` 確認疊加檔把 SSH port 發佈在 `ABMPT_BIND_IP`。
未測：真實主機上的 whiptail 執行與實際啟動 SSH 的容器。

## whiptail 選單超出框線（2026-12-08）
使用者在主機上執行 setup.sh，截圖顯示「Existing installation found」選單的 upgrade 項目（約 150 字）超出對話框右邊，上方摘要只剩 3 行（EULA、Host readers／writers、GUI 被切掉）。原因：whiptail 會把清單撐到最長項目的寬度，但對話框寬度不變（TW 上限 96）；清單高度固定為 TH − 10，項目只有 2 個時文字區被擠掉。
- 實測（Debian trixie、whiptail 0.52、tmux 150 欄）：選單在「標籤 + 說明 ≤ TW − 6」以內不會超出，checklist 為 TW − 11；TW 60 時規則相同。
- 修正：`fit_list` 先把對話框加寬（最多到終端機寬度 − 4），仍放不下的說明截斷並加 `...`；清單高度改為項目數（不超過原本的 TH − 10）。upgrade 項目改短，細節（修正權限、先 git pull、伺服器會存檔停止、autostart 重新開機）移到選單上方的文字。
- 驗證：以 setup.sh 自己的畫面函式在 tmux 150 欄與 80 欄繪製 upgrade 選單與含長金鑰說明的 checklist，全部在框內，摘要 7 行都看得到；80 欄時 checklist 的長說明被截斷。替身測試 95 項全部通過（與修改前結果相同）。
- 未測：在真實主機上重跑（不碰 .206，由使用者確認）。

## 舊映像清理與建置快取（2026-12-08）
使用者要求在 Dockerfile 加專屬標籤 `io.abmpt.app=abmpt`，升級成功後執行 `docker image prune -f --filter label=io.abmpt.app=abmpt`，只刪 ABMPT 自己的舊映像；並問結束時要不要執行 `docker builder prune` 並列出大小。說明 builder prune 無法依標籤篩選、會清掉整台主機的建置快取，且 ABMPT 每次升級都整個重編、快取幫助不大。使用者決定：
- 舊映像清理：Upgrade 與 Setup 都做（兩者最後都重建映像），在健康檢查通過後執行。
- 建置快取：列出大小，最後輸入 y 才清理；預設不清，`upgrade` 不讀輸入時一律不清。

做法：Dockerfile 最終階段加 `LABEL io.abmpt.app=abmpt`；`prune_old_images` 在「Service is up」之後執行，失敗只警告；`disk_report` 在 upgrade 結束前與 Setup 最後列出 ABMPT 映像、`data/`、`docker system df` 的 Build Cache，再以純文字 `ask_yes` 詢問（預設 N）。腳本是 `set -euo pipefail`，查詢大小的指令都加 `|| true`。

驗證：
- 替身測試新增 8 項（共 103 項全部通過）：Setup 啟動後呼叫帶標籤的 image prune 並顯示釋放量、列出三項大小、預設不呼叫 builder prune；`upgrade < /dev/null` 也清舊映像但不清快取；`upgrade` 輸入 y 時呼叫 `docker builder prune -f` 並顯示釋放量。
- 本機 Docker（Docker Desktop，containerd image store）：以 busybox 建兩版帶標籤與不帶標籤的映像，指令正常執行，目前的映像（有名稱）不受影響；但 containerd image store 重建同名映像不會留下未命名的舊映像，所以沒有東西可刪，無法在本機看到實際刪除。
- 未測：傳統 overlay2 image store（舊版主機常見，重建後舊映像成為 `<none>`）上的實際刪除；真實主機執行（不碰 .206）。加標籤之前建置的舊映像沒有標籤，不會自動刪除。

## gum 畫面與自動安裝（2026-12-08，分支 `feat/setup-gum`）
- 先在 Debian 13（gum 0.14.4，apt）與 Debian 12（gum 2.0.2，GitHub）以 tmux 測 gum 本身：兩版都有 `--selected`、`--header`、`--no-limit`、`--default`、`--affirmative/--negative`、`--value`、`--char-limit`；`--no-limit` 沒選時按 Enter 回空字串（不會自動選游標項目）；Ctrl+C 一律 130；`confirm` 選否回 1；0.14 的 Esc 不結束 choose／confirm；2.0 的空白鍵不能勾選，只能用 `x`（0.14 兩者皆可）；0.14 的 `--no-limit` 輸出最後沒有換行。
- 以 tmux 驅動 setup.sh 跑完整 Setup（兩個版本各一次）：EULA、綁定位址、HTTPS、主機名稱、開機啟動、readers 勾選 alice、GUI 開啟並勾選註解含逗號的金鑰（`alice@pc, laptop` 原樣寫入 `admin_keys`）、啟動、token 與建置快取詢問，exit 0。既有安裝的 Upgrade 選單與 Ctrl+C 中止（「Setup cancelled」、exit 1）也確認過。
- 自動安裝，乾淨容器各跑一次：Debian 13 走官方套件；Debian 12 回答 y 走 repo.charm.sh（裝到 2.0.2，`charm.list` 正確）；回答 n 走 GitHub 並通過 SHA-256；把雜湊改錯時 `sha256sum` 失敗、`/usr/local/bin` 沒有檔案、暫存目錄已刪、改用文字提問。
- 修正的問題：`apt-cache policy gum | grep -q` 在 `pipefail` 下因 SIGPIPE 判斷為沒有套件，改成不加 `-q`；apt 的 debconf 訊息改以 `DEBIAN_FRONTEND=noninteractive` 並導向 /dev/null。
- 替身測試（文字模式）104 項全部通過。
- 未測：真實主機（不碰 .206）；arm64 的下載與雜湊（只比對了 checksums.txt）；沒有 apt 的發行版。

## gum 勾選清單預選失敗（2026-12-08，分支 `fix/setup-gum-selected`）
使用者在主機上選 Setup，Host access 步驟出現 `gum: error: unknown flag --selected muti-misc-hl` 並中止。原因：checklist 在 `$(IFS=,; …)` 裡用未加引號的 `${pre[0]+--selected "…"}`，以逗號為 IFS 時旗標與值不會被空白拆開，變成同一個參數。之前的 tmux 測試是全新安裝，清單沒有預選項目，所以沒測到。
修正：`--selected` 與逗號串接的值先放進陣列再展開；`choose` 也改成同樣寫法。
驗證：Debian 13（gum 0.14.4）與 Debian 12（gum 2.0.2）以既有安裝（readers alice,bob、writers bob）選 Setup，兩份清單都正確預選，取消 bob 後寫入 `ABMPT_HOST_READERS=alice`；替身測試 104 項全部通過。

## 預設埠 3301／3302 與佔用檢查（2026-12-08，分支 `feat/default-ports`）
- 替身測試加上 `ss`、`docker ps` 替身，新增情境：格式 4 的 `.env`（3308）升級成 5、MCP 3301、SSH 3302 並顯示提醒；自訂 SSH 4000 保留；MCP 埠被 mysqld 佔用時 upgrade 失敗且沒有呼叫 stop／compose up；其他位址的監聽不算；SSH 埠被其他容器發佈時指出容器名稱；遊戲埠被佔用；Setup 輸入被佔用的 3301 與遊戲埠範圍內的 65010 被拒、改用 3311 後健康檢查走 3311。既有情境改成多一個 MCP 埠答案、檢查 3301／3302。共 124 項全部通過。
- 真實 Linux：`ss -ltnpH` 的輸出格式（`0.0.0.0:3301`、雙協定為 `*:65050`、`users:(("python3",…))`）符合解析方式；`docker port` 與 `docker ps --format '{{.Names}} {{.Ports}}'` 的格式以 busybox 容器確認。
- `docker compose config`（測試用 `.env`：MCP 3311、SSH 3312）：`ABMPT_LISTEN=0.0.0.0:3311`、`ABMPT_SSH_LISTEN=0.0.0.0:3312`，兩者都 1:1 發佈在綁定位址。
- 未測：真實主機（.206 由使用者執行）；實際啟動容器確認服務聽 3301。
