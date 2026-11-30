# Copy rules (`regras.toml`)

Copy rules run **after** privacy checks and **before** an item is stored in history. They can trim text, clean tracking parameters from URLs, substitute patterns, pin items, or skip saving entirely.

## File location

`$XDG_CONFIG_HOME/clippit/regras.toml` (typically `~/.config/clippit/regras.toml`). The settings app edits this file; the daemon reloads it when the file changes (at most one `stat` every 2 seconds).

## Schema

```toml
[[regra]]
nome = "Clean tracking links"
ativa = true
reescrever = false
quando = { app = "", tipo = "url", contem = "", regex = "" }
fazer = ["limpar_url"]
de = ""
para = ""
```

### Conditions (`quando`, all optional, AND)

| Field | Meaning |
|---|---|
| `app` | Substring match (case-insensitive) on `app_id` or `wm_class` from the copy source (C1). |
| `tipo` | One of `texto`, `url`, `email`, `cor`, `codigo`, `caminho` (conservative classifier). |
| `contem` | Plain substring in the copied text. |
| `regex` | Rust regex; invalid regex makes the rule ignored (daemon keeps running). |

### Actions (`fazer`, in order)

| Action | Effect |
|---|---|
| `ignorar` | Do not save; stops further actions and rules. |
| `limpar_url` | Remove `utm_*`, `fbclid`, `gclid`, `mc_eid`, `igshid`, `ref_src`, and YouTube `si` / `feature`. |
| `aparar` | Trim leading/trailing whitespace. |
| `substituir` | Regex replace; set rule-level `de` (pattern) and `para` (replacement, `$1` captures). |
| `fixar` | Pin the saved entry in the launcher. |

`reescrever = true` would put the transformed text back on the clipboard and mark the copy as owned by Clippit (not implemented in the daemon yet).

## Limits

- At most **100** rules (extra rules are dropped with a warning).
- Regex patterns at most **500** characters, compiled once per load with a size limit.
- Text larger than **1 MiB** skips all rules.
- Images never go through rules.

## Testing

Use **Settings → Regras → Testar…** with sample text and an app id. The same engine as the daemon is used.