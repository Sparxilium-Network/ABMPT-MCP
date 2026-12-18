<div align="center">

<img src="assets/icons/abmpt-256.png" alt="ABMPT-MCP" width="128" height="128">

# ABMPT-MCP

[English](README.md) ｜ 繁體中文

</div>

> 最後修改：2026-12-18 ｜ 基於 commit：`1dc978b`

> [!WARNING]
> **請勿用於生產環境。** 本專案的定位類似 XAMPP，是方便在開發時使用的工具，安全性不足以對外提供服務。例如：使用自簽憑證（也可以選擇完全不加密的純 HTTP）、token 權限沒有分級、AI 可以執行任意主控台指令並修改設定檔，而且伺服器會自動接受 EULA。請只在受信任的開發用區網中使用，不要把埠開放到網際網路，也不要拿來運行正式的遊戲伺服器。

Agent Based Minecraft Plugin Test（ABMPT）：讓 AI 能直接在真實伺服器上測試插件行為的工具。AI（Claude Code、Codex CLI、Gemini CLI 等）寫好插件後，可以自己上傳 jar、部署到測試伺服器、重啟、執行指令、看 log 確認結果，不需要人手動複製 jar 和操作伺服器。

服務透過 MCP 管理 Paper／Folia 測試伺服器與 Velocity 代理：建立、初始化、開關機、執行指令、看 log、部署與退回插件、修改與下載設定檔、刪除。RCON 密碼由服務自行保管，AI 不會碰到。

新建的實例預設是離線模式（`online-mode=false`）、和平難度，並會自動從 Modrinth 安裝符合版本的 FreedomChat 與 LuckPerms（可以選擇不裝），細節見 [MCP 工具一覽](docs/zh-tw/MCP-TOOLS.md#建立實例時的預設值)。

也可以建立 Velocity 群組：一台代理加多台只能經由代理進入的後端，自動設定 modern 轉發。代理預設安裝 Velocircon（提供主控台）、ViaVersion、ViaBackwards 與 LuckPerms，見 [Velocity 群組](docs/zh-tw/MCP-TOOLS.md#velocity-群組)。

伺服器核心（Paper、Folia、Velocity）可以由服務直接從 PaperMC 下載，不必上傳；舊版 Minecraft 需要的 Java（8、11、17、21）會在第一次用到時從 Adoptium 下載並驗證簽章，見 [Java 版本](docs/zh-tw/MCP-TOOLS.md#java-版本)。

## 安裝

需要 Docker（含 Compose）。

```sh
git clone <repo> abmpt
cd abmpt/deploy
sudo ./setup.sh
```

> ⚠️ 本程式建立的每一台 Minecraft 伺服器都會**自動接受 [Minecraft EULA](https://aka.ms/MinecraftEULA)**。`setup.sh` 會先顯示這項說明，必須輸入 `yes` 同意才會繼續安裝。

`setup.sh` 會引導你完成設定、啟動服務，並為各個 AI 建立 token。預設使用 HTTPS（自簽 CA），完成後把 `deploy/ca.crt` 複製到各台 AI 所在的機器並設定信任。也可以選擇純 HTTP 模式，省去憑證設定，但 token 會以明文傳送。

升級：先執行 `git pull`，再執行 `sudo ./setup.sh upgrade`。

`deploy/data/` 預設只有 root 能開。`setup.sh` 可以指定哪些主機使用者能不用 root 開啟 `instances/`、`jars/`、`backups/`（唯讀或讀寫），見 [部署與維運](docs/zh-tw/DEPLOY.md#主機使用者存取)。

詳細步驟：

- [部署與維運](docs/zh-tw/DEPLOY.md)
- [設定 AI 用戶端](docs/zh-tw/CLIENT-SETUP.md)
- [MCP 工具一覽](docs/zh-tw/MCP-TOOLS.md)
- [桌面 GUI：ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI)（獨立 repo）

## 使用

AI 連上 `https://<主機>:3301/mcp`（純 HTTP 模式為 `http://`）後，呼叫 `server_info` 工具即可取得使用說明。jar 檔用 `PUT /upload` 上傳，或用 `upload_url` 取得一次性網址，AI 就不必碰 token；實例內的檔案可以用 `file_download` 打包後以 `GET /download/<id>` 取回（只限實例資料夾內）。

人可以在自己的電腦上用桌面 GUI 即時查看各實例的狀態、CPU／記憶體／TPS 趨勢與 log，直接輸入主控台指令，並管理 AI 的 token。GUI 透過 SSH（只接受 ML-KEM 金鑰交換）以管理金鑰連線，需要在 `setup.sh` 第 5 步啟用，GUI 放在獨立的 repo [ABMPT-GUI](https://github.com/Sparxilium-Network/ABMPT-GUI)；服務端設定見 [部署](docs/zh-tw/DEPLOY.md#桌面-gui)。
