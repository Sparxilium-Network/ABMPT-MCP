//! Language of the window. Text in the `.slint` files uses `@tr` and
//! `lang/zh_TW/LC_MESSAGES/abmpt-gui.po`; text made in Rust uses [`tr`] / [`trf`] and the
//! table below. English is the source text.

use std::sync::atomic::{AtomicBool, Ordering};

static ZH: AtomicBool = AtomicBool::new(false);

/// "system" resolved to the language actually used ("zh-TW" or "en").
pub fn resolve(code: &str) -> &'static str {
    match code {
        "zh-TW" => "zh-TW",
        "en" => "en",
        _ => match sys_locale::get_locale() {
            Some(l) if l.to_ascii_lowercase().starts_with("zh") => "zh-TW",
            _ => "en",
        },
    }
}

/// Switch both the Slint translations and the Rust table.
pub fn apply(code: &str) {
    let zh = resolve(code) == "zh-TW";
    ZH.store(zh, Ordering::Relaxed);
    // There is no "en" catalog: Slint then shows the source text.
    let _ = slint::select_bundled_translation(if zh { "zh_TW" } else { "en" });
}

pub fn tr(en: &'static str) -> &'static str {
    lookup(ZH.load(Ordering::Relaxed), en)
}

fn lookup(zh: bool, en: &'static str) -> &'static str {
    if !zh {
        return en;
    }
    ZH_TW.iter().find(|(k, _)| *k == en).map(|(_, v)| *v).unwrap_or(en)
}

/// `tr` with each `{}` replaced by the next argument.
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(en), args)
}

fn fill(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut parts = template.split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for p in parts {
        if let Some(a) = args.next() {
            out.push_str(&a.to_string());
        }
        out.push_str(p);
    }
    out
}

/// Instance states as the service reports them.
pub fn status(s: &str) -> String {
    match s {
        "running" => tr("running").into(),
        "stopped" => tr("stopped").into(),
        "starting" => tr("starting").into(),
        "stopping" => tr("stopping").into(),
        "created" => tr("created").into(),
        "initializing" => tr("initializing").into(),
        other => other.into(),
    }
}

