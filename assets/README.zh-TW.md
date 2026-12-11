# 素材

> 最後修改：2026-12-12 ｜ 基於 commit：`66eeddb`

[English](README.md) ｜ 繁體中文

| 檔案 | 用途 |
| --- | --- |
| `ABMPT-MCP.png` | 使用者提供的原始圖示，512 × 512，透明背景 |
| `icons/abmpt.ico` | 由原始圖示縮放產生，含 16、24、32、48、64、128、256 px（PNG 壓縮），由 `gui/build.rs` 以 winresource 編進 `abmpt-gui.exe` |
| `icons/abmpt-256.png` | 256 px 版本，GUI 內嵌為視窗、標題列與關於頁的圖示（`gui/ui/*.slint`）；也顯示在 README 最上方 |
| `fonts/NotoSansTC-VariableFont_wght.ttf` | 使用者提供的 `Noto_Sans_TC.zip` 中的可變字重字型，原樣取出；Slint 編譯時內嵌為 GUI 的預設字型 |
| `fonts/OFL.txt` | Noto Sans TC 的授權（SIL Open Font License 1.1） |

`Noto_Sans_TC.zip`（75 MB，含各靜態字重）不納入版本控制（見 `.gitignore`）；可變字重檔已涵蓋所有字重。
