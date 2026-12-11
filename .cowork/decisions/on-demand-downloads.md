# 按需下載：Java（Adoptium）與核心 jar（PaperMC）

## 背景

- 另一個工作需要舊版 Paper 1.16.5 當參考伺服器，但映像只有 Java 25，而 1.16.5 只能跑在 Java 16 以下。
- 映像本來就能登記多個 Java（`ABMPT_JAVA_<版本>`、實例 meta 的 `java`），只是映像只放了 25，建立實例也不能選。
- 使用者另外要求：Paper／Folia 改成由服務直接下載，不必先上傳。

## 決定

### Java

- **來源只用 Adoptium（Eclipse Temurin JRE）**。比較過 Corretto、Zulu、Liberica、foojay；Adoptium 有官方 API、8／11／17／21／25 都有 Linux x64／aarch64 的 JRE、有 GPG 簽章，也和映像內建的 25 同源。foojay 是彙整站，多一個中間人，不用。
- **按需下載，不放進映像**：映像大小不變；第一次用到才下載到 `data/java/<版本>/`（700），升級重建映像後仍保留。
- 只接受 8、11、17、21、25（Linux JRE 只有這幾個 LTS；**沒有 16**）。不接受任意網址：API 回傳的下載網址必須在 `https://github.com/adoptium/` 底下，檔名限定 `.tar.gz` 與安全字元。
- **驗證順序**：大小 == API 的 size → SHA-256 == API 的 checksum → GPG 簽章。SHA-256 與檔案同源，只能證明沒損壞；簽章才證明是 Adoptium 發的。
- **公鑰內建**在 `src/keys/adoptium.asc`，程式載入時核對指紋 `3B04D753C9050D9A5D343F39843C48A565F8F04B`（官方 eclipse-temurin 容器 Dockerfile 用的同一把，"Adoptium GPG Key (DEB/RPM Signing Key)"）。公鑰取自 keyserver.ubuntu.com，並用 gpg 在本機核對過指紋。簽章檔裝甲／二進位格式都接受；主鑰與子鑰都會試。
- 使用 rpgp（`pgp` crate，純 Rust），不依賴容器裡有 gpg。
- 解壓用 `tar` crate 的 `unpack`（會拒絕 `..` 與絕對路徑），先解到暫存資料夾，必須剛好一個頂層資料夾且有 `bin/java`，才改名就位；下載中途失敗留下的 `.part-*` 在服務啟動時清掉。同一時間只裝一個（mutex），裝完後再檢查一次避免重複下載。
- 完成時寫 `abmpt-java.json`（版本、檔名、SHA-256、時間、下載者）；**沒有這個檔就視為未安裝**，避免半套的資料夾被拿來用。
- **版本自動選擇**（使用者選「依核心版本自動選，可手動改」）：1.12 以前 8、1.13–1.16 11、1.17–1.20.4 17、1.20.5–1.21.x 21、26.x 25；Velocity 與讀不出版本的核心用預設。PaperMC 的 `java.version.minimum` 只是下限（1.16.5 寫 8），1.16 用 11 是因為 1.16.5 在 11 上不需要額外 JVM 參數，且 11 仍有修補。
- `instance_create` 先確保 Java 再建立：**下載失敗就不建立**（不留半個實例）。`instance_update` 可以改 `java`（含 `auto`），需停機。另有 `java_install`。
- 下載只在呼叫工具時發生，服務不在背景下載或更新。換新修補版目前要刪資料夾重裝（沒做自動更新，避免執行中的伺服器 Java 被換掉）。

### 核心 jar（PaperMC Fill API v3）

- 來源 `https://fill.papermc.io/v3`，檔案在 `https://fill-data.papermc.io/`（其他主機一律拒絕）。v2（api.papermc.io）已回 410。
- **預設只取 STABLE**（使用者選「預設只用 STABLE，可明確要求」）。PaperMC 文件明說強烈不建議不穩定版；例如 Paper 26.4 目前只有 ALPHA，沒指定 `allow_unstable` 時回錯並說明。版本清單標示 `-rc`／`-pre` 為預覽版，GUI 預設不列。
- 下載後核對 size 與 SHA-256，再用 `jarinfo` 確認 jar 的 loader 真的是要求的專案，才走既有的 `CoreJars::import`（與上傳相同的儲存與稽核）。
- 名稱預設 `<project>-<版本>-<build>`（`paper-1-16-5-794`）；同名同內容回報 `already_present`，同名不同內容拒絕。
- **User-Agent**：PaperMC 要求可辨識軟體並附聯絡方式，不接受通用 UA。使用者選「專案 GitHub 網址」：`ABMPT-MCP/<版本> (https://github.com/Sparxilium-Network/ABMPT-MCP)`，Modrinth 與 Adoptium 也用同一個。

### GUI

- 核心 jar 頁新增「從 PaperMC 下載」：專案、版本（附最低 Java、是否已停止支援）、「包含不穩定版」、名稱。第一次進入頁面才載入版本清單。
- 新增實例對話框加 Java 下拉（自動／8／11／17／21／25）。

## 實測（2026-12-11，本機 Docker，純 HTTP 測試容器，測完已刪除容器、volume 與映像）

- `core_jar_versions paper`：26.4 列在最前但只有 ALPHA；`-rc-` 版本標為 prerelease。
- `core_jar_download`：
  - paper 26.4（無 STABLE）、folia build 999、waterfall 都被正確拒絕，訊息說明原因。
  - paper 1.16.5 → build 794（STABLE），SHA-256 與 Fill 一致，回報 `java: 11`；再下載一次回 `already_present`。
  - 不指定版本：folia → 26.3 build 30；velocity → 4.3.1 build 45。
- `java_install 16` 被拒絕並列出可用版本。
- `instance_create`（1.16.5，未指定 java）→ 自動選 11，從 Adoptium 下載 jdk-11.0.33.1+1，大小、SHA-256、GPG 簽章都通過，解壓後 126 MB，`data/java` 為 700。
- 1.16.5 用 Java 11 開機成功（首次 11 秒，含 Paperclip 從 launcher.mojang.com 下載原版 jar），正常關機 exit 0。
- `instance_update java=25` 後開機：Paper 印出 `Unsupported Java detected (69.0). Only up to Java 16 is supported.` 並以 exit 0 結束；`java=auto` 改回 11 後正常開機。

### 測試中發現並修正

- **舊版 Paperclip 認不出來**：1.17 以前的 Paperclip 沒有 `META-INF/versions.list`，版本在 `patch.properties` 的 `version=`，Main-Class 為 `io.papermc.paperclip.Paperclip`。`jarinfo::server_jar_info` 補上這個格式（上傳 1.16.5 jar 也受惠）。
- **開機誤判成功（原本就有的錯誤）**：行程在印出 Done 之前就結束時，就緒通道的傳送端被丟棄，`wait_ready` 把 `wait_for` 的錯誤當成就緒，0.35 秒就回報 `ok: true, running`。改成通道關閉時永遠不完成，讓「行程結束」那一支勝出；修正後正確回報 `server process ended during boot (exit code 0)` 並附上主控台最後幾行。

## 尚未驗證

- aarch64 主機上的 Java 下載（只測了 x64）。
- Java 8、17、21 的實際下載（同一套程式與公鑰，只測了 11）。
- GUI 的下載區與 Java 下拉沒有實際操作或截圖：截圖工具會連到使用者的 .206，而那裡的服務還沒有這些工具。
