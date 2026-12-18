# Setting up AI clients

> Last modified: 2026-12-18 | Base commit: `1dc978b`

English | [繁體中文](zh-tw/CLIENT-SETUP.md)

The examples below use `192.168.1.10` as the host and HTTPS mode.

> **Plain HTTP mode** (`ABMPT_TLS=off`): change `https://` to `http://` in every URL below, skip "Trusting the CA", and leave out `--cacert` when uploading. Tokens then travel in clear text; see [DEPLOY.md](DEPLOY.md#plain-http-mode).

Each client machine needs:

1. **The CA trusted** (HTTPS mode only): get `deploy/ca.crt` from the server (`setup.sh` copies it there), for example with `scp user@192.168.1.10:<project path>/deploy/ca.crt .`.
2. **A token**: in the `ABMPT_TOKEN` environment variable, or use the MCP entry `setup.sh` printed when it created the token (it contains the token in clear text). Never put it in a file under version control, and never paste it into a conversation.
3. **A tool timeout**: starting and initializing wait until the server has really finished booting. The first start of a Paper server can take several minutes, so set the MCP tool timeout to 15 minutes or more.

## Trusting the CA

Adding it to the operating system's trust store works for every client:

```sh
# Debian / Ubuntu
sudo cp ca.crt /usr/local/share/ca-certificates/abmpt-ca.crt && sudo update-ca-certificates
```

```powershell
# Windows (as administrator)
certutil -addstore -f Root ca.crt
```

```sh
# macOS
sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain ca.crt
```

For clients written in Node.js you can instead set `NODE_EXTRA_CA_CERTS=/path/to/ca.crt` for that program only.

## Claude Code

```sh
claude mcp add --transport http abmpt https://192.168.1.10:3301/mcp \
  --header 'Authorization: Bearer ${ABMPT_TOKEN}'
```

Or put it in the project's `.mcp.json` (`${ABMPT_TOKEN}` is expanded from the environment at run time):

```json
{
  "mcpServers": {
    "abmpt": {
      "type": "http",
      "url": "https://192.168.1.10:3301/mcp",
      "headers": { "Authorization": "Bearer ${ABMPT_TOKEN}" }
    }
  }
}
```

Tool timeout: set the environment variable `MCP_TOOL_TIMEOUT=900000` (milliseconds).

## Codex CLI

`~/.codex/config.toml`:

```toml
[mcp_servers.abmpt]
url = "https://192.168.1.10:3301/mcp"
bearer_token_env_var = "ABMPT_TOKEN"
tool_timeout_sec = 900
```

## Gemini CLI

`~/.gemini/settings.json`:

```json
{
  "mcpServers": {
    "abmpt": {
      "httpUrl": "https://192.168.1.10:3301/mcp",
      "headers": { "Authorization": "Bearer $ABMPT_TOKEN" },
      "timeout": 900000
    }
  }
}
```

> Setting names may change between client versions; the client's own documentation is authoritative.

## Uploading jars

MCP tool arguments cannot carry large files, so jars are first uploaded with an HTTP PUT, and the returned `upload_id` is then handed to a tool:

```sh
curl --fail --cacert ca.crt \
  -H "Authorization: Bearer $ABMPT_TOKEN" \
  --upload-file LuckPerms-Bukkit-5.4.jar \
  "https://192.168.1.10:3301/upload?filename=LuckPerms-Bukkit-5.4.jar"
```

`--cacert` can be left out once the CA is trusted by the system. The curl built into Windows (Schannel) may report "revocation status is unknown", because a self-signed CA has no revocation list; add `--ssl-no-revoke`. The JSON reply contains an `upload_id` (valid for 24 hours) for `core_jar_import` (server cores) or `plugin_deploy` (plugins). Server cores can also be downloaded from PaperMC with `core_jar_download`, without an upload. All tools are described in [MCP-TOOLS.md](MCP-TOOLS.md).

Without handling the token: call `upload_url` with the file name and run the curl command it returns (a one-time URL, valid 5 minutes); see [MCP-TOOLS.md](MCP-TOOLS.md#one-time-upload-urls-upload_url).

## Downloading files

The other direction works the same way: the AI calls `file_download` with paths inside an instance and gets a `download_id` and a download command back, then fetches the file with an HTTP GET (several files or a folder come as a zip; valid for 24 hours):

```sh
curl --fail --cacert ca.crt -H "Authorization: Bearer $ABMPT_TOKEN" \
  -o latest.log "https://192.168.1.10:3301/download/<download_id>"
```
