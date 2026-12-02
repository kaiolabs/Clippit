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

The optional `reescrever` field exists in the file format; the daemon does not apply it yet. Rules only affect what is stored in history, not the live clipboard contents.

## Limits

- At most **100** rules (extra rules are dropped with a warning).
- Regex patterns at most **500** characters, compiled once per load with a size limit.
- Text larger than **1 MiB** skips all rules.
- Images never go through rules.

## Settings UI

In **Settings → Privacy → Copy rules**, you can add, reorder, enable, edit, and delete rules. Each row shows a readable summary of conditions and actions. Suggested rules are added **disabled**. If `regras.toml` was edited by hand and is invalid TOML, the page shows the parse error and asks for confirmation before the first save replaces the file.

Save uses an atomic write (temporary file + rename) with mode `0600`; the `clippit` config directory stays `0700`.

## Invalid file in the daemon

The daemon reloads `regras.toml` when its modification time changes. If the new content cannot be read or parsed
(for example, a half-edited TOML file), it logs a warning and **keeps the rules that were already active** instead of
dropping all of them: dropping them would also switch off discard rules. A rule that is individually invalid (bad
regex) is ignored on its own. Deleting the file removes all rules. If the file is invalid when the daemon starts, it
starts with no rules until the file becomes valid.

## Testing

Use **Settings → Privacy → Copy rules → Test…** with sample text and an app id. Results update as you type. The in-memory list (including unsaved edits) uses the same `MotorRegras` engine as the daemon.