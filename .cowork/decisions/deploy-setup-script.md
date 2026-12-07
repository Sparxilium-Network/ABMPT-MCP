# 部署目錄與 setup.sh

日期：2026-11-20。使用者指示「安裝腳本可以參照 https://github.com/Sparxilium-Network/GitStatus」（其 `deploy/setup.sh`、`deploy/docker-compose.yml`）。

## 沿用的做法
- 部署檔放在 `deploy/`（compose 的 build context 為 `..`），資料放在 `deploy/data/`。
- 不是 root 時用 `exec sudo -- bash "$SCRIPT"` 重新執行；`SERVICE_UID=10001`；輸出函式 `bold/ok/warn/fail`、`ask_yes`。
- 模式：無參數（新安裝 → setup；已安裝 → 選單 1) Upgrade 2) Setup），以及 `upgrade`（不詢問、不執行 git pull）。
- 設定檔從範本建立並帶版本號（`ABMPT_CONFIG_VERSION`），以 while/case 迴圈升級，版本比腳本新時拒絕執行。
- 統一修正擁有者與權限，啟動後輪詢健康檢查 90 秒，失敗時印出 `compose logs --tail=40` 並以 exit 1 結束。
- 可重複執行，按 Enter 保留原值。

## 與參考不同之處與理由
- 設定檔是 `deploy/.env` 而不是 `config/config.conf`：compose 只會從 `.env` 讀取 `${ABMPT_BIND_IP}` 這類插值，並透過 `env_file` 傳給容器。檔案不含機密，權限 644。
- 參考專案綁 `127.0.0.1`（透過 tunnel 對外）；本服務需求是對區網開放，因此改用 `ABMPT_BIND_IP`，預設為偵測到的區網 IP，並在腳本與文件中說明 Docker 發佈的埠會略過 ufw。
- 健康檢查走 HTTPS：`curl --cacert data/tls/ca.crt --resolve localhost:3307:<bind>`，用 SNI localhost 驗證（SAN 一定包含 localhost／127.0.0.1，腳本會自動補上）。
- 額外步驟：EULA 同意（第 1 步，只在尚未同意時詢問）、`systemctl enable docker`（驗收第 10 項需要）、啟動後把 `ca.crt` 複製到 `deploy/ca.crt`（`data/` 為 700，一般使用者讀不到）、在 setup 模式中建立 token（明文只顯示一次）。
- 重啟策略維持 `restart: always`（需求要求開機自動啟動），不設 `mem_limit`（需求為不設限）。

## Compose 專案名稱（2026-12-06）
使用者在同一台主機部署 GitStatus 時出現 `WARN Found orphan containers (abmpt) for this project.`。原因：兩個專案的 compose 檔都放在 `deploy/`，都沒有設 `name:`，Compose 以資料夾名稱 `deploy` 當專案名稱，容器標籤 `com.docker.compose.project=deploy` 相同。風險：對方 `--remove-orphans` 會刪除 ABMPT 容器；`down` 會想刪除共用的 `deploy_default` 網路；兩個容器在同一個網路，對方可以連到 ABMPT 容器內的 3307 與 RCON 埠。
決定（使用者同意）：compose 檔加上 `name: abmpt`。舊容器名稱固定為 `abmpt`，改名後 `compose up` 會因名稱衝突失敗（以真實 Docker 確認），所以 `setup.sh` 在啟動前執行 `migrate_project`：容器的專案標籤不是 `abmpt` 且 `working_dir` 標籤是本資料夾時，`docker stop -t 180`（與 stop_grace_period 相同，伺服器正常存檔）後 `docker rm`，再嘗試 `docker network rm <舊專案>_default`（有其他容器使用時會失敗，忽略）。`working_dir` 不是本資料夾時停止並說明，不動別人的容器。
驗證：替身測試新增 3 個情境（同資料夾舊專案會移轉且先移除再 compose up、他處同名容器被拒絕、已是 abmpt 不動作），共 69 項全部通過；以 busybox 在真實 Docker 確認標籤格式、改名後的衝突錯誤、移轉後可正常建立。未在 .206 實際升級。

## 純 HTTP 模式（2026-11-20）
使用者問「CA 功能是否可以改為可選」，提供三個方案（關閉 TLS、自備憑證、兩者都做）後，使用者選擇「新增純HTTP模式」。
- `ABMPT_TLS=on|off`，預設 on。off 時不產生憑證，啟動時印出警告；`abmpt ca` 會回報錯誤。
- `ABMPT_TLS_SANS` 在 HTTP 模式下仍作為 MCP 的 Host 白名單（防 DNS rebinding），因此 setup.sh 把提示改稱「主機名稱」，變數名不改以免破壞既有 `.env`。
- `.env` 格式升到第 2 版，升級步驟為補上 `ABMPT_TLS=on`，既有安裝維持 HTTPS。
- setup.sh 選擇 HTTP 時需要再確認一次（預設 N）；HTTP 模式的健康檢查用 `curl -H "Host: localhost" http://<bind>:3307/healthz`，不複製 ca.crt，並移除舊的 `deploy/ca.crt`。

## whiptail 畫面與 GUI（SSH）步驟（2026-12-08）
使用者要求整個 setup.sh 改成方向鍵、空白鍵、Enter 操作的 console UI，並在最後詢問是否啟用桌面 GUI（SSH）。改用 whiptail（沒有時退回文字提問），步驟變成 6 步，`.env` 升到第 4 版，SSH port 以疊加檔 `docker-compose.ssh.yml` 經 `COMPOSE_FILE` 發佈。細節見 `gui-ssh.md`。