const ZH_TW: &[(&str, &str)] = &[
    // instance states
    ("running", "執行中"),
    ("stopped", "已停止"),
    ("starting", "啟動中"),
    ("stopping", "停止中"),
    ("created", "已建立"),
    ("initializing", "初始化中"),
    // detail facts
    ("Kind", "類型"),
    ("Velocity proxy", "Velocity 代理"),
    ("Paper/Folia server", "Paper/Folia 伺服器"),
    ("Proxy", "代理"),
    ("Backends", "後端"),
    ("Core jar", "核心 jar"),
    ("Game port", "遊戲連接埠"),
    ("Memory (-Xmx)", "記憶體 (-Xmx)"),
    ("Java", "Java"),
    ("Autostart", "自動啟動"),
    ("yes", "是"),
    ("no", "否"),
    ("Online players", "線上玩家"),
    ("Uptime", "運行時間"),
    ("Process id", "處理程序 ID"),
    ("Threads", "執行緒"),
    ("TPS 1m / 5m / 15m", "TPS 1 / 5 / 15 分鐘"),
    ("Region TPS low / median / high", "區域 TPS 最低 / 中位 / 最高"),
    ("Busy", "忙碌中"),
    ("Last exit", "上次結束"),
    ("(no version)", "（無版本）"),
    // charts
    ("CPU (100% = one core)", "CPU（100% = 一個核心）"),
    ("Memory (process; red = -Xmx)", "記憶體（處理程序；紅線 = -Xmx）"),
    ("TPS (not available on a proxy)", "TPS（代理沒有）"),
    ("TPS (Folia: median region)", "TPS（Folia：區域中位數）"),
    ("TPS (1-minute average)", "TPS（1 分鐘平均）"),
    // host line
    ("Host: {}", "主機：{}"),
    ("{} CPU", "{} CPU"),
    ("load {}", "負載 {}"),
    ("memory {} free of {}", "記憶體 剩餘 {} / 共 {}"),
    // actions
    ("{} '{}'… (starting waits until the server has booted)", "{}「{}」中…（啟動會等到伺服器開好）"),
    ("start", "啟動"),
    ("stop", "停止"),
    ("restart", "重新啟動"),
    ("{} '{}' failed: {}", "{}「{}」失敗：{}"),
    ("Stopped '{}' in {} s.", "已停止「{}」，花了 {} 秒。"),
    ("Stopped '{}' in {} s (forced kill).", "已停止「{}」，花了 {} 秒（強制結束）。"),
    ("Started '{}': booted in {} s, {} errors, {} warnings.", "已啟動「{}」：開機 {} 秒，{} 個錯誤、{} 個警告。"),
    ("Restarted '{}': booted in {} s, {} errors, {} warnings.", "已重新啟動「{}」：開機 {} 秒，{} 個錯誤、{} 個警告。"),
    ("see the log", "請看日誌"),
    ("instance_list failed: {}", "instance_list 失敗：{}"),
    // connection
    ("Not connected", "未連線"),
    ("Connecting to {}…", "正在連線到 {}…"),
    ("Connected to {} as {}", "已連線到 {}，身分 {}"),
    ("Connected to {}.", "已連線到 {}。"),
    ("Disconnected.", "已中斷連線。"),
    ("Connection failed: {}", "連線失敗：{}"),
    ("Connection lost: {}", "連線中斷：{}"),
    ("Open Settings (top left) to connect.", "請按左上角的設定來連線。"),
    ("Enter the address and choose a key.", "請輸入位址並選擇金鑰。"),
    ("This key needs its passphrase.", "這把金鑰需要密語。"),
    ("Wrong passphrase.", "密語錯誤。"),
    ("The service refused this key. Add it with setup.sh (step 5) on the server.", "服務拒絕了這把金鑰。請在伺服器上用 setup.sh（第 5 步）加入。"),
    ("The host key changed. Expected {}, got {}.", "主機金鑰變了。應為 {}，實際為 {}。"),
    ("No answer within 15 seconds.", "15 秒內沒有回應。"),
    ("Key: {}", "金鑰：{}"),
    (
        "connection refused: is the GUI enabled in setup.sh (step 5) and the port published on this address?",
        "連線被拒：伺服器的 setup.sh（第 5 步）有啟用 GUI 嗎？連接埠有開在這個位址上嗎？",
    ),
    ("host name not found", "找不到主機名稱"),
    ("no common SSH algorithm (the service requires ML-KEM key exchange)", "沒有共同的 SSH 演算法（服務要求 ML-KEM 金鑰交換）"),
    ("no answer from the host (firewall, wrong address or ABMPT_BIND_IP?)", "主機沒有回應（防火牆、位址錯誤，或 ABMPT_BIND_IP？）"),
    ("First connection: compare the fingerprint, then trust it.", "第一次連線：請比對指紋後再信任。"),
    ("Settings not saved: {}", "設定未儲存：{}"),
    ("not an OpenSSH private key", "不是 OpenSSH 私鑰"),
    ("passphrase protected", "有密語保護"),
    ("not supported", "不支援"),
    ("Private key", "私鑰"),
    ("not supported (use Ed25519, ECDSA P-384 or P-521)", "不支援（請用 Ed25519、ECDSA P-384 或 P-521）"),
    ("(no comment)", "（無註解）"),
    ("(choose a key)", "（選擇金鑰）"),
    // tokens
    ("Created token '{}'.", "已建立 token「{}」。"),
    ("Revoked token '{}'.", "已撤銷 token「{}」。"),
    ("Token list failed: {}", "讀取 token 清單失敗：{}"),
    ("Token creation failed: {}", "建立 token 失敗：{}"),
    ("Token revoke failed: {}", "撤銷 token 失敗：{}"),
    // plugins and config files
    ("Uploading {}…", "正在上傳 {}…"),
    ("{} is not a plugin (no plugin.yml or velocity-plugin.json).", "{} 不是插件（沒有 plugin.yml 或 velocity-plugin.json）。"),
    ("Deployed {} {} to '{}'. It loads at the next restart.", "已部署 {} {} 到「{}」，下次重新啟動後載入。"),
    ("Replaced {} (kept as a backup).", "已取代 {}（保留為備份）。"),
    ("Rolled '{}' back to the previous version. It applies at the next restart.", "已把「{}」退回上一版，下次重新啟動後生效。"),
    ("Removed '{}' (the jar is kept as a backup). It unloads at the next restart.", "已移除「{}」（jar 保留為備份），下次重新啟動後卸載。"),
    ("Plugin operation failed: {}", "插件操作失敗：{}"),
    ("Upload a plugin to '{}'", "上傳插件到「{}」"),
    ("bad file name", "檔名不正確"),
    ("no reply from the service", "服務沒有回應"),
    (
        "More than 500 entries: some files are not listed. Enter a folder above to narrow it down.",
        "超過 500 項，有些檔案沒有列出。請在上方輸入資料夾縮小範圍。",
    ),
    ("No editable text files here.", "這裡沒有可編輯的文字檔。"),
    ("Cannot open {}: {}", "無法開啟 {}：{}"),
    (
        "Saved {} (the previous version was backed up). Restart or reload the plugin to apply it.",
        "已儲存 {}（舊版已備份）。重新啟動或重新載入插件後生效。",
    ),
    ("Not saved: {}", "未儲存：{}"),
    // instances, worlds, core jars, server.properties, downloads
    ("Save the download", "儲存下載的檔案"),
    ("Upload a core jar", "上傳核心 jar"),
    ("Imported core jar '{}'.", "已匯入核心 jar「{}」。"),
    ("Deleted core jar '{}'.", "已刪除核心 jar「{}」。"),
    ("Core jar list failed: {}", "讀取核心 jar 清單失敗：{}"),
    ("Resetting the world of '{}'…", "正在重置「{}」的世界…"),
    ("Reset the world of '{}'. A new world is generated at the next start.", "已重置「{}」的世界，下次啟動時產生新世界。"),
    ("Reset {} of '{}'. They regenerate at the next start.", "已重置 {}（實例「{}」），下次啟動時重新生成。"),
    ("Reset world failed: {}", "重置世界失敗：{}"),
    ("Deleting '{}'…", "正在刪除「{}」…"),
    ("Deleted '{}'.", "已刪除「{}」。"),
    ("Delete failed: {}", "刪除失敗：{}"),
    ("Preparing the download from '{}'…", "正在準備「{}」的下載…"),
    ("Downloaded {} to {}.", "已下載 {} 到 {}。"),
    ("Download failed: {}", "下載失敗：{}"),
    ("download interrupted: got {} of {} bytes", "下載中斷：只收到 {} / {} 位元組"),
    ("(none)", "（無）"),
    ("Nothing changed.", "沒有變更。"),
    ("Saved {} setting(s) (the previous file was backed up). They apply at the next restart.", "已儲存 {} 項設定（舊檔已備份），下次重新啟動後生效。"),
    ("Some only apply to a new world (Reset world).", "其中有些只在新世界生效（重置世界）。"),
    ("Created '{}' (game port {}).", "已建立「{}」（遊戲埠 {}）。"),
    ("Plugins: {}.", "插件：{}。"),
    ("Not installed: {} (Modrinth unreachable or no matching version; upload them yourself).", "未安裝：{}（連不上 Modrinth 或沒有相符的版本，請自行上傳）。"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        for (i, (en, zh)) in ZH_TW.iter().enumerate() {
            assert_eq!(en.matches("{}").count(), zh.matches("{}").count(), "{en}");
            assert!(!ZH_TW[..i].iter().any(|(k, _)| k == en), "duplicate {en}");
        }
    }

    #[test]
    fn formats_in_both_languages() {
        let en = "Connected to {} as {}";
        assert_eq!(fill(lookup(false, en), &[&"h:1", &"ssh:me"]), "Connected to h:1 as ssh:me");
        assert_eq!(fill(lookup(true, en), &[&"h:1", &"ssh:me"]), "已連線到 h:1，身分 ssh:me");
        assert_eq!(fill(lookup(true, "unknown {} text"), &[&5]), "unknown 5 text");
        assert_eq!(lookup(true, "running"), "執行中");
        assert_eq!(resolve("en"), "en");
        assert_eq!(resolve("zh-TW"), "zh-TW");
    }
}
