# Assets

> Last modified: 2026-12-12 | Base commit: `66eeddb`

English | [繁體中文](README.zh-TW.md)

| File | Use |
| --- | --- |
| `ABMPT-MCP.png` | The original icon supplied by the user, 512 × 512, transparent background |
| `icons/abmpt.ico` | Scaled from the original icon, with 16, 24, 32, 48, 64, 128 and 256 px (PNG-compressed); compiled into `abmpt-gui.exe` by `gui/build.rs` with winresource |
| `icons/abmpt-256.png` | 256 px version, embedded in the GUI as the window, title bar and About page icon (`gui/ui/*.slint`); also shown at the top of the READMEs |
| `fonts/NotoSansTC-VariableFont_wght.ttf` | The variable-weight font from the user-supplied `Noto_Sans_TC.zip`, taken out as is; Slint embeds it at compile time as the GUI's default font |
| `fonts/OFL.txt` | The Noto Sans TC license (SIL Open Font License 1.1) |

`Noto_Sans_TC.zip` (75 MB, with every static weight) is not under version control (see `.gitignore`); the variable font already covers every weight.
