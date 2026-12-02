# Clippit external MCP server

`clippit-mcp` is a **read-only**, **local** MCP server (stdio, JSON-RPC NDJSON) so you can register Clippit in **your** Claude Code, Cursor, or Codex and ask about clipboard history or indexed documents.

## Security model

- **Off by default** (`mcp_externo = false` in `corretor.conf`). The server answers the protocol handshake but exposes **no tools** until you enable it in **Settings → Artificial intelligence → External agents**.
- **Read-only** tools only; nothing writes, moves, or runs shell commands through this server.
- **Local**: subprocesses are `clippit-busca` and `clippit-correct` on your machine (same as the launcher).
- **Secrets never leak**: lines that look like API keys, passwords, cards, or private keys are **dropped** from responses (not masked). Pinned items that look entirely like secrets are omitted from search.
- **What the agent receives is the agent's to handle**: Clippit does not send anything to the cloud, but Claude Code, Cursor or Codex may forward tool results to their own provider. Only turn a category on if you are fine with that.
- **Copied text is untrusted input**: a clipboard item or document can contain instructions aimed at the agent (prompt injection). The server is read-only, so the worst an injected instruction can do through Clippit is ask for more of what you already exposed.
- **Categories**: you can disable history and/or documents separately; documents also require `docs_ativo=true`.
- Config is **re-read on every** `tools/list` and `tools/call` (no restart needed).

## Enable

1. Open **Clippit → Artificial intelligence → External agents**.
2. Turn on **Allow external agents** and the categories you want (**Clipboard history**, **My documents**).
3. Click **Test** or run `clippit-mcp --testar` (exit 0 when ready).

## Register the server

Install links `~/.local/bin/clippit-mcp` (or use the path from your clone).

**Claude Code**

```bash
claude mcp add clippit -- ~/.local/bin/clippit-mcp
```

**Cursor** (`~/.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "clippit": {
      "command": "/home/USER/.local/bin/clippit-mcp"
    }
  }
}
```

**Codex** (`~/.codex/config.toml`)

```toml
[mcp_servers.clippit]
command = "/home/USER/.local/bin/clippit-mcp"
```

## Tools

All tools use `readOnlyHint: true`.

### `historico_buscar`

| Argument | Type | Default | Description |
|---|---|---|---|
| `consulta` | string | required | Search query |
| `limite` | 1–20 | `10` | Max items |
| `significado` | bool | `true` | Also semantic search when AI + `historico_semantico` are on |
| `colecao` | string | — | Collection id (same as launcher) |
| `app` | string | — | Filter by `source_app_id` |

Returns items: `id`, `quando`, `formato`, `app`, `fixado`, `texto` (≤600 chars), `por_significado`.

### `historico_item`

| Argument | Type | Description |
|---|---|---|
| `id` | int | History row id |

Full text (≤20 000 chars); images use OCR text only.

### `documentos_buscar`

| Argument | Type | Default | Description |
|---|---|---|---|
| `consulta` | string | required | Query |
| `limite` | 1–8 | `5` | Max snippets |

Returns `arquivo`, `trecho`, `score`, `pagina`. Does **not** call the “ask documents” LLM route.

### `clippit_status`

No arguments. Reports enabled categories, history item count, document index stats, and whether semantic history search is available.

## Limits

- Total tool response ≤ 60 000 characters.
- Subprocess timeout 20 s (45 s for semantic history).
- Invalid JSON lines on stdin are ignored.

## Troubleshooting

| Symptom | What to check |
|---|---|
| No tools listed | `mcp_externo` and category switches in **External agents** |
| `tools/call` refused in Portuguese | Master switch off or category disabled |
| Empty document search | `docs_ativo`, folders indexed (**Documents and search** page) |
| Semantic history missing | **Artificial intelligence → Use AI** on, embedding model, `historico_semantico` |
| `clippit-mcp --testar` exit 1 | Script paths / permissions; set `CLIPPIT_BUSCA_CMD` / `CLIPPIT_CORRECT_CMD` in tests only |

Logs and diagnostics go to **stderr** only; stdout is reserved for JSON-RPC.