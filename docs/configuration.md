# Configuration

Most settings are in the **Clippit settings app** (open "Clippit" from the app menu). This page lists
every option for people who prefer editing files. Both files live in `~/.config/clippit/` and are
re-read automatically: no restart needed, except where noted.

With the Home Manager module, set these keys in Nix instead: `programs.clippit.settings` for
`corretor.conf` and `programs.clippit.historySettings` for `config.toml` (see the README, "Nix and
NixOS"). Cloud provider drop-ins (`~/.config/clippit/provedores.d/`) can be managed with
`programs.clippit.providers` (see [AI providers](#ai-providers) below).

A `config.toml` may set only some keys; the rest takes the defaults below.

## `corretor.conf` — extension, AI and shortcuts

Plain `key = value` lines; `#` starts a comment. Every key is optional.

### Turning the AI on and off

| Key | Default | Meaning |
|---|---|---|
| `ia` | `true` | `false` turns the whole AI off: no model ever loads, the spell checker uses only the dictionary. |
| `ia_chat` | `true` | AI chat (Alt+I and `?` in the launcher). |
| `ia_acoes` | `true` | Actions on the selected text (Alt+A). |
| `ia_assistente` | `true` | Reply assistant (Alt+K) and what it learns about people. |
| `ia_corretor` | `true` | `false` = spell checker with the dictionary only. |
| `ia_doutor` | `true` | The doctor sends new errors to the AI (known problems are fixed either way). |

Same switches in the settings app: **Artificial intelligence** (the first page of that section).

### AI and models

| Key | Default | Meaning |
|---|---|---|
| `device` | `auto` | Where the AI runs: `auto` (NVIDIA GPU only when it has room, otherwise CPU), `nvidia`, `amd`, `intel`, `cpu`. |
| `model_gpu` | `~/.local/share/clippit/models/Qwen3.5-4B-Q4_K_M.gguf` | Model used on the GPU. |
| `model_cpu` | `~/.local/share/clippit/models/Qwen3.5-0.8B-Q4_K_M.gguf` | Model used on the CPU (game mode, busy GPU, or no GPU). |
| `model` | — | If set, overrides both of the above. |
| `modelo_corretor`, `modelo_chat`, `modelo_assistente`, `modelo_acoes`, `modelo_doutor` | — (default model) | Which model runs each AI feature. Empty, a path (`/…`, `~/…`, `.…`) or anything without `:` = **local** GGUF (default GPU/CPU models when empty). `provedor:modelo` = **remote** provider (only the first `:` splits; the provider id `local` is reserved for llama-server). `modeloA\|modeloB` after the colon lists fallbacks tried in order (on OpenRouter they become the `models` array). Switching between tasks with different local models reloads llama-server (a few seconds). Remote tasks do not load a local file for that job. |
| `esforco_corretor`, `esforco_chat`, `esforco_assistente`, `esforco_acoes`, `esforco_doutor` | — (the program's own default) | Reasoning effort of each AI task when its model runs on a subscription program (Claude Code, Codex): `low`, `medium`, `high`, `xhigh`, `max`… — the levels a model accepts are the ones the program lists for it, shown in the model picker. Empty = the program decides. Only a plain lowercase word is ever sent (never an option); providers without the setting ignore it. Set it from the picker: a level the model does not accept makes the program fail. |
| `acesso_chat` | `perguntar` | How much the chat's subscription program (Claude Code, Codex) may do on this computer with its own tools: `perguntar` (looks things up freely, asks in the chat before changing anything), `leitura` (read-only, never asks: anything that needs a change is refused), `edicoes` (Claude Code only: edits files in your home folder without asking, asks for the rest), `automatico` (Codex: sandbox workspace-write with automatic review; Claude Code: `auto` permission mode), `total` (no limits and no questions). A level the program does not offer falls back to `perguntar`. Set it in the model picker, with **Chat com a IA** selected. |
| `agente_completo` | `false` | When `false` (default), the chat agent runs with a lean Codex/Claude Code config: Clippit's MCP only, no personal plugins, hooks, memories or extra MCP servers (faster turns). When `true`, the agent also uses everything enabled in the person's own Codex/Claude Code configuration. |
| `modo_chat` | `conversa` | `conversa`: the chat talks to the subscription program, shows what it does and asks for approval inside the chat. `terminal`: opens the program in a terminal with your question instead. Only for programs that offer it. |
| `model_embed` | `Qwen3-Embedding-0.6B-Q8_0.gguf` | Embedding model for the reply assistant's similarity search. |
| `pastas_modelos` | — | Extra folders (comma-separated) to look for `.gguf` files. Already searched: the Clippit models folder, `~/models`, LM Studio, the Hugging Face and llama.cpp caches. |
| `model_visao` | the `mmproj-…-F16.gguf` matching `model_gpu` | Vision projector so the GPU model can read screenshots. |
| `visao` | `true` | Allow vision (only on the GPU, only with enough free VRAM). |
| `llama_dir` | newest `~/.local/share/clippit/llama.cpp/llama-*`, then `llama-server` in `PATH` | Folder with `llama-server`. |
| `threads` | empty (half of the CPU cores, 2–8) | CPU threads for the model. Empty or missing = automatic; or an integer from 1 up to your core count (capped at 8). |
| `cpu_mask` | — | Pin the model to some cores, e.g. `555` = performance cores of a hybrid Intel CPU. |
| `idle_seconds` | `60` | The model unloads after this many seconds without use (e.g. 30, 60, 120, 300, 900, 3600). `0` never unloads for idleness — the model stays in RAM/VRAM until you unload it or change this setting. |
| `especulativo` | `false` | Speculative decoding with the small model (no gain measured on Qwen 3.5). |

Pick each feature's model in the settings app (**Artificial intelligence → Features**: every row has a button with
the model it uses), download models and choose the default ones for the GPU and the CPU in **Artificial
intelligence → Local models**, or do it from the terminal:

```bash
clippit-correct --modelos               # catalog, downloaded files, current choice (JSON)
clippit-correct --baixar qwen3.5-2b     # download a model from the catalog
clippit-correct --hf-arquivos unsloth/Qwen3.5-9B-GGUF   # list the .gguf files of any Hugging Face repo
clippit-correct --baixar-url https://huggingface.co/.../model.gguf   # download any .gguf
clippit-correct --instalar-llama vulkan # (re)install the AI engine; or "cpu"
clippit-correct --stop                  # unload now so the next use picks up the change
```

`--stop` never cuts a question that is being answered: the server finishes the answer (up to 4 minutes) and
then unloads. It also ends a `llama-server` that Clippit itself left behind on its own ports (18087 and
18089), for example after a crash: a model left like that would otherwise keep the next one from starting.
Clippit never touches a `llama-server` that is on another port, or that belongs to another user.

Any GGUF model that `llama-server` can run works. In **Settings → Artificial intelligence → Features** every
feature's model menu has **Choose a file (.gguf)…** (any `.gguf` on your disk), and **Local models → Download
models** accepts a Hugging Face link or repository name.

In **Settings → Artificial intelligence → Cloud and subscriptions** you can turn cloud use on, connect
subscriptions, manage API keys and see which features use a provider (the model of each feature is picked in
**Features**). The cloud switch and its limits are keys of `corretor.conf` (table below); API keys are
**not** — they never go in that file (see "API keys" below).

### Cloud consent and limits

| Key | Default | Meaning |
|---|---|---|
| `nuvem` | `false` | Global consent for cloud AI. While `false`, **none of your content** (typed text, files, screenshots, chat history) is sent to cloud providers in any mode — including **terminal** chat mode, which now respects this switch. With cloud off, Clippit also makes **no automatic calls** to providers: subscription usage limits (Claude Code, Codex) are only fetched live when cloud is on; when off, the UI shows the last stored values (`limites_ao_vivo: false` in the settings JSON). Actions **you** start in the app (Test key, Refresh model list, Sign in with OpenRouter, Install a program) talk only to that provider or site and do not send your conversation content. Web search, news, rates and weather when **you** ask are separate (see Privacy in the README). |
| `nuvem_limite_dia` | `500` | Maximum cloud **requests** per calendar day (local midnight). `0` = no limit. Negative or invalid values fall back to `500`. A request counts when it is sent (retries and fallback models count once); one that fails for lack of connection is given back. |
| `nuvem_fallback_local` | `true` | If a cloud call fails and a local model could handle the task, try the local model. |
| `openrouter_negar_coleta` | `false` | When `true`, OpenRouter requests include `provider.data_collection = deny`. |

### AI providers

The built-in catalog lives in the package (`openrouter`, `openai`, `anthropic`, `gemini`, `groq`,
`together`, `mistral`, `deepseek`, `ollama`, `lmstudio`, `cli-claude`, `cli-codex`, …). You can add
or override providers with one JSON object per file in `~/.config/clippit/provedores.d/*.json`. The
file name is only for your organisation; the provider `id` inside the file is what `provedor:modelo`
uses. Same `id` as a built-in entry **merges** over the built-in; a new `id` adds a custom provider.

Each file follows the same fields as the catalog (`id`, `nome`, `protocolo` `openai` \| `anthropic` \|
`cli`, `base_url` with `https` required except `localhost`/LAN, `auth`, `modelos`, `capacidades`,
`compat`, …). Validation errors appear in **Settings → Artificial intelligence → Cloud and subscriptions**. `"nuvem": false` only
holds for this computer and the local network (`localhost`, `192.168.x.x`, `10.x.x.x`…): a provider
whose address is on the internet always counts as cloud, whatever the file says, so it cannot get around
the cloud switch and the daily limit.

Example — private OpenAI-compatible server, key in a secrets file (agenix, sops, etc.), never in
`corretor.conf`:

```json
{
  "id": "interno",
  "nome": "Servidor interno",
  "protocolo": "openai",
  "base_url": "https://ia.interno.exemplo/v1",
  "auth": {
    "tipo": "bearer",
    "arquivo": "/run/agenix/clippit-interno.key"
  }
}
```

Then set e.g. `modelo_chat = interno:meu-modelo` in `corretor.conf`.

**API keys** never belong in `corretor.conf`, logs, command lines, or the Nix store. Lookup order:

1. System keyring (Secret Service: GNOME Keyring, KWallet, KeePassXC…; through `secret-tool`, package
   `libsecret`) — attributes `application=clippit`, `provider=<id>` (saved from the settings app).
   Compositors without GNOME (Hyprland, Sway, niri) often have no Secret Service running: then the
   settings app offers the file in step 3.
2. `auth.arquivo` in the provider JSON — path to a file containing only the key (typical for agenix/sops).
3. `~/.config/clippit/segredos/<id>.key` — created only when Keyring is unavailable and you allow file
   storage in the app (directory `0700`, file `0600`).
4. Environment — names in `auth.env` from the catalog (e.g. `OPENROUTER_API_KEY`), or
   `CLIPPIT_<ID>_API_KEY` with the id in uppercase and `-` replaced by `_`.

The settings app never gets the whole key back: a saved key is shown shortened, with its first and last
characters around stars (`sk-or-********9f2c`; a very short key shows only stars), together with where it
came from (keyring, the file Clippit keeps, your own `auth.arquivo`, or the environment). **Trocar**
replaces it (a key saved in the app wins over the others) and **Remover…** deletes what Clippit stored
(keyring or its file). A key that comes from `auth.arquivo` or from the environment is yours: Clippit only
reads it, so there is no **Remover…** for it.

**Usage and caches** (not in `corretor.conf`):

- ~/.local/state/clippit/uso-nuvem.json — daily cloud usage (requests and tokens per provider/task);
  resets at local midnight.
- ~/.cache/clippit/modelos-<id>.json — cached model list per provider (about 1 hour).

**Remote spell checker:** cloud corrector calls use a short timeout (~8 s), no automatic retries; on
failure the result falls back to the dictionary only, or to the local model when it is already loaded
and `nuvem_fallback_local` is on.

**Choosing a model:** **Choose a cloud model…** in a feature's model menu (**Settings → Artificial
intelligence → Features**), and **Choose…** / **Choose models…** on a provider row (**Cloud and subscriptions**),
open the **Choose model** window. Pick the provider at the top
(each one shows whether it is ready, has no key, or is not installed), search by name or id, narrow the list
to free models or to those with tools or vision, and sort by name, lowest price or largest context. Context
and prices (US$ per million tokens) are shown only when the provider reports them. The one the task uses
today is marked **In use** and selected when the list opens. Searching and filtering never call the provider:
the whole list is fetched once (**Refresh list** fetches it again; it is otherwise kept for about an
hour). Models that have no fixed price, such as OpenRouter's routers, show "—". Nothing is written until
**Use this model**, and if cloud AI is still off that is when Clippit asks for your OK.

**One model for many tasks, or a different one for each:** **Use in** lists the five tasks (each with what it
uses today) and you tick as many as you like. The same model can serve the chat and the text actions, and two
tasks can use different models — or the same model with different effort levels — from the same provider; every
task keeps its own `modelo_<tarefa>` and `esforco_<tarefa>`. With more than one task ticked the button reads
**Use in N tasks** and writes them all at once (all or nothing); a task that already uses the model is left
alone. Because of that, with several tasks ticked the effort level only goes to the tasks that switch models:
to give each task its own level, save one task at a time. The line beside the button says what will happen, or
why the button is off. In **Features**, each feature's model menu also offers **Same as another feature** to copy a
model (and its effort) that another feature already uses, and a row says so when its model needs the cloud and the
cloud is off or when the spell checker's model is too slow. The corrector is listed too, but it stays off for
subscription programs (Codex, Claude Code): they are too slow to correct while you type.

**Model version and effort (Claude Code, Codex):** the list is not written by hand: Clippit asks the
program you already have, the same way its own model menu is filled, so a new model shows up without
updating Clippit. For Claude Code that is the `initialize` request of its `stream-json` mode (no prompt
reaches the model, so it uses none of your quota; the account data in that answer is dropped on the spot);
for Codex it is `codex debug models` (the catalog it keeps for your account, falling back to the one
built in). Each model comes with the effort levels it accepts (for example `low`, `medium`, `high`,
`xhigh`, `max`; Opus 4.6 has no `xhigh`, Haiku 4.5 has none at all), and the picker shows an **Effort** menu
for the selected model. Apelidos such as `opus` follow the newest version of the family ("mais recente");
a fixed version such as `claude-opus-4-7` stays put. The level is saved per task as `esforco_<tarefa>` next
to `modelo_<tarefa>` and reaches the program as `--effort <nível>` (Claude Code) or
`-c model_reasoning_effort="<nível>"` (Codex). The level belongs to the model beside it: when the task
already uses the selected model, only the level changed and **Use this model** saves just the new level;
switching the task to a local model (or back to **Default**) clears the level. **Settings → Artificial
intelligence → Features** shows it under the model name ("Claude Code · effort High"; "Program default"
is the model the program picks for your account). If the program does not answer, the picker
shows the short list from the catalog and says so.

**Chat with Claude Code and Codex:** in the launcher chat, these programs work like in the terminal with
**their own** shell and sandbox, **plus** Clippit's tools over a local MCP server (`clippit-correct --mcp`)
that forwards calls to the running Clippit server (`POST /tool`, token in a `0600` file — never on the command
line). Clippit's own tools (windows, volume, notes, tasks, open app/site, type into the field, screenshot,
clipboard history…) run **without** an approval card at every access level except **read-only** (`leitura`):
that is what Clippit is for. Tools that change files or quit programs still need **Run** on the Clippit side.
At `acesso_chat = leitura`, only read-only tools are available; mixed tools are restricted to list/read actions.
`executar_comando` and `traduzir` are not on MCP (the agent uses its own shell and translation).
**Web read tools** (`pesquisar_web`, `abrir_pagina`, news, weather, exchange rates) run on the Clippit server,
outside the Codex/Claude Code sandbox, with whatever query text the agent chooses — treat them as network
output. `abrir_pagina` only opens **public** URLs: local network and loopback addresses are refused. The agent
may read the clipboard and copied history when it calls the matching tools. The empty chat screen describes what
the chosen access level allows (`acesso_chat`); approvals in the chat are **Permit / Permit for this conversation
/ Deny**, last 10 minutes, and a new question clears a pending approval. **Enter** only confirms an approval or
**Run** after a **0.6 s** guard so a key pressed by habit does not approve by mistake. When a confirm-type tool
returns a pending command, the launcher shows **Run**; resending with `confirmado` runs the command and feeds the
output back into the same agent thread. When the launcher sends a `conversa` id,
Clippit keeps the program process warm for about 10 minutes and only sends the new question (not the whole chat
log again). After that, or when you change model, effort or access level, it resumes the same thread by id
(stored in `~/.local/state/clippit/agente-sessoes.json`); persistent Codex threads appear in the Codex session list
as **Clippit · …**. Empty `conversa` keeps the old behaviour: one-shot session and full history in the prompt.
Subscription CLIs use `esforco_<tarefa>` when set; when empty, Clippit picks a low default per task (`low` for chat,
assistant and actions, `medium` for the doctor) instead of inheriting the program's personal maximum. **Access
levels:** `perguntar` (default), `leitura`, `edicoes` (Claude Code only), `automatico`, `total`. **`modo_chat`:**
`conversa` or `terminal`. If you set the corrector to a slow subscription CLI (e.g. Codex “same as chat”), Clippit
falls back to the local model or Hunspell and writes `$XDG_RUNTIME_DIR/clippit-correct/corretor-aviso` so the
launcher shows why instead of “Corrector unavailable”. An older program without agent mode falls back to text-only.
The footer shows who answers (`Codex · gpt-6-luna · esforço Baixo`). `clippit-correct --ia-rotulos` prints labels
(JSON).

**Images and files in the chat steps:** everything the agent does is a step in the chat (generating an image,
looking at one, editing a file, running a command, waiting), and what it made shows up under its step: an
image (Codex's image generation, a picture Claude Code writes…) as a thumbnail that opens in the default viewer,
any other file it created or edited as a chip that opens its **folder** (never the file itself, so a script the
agent wrote cannot run from a click). A file that is gone shows dimmed. Only files that exist are listed: at
most 6 per step, and an image over 20 MiB becomes a chip. An image the final answer mentions by path (`/tmp/a.png`
or `![alt](/tmp/a.png)`) and that was saved during that turn gets a step of its own when no step showed it; a
markdown image whose address is empty or broken is removed from the text. On a reply with an image and no sources,
the **copy** shortcut (Ctrl+Enter) copies the image itself to the clipboard. The GNOME extension and Quickshell
show the same.

**Projects (`projetos.json`):** `~/.config/clippit/projetos.json` maps folders to optional `acesso`, `esforco`,
`modelo` and `instrucoes` (only for chat). The server picks the project from the explicit `projeto` field on
`/ask` or the longest path prefix matching an attachment. Missing or invalid file = no projects.

**Account and limits:** `clippit-correct --provedor-conta <id>` prints JSON (always exit 0): login state, masked
e-mail, plan, usage windows and credits when available. Limits are cached in
`~/.local/state/clippit/limites-<provedor>.json` after each agent turn when the program reports them.

**Local Clippit server (`127.0.0.1:18088`):** refuses requests that carry a browser `Origin` header, `Host` values
other than `127.0.0.1:18088` / `localhost:18088`, and bodies larger than **32 MiB**. The agent `/tool` bridge still
requires the token file.

**CLI bridges (experimental):** `cli-claude` and `cli-codex` run the official `claude` and `codex`
programs you signed into with your subscription; Clippit does not read their tokens. Different tasks can use
the same model or different models from the same provider (pick per feature in **Artificial intelligence → Features**). No Clippit
tools and no images on this path. Check the provider terms before automated use. Claude Pro/Max and ChatGPT
Plus subscriptions do **not** include API keys.

In **Settings → Artificial intelligence → Cloud and subscriptions → Subscriptions** each program shows its
next step as one button:

- **Install** — shows the exact command first and runs it only after you agree. It runs the vendor's
  own installer (`curl -fsSL https://claude.ai/install.sh | bash`, `curl -fsSL
  https://chatgpt.com/codex/install.sh | sh`); nothing else is ever executed: the addresses are fixed
  in the catalog, the script must start with `#!` and stay small, it needs no `sudo`, and it is
  stopped after 15 minutes. Progress and errors appear on the row.
- **Sign in** — runs the program's own login (`claude auth login`, `codex login`) and opens the browser.
- **Choose models…** — once it is installed and signed in.

The session that starts the settings app rarely has `~/.local/bin` in `PATH`, so Clippit also looks in
the usual places: `PATH`, `~/.local/bin`, npm/bun/volta/cargo/pnpm folders, every `nvm`/`fnm` node
version, Homebrew, and the Claude Code and Codex extensions of Cursor and VS Code. The row says where
it found the program and which version it is. `clippit-correct --provedor-instalar <id>` and
`--provedor-entrar <id>` are the same actions for the terminal.

With Home Manager, use `programs.clippit.providers.<id>` instead of hand-written files (the attribute
name is the `id`). Point `auth.arquivo` at a secret path — the key itself stays out of the store.

### Corrector and assistant

| Key | Default | Meaning |
|---|---|---|
| `ativo` | `true` | Show the spell-check badge next to text fields. |
| `mostrar_indicador` | `true` | Show the Clippit icon in the top bar (pause capture, open history/AI, game mode). Set `false` in the icon menu or here; takes effect on the next extension load or hot reload. |
| `verificar_modo` | `digitando` | When to run checks: `digitando` (after a pause while typing), `frase` (finished sentences or text the cursor left), `manual` (only when you click the badge or use the suggestions shortcut). |
| `verificar_sozinho` | `true` | Legacy switch written together with `verificar_modo`. When `false` (and synonyms like `off`, `desligado`), checks are **always manual** — even if `verificar_modo` says `digitando` or `frase`. When `true`, `verificar_modo` applies (`digitando`, `frase`, `manual`; empty or invalid → `digitando`). |
| `pausa_ms` | `500` | Milliseconds to wait after you stop typing before a check (`150`–`3000`; used in `digitando` mode). |
| `trecho_palavras` | `16` | How many words around the cursor to send per check (`6`–`40`; smaller = faster, larger = more context). |
| `corrigir_ortografia` | `true` | Suggest spelling fixes. |
| `corrigir_acentos` | `true` | Suggest accent fixes. |
| `corrigir_pontuacao` | `true` | Suggest punctuation fixes. |
| `corrigir_maiusculas` | `true` | Suggest capitalization fixes. |
| `corrigir_girias` | `true` | Expand casual abbreviations (e.g. “vc” → “você”). |
| `idiomas_corretor` | `pt,en` | Hunspell languages treated as correct: `pt`, or `pt,en` (recommended). |
| `apps_ignorados` | — | Comma-separated names where the badge is hidden (lowercase, trimmed). On **GNOME**, each entry matches the `.desktop` id without the suffix **or** the window class. On **Hyprland/Sway with Quickshell**, an entry matches the focused window's app id, its class **or** its title. |
| `selo_tamanho` | `normal` | Badge size: `compacto` (icon only), `normal`, `grande`. `grande` and the settings below apply only on **GNOME**; on Hyprland/Sway the badge comes from `clippit-wl` and ignores size and placement. |
| `selo_posicao` | `abaixo` | Badge placement on GNOME: `abaixo` (default, below/to the right of the cursor) or `acima`. Ignored on Hyprland/Sway (see `selo_tamanho`). |
| `selo_some_ok` | `0` | Seconds after showing “no errors” before hiding the badge (`0` = never hide; up to `60`). |
| `aprender` | `true` | Learn from accepted fixes and sent replies (stored locally). |
| `historico_semantico` | `true` | Semantic search in clipboard history (launcher / HTTP `/semantica/historico`). Requires AI on and the embedding model. Toggle in **Settings → Artificial intelligence → Documents and search → Find clipboard items by meaning** (no effect while AI is off in **Artificial intelligence**). The vector cache stores only hashes and embeddings (never clipboard text), file mode `0600`; turning this off, turning AI off, clearing the whole history, or `clear_on_exit` deletes it. Items removed by `auto_delete_days`, by the history size limit, or by deleting them in the launcher are pruned from it within the hour (immediately for a manual delete). |
| `docs_ativo` | `false` | Opt-in local RAG over your files (`/documentos/*` routes and launcher “Perguntar aos documentos”). Toggle (**Ask my documents**) in **Settings → Artificial intelligence → Documents and search**. Accepts `true`, `1`, `yes`, `on`, `sim`, `ligado` (case-insensitive). |
| `docs_pastas` | — | Colon-separated folders to index (e.g. `~/Documentos:~/notas`), managed in **Settings → Artificial intelligence → Documents and search → Folders**; **Index now** refreshes the local index (`clippit-correct --documentos-indexar`). Hidden dirs, `.git`, `node_modules`, credential-like filenames (`.env*`, `.pem`, `id_rsa`, names with `senha`/`password`/`token`/`secret`…), symlinks that leave the folder and paths matching `SECRET_PATH` are skipped, and any line that looks like a secret is dropped (never masked) before indexing. Turning `docs_ativo` off deletes the index. `/documentos/perguntar` also returns `modelo` (short label) and `nuvem` (whether document chunks were sent to a remote chat provider). |
| `nomes` | — | How you appear in chats, comma-separated (`Maria Silva, Maria`), so the assistant knows which messages are yours. |
| `pastas_projetos` | — | Extra folders (comma-separated) where the AI looks for your git projects; your home folder is always searched. |
| `voz_modelo` | `small` | faster-whisper model for dictation (`tiny`, `base`, `small`, `medium`…). |
| `voz_idioma` | `pt` | Dictation language. |
| `ditado_global` | `false` | Opt-in global dictation: system shortcut records locally and pastes in the focused field (or sends to the AI chat when `ditado_modo=ia` or when using `atalho_ditar_ia`). Microphone only while active; audio lives only under `$XDG_RUNTIME_DIR/clippit-corretor/` (`0600`) and is deleted after use or cancel. |
| `ditado_modo` | `texto` | Default action for `atalho_ditado_global`: `texto` = paste in the focused app; `ia` = open the AI chat and send the transcription as the question. |
| `ditado_limpar` | `false` | Before pasting/sending, run a short local AI pass (punctuation, remove hesitations; no inventing). On failure, the raw transcription is used. With a **cloud** chat provider, the transcribed text is sent to that provider for cleanup. |
| `brave_api_key` | — | Optional Brave Search key for fuller web results (otherwise DuckDuckGo). Store here or in the app, **not** in `programs.clippit.settings` on Nix. |

### Shortcuts

The extension checks these every 2 seconds and swaps the shortcut live. Values use the GTK accelerator
format; `desligado` disables a shortcut. Easier: **Settings → Shortcuts → Change**.

| Key | Default | Action |
|---|---|---|
| `atalho_lancador` | `<Alt>space` | Open the launcher |
| `atalho_ia` | `<Alt>i` | Open the AI chat |
| `atalho_acoes` | `<Alt>a` | Actions on the selected text |
| `atalho_assistente` | `<Alt>k` | Reply assistant |
| `atalho_modo_jogo` | `<Control><Shift>e` | Toggle game mode |
| `atalho_ocr_regiao` | `<Control><Alt>r` | Select a screen region and copy its text (OCR). Off unless `ocr_regiao=true`. |
| `ocr_regiao` | `false` | Read text from a screen region you drag. **Opt-in:** captures part of the screen locally; the PNG lives only in `$XDG_RUNTIME_DIR/clippit-corretor/` (mode `0600`) and is deleted right after use. Only the copied text can enter clipboard history (normal privacy rules). **Settings → General → Images.** |
| `atalho_captura` | `<Alt>p` | Take a screenshot: drag an area, mark it up, copy or save it (`clippit-captura`). Reserved only while `captura` is not `false`. |
| `captura` | `true` | The screenshot tool, **on by default**: nothing is captured until you press the shortcut, and `false` turns it off and frees the shortcut for other apps. The screen is captured and edited locally; nothing is uploaded. The AI actions of the tool (read text, hide sensitive data, ask, translate) follow the same local/cloud rules as the chat. Folder, format and AI actions: `[captura]` in `config.toml`. **Settings → General → Screenshot.** |
| `atalho_sugestoes` | `<Alt>o` | Open the spell-check suggestions |
| `atalho_aplicar` | `<Alt>s` | Apply all corrections |
| `atalho_ajuste` | `<Alt>f` | Type an adjustment in the reply assistant |
| `atalho_emoji` | `<Alt>e` | Open the emoji picker |
| `atalho_fila_modo` | `<Alt>q` | Toggle collect mode: each new copy goes to the paste queue |
| `atalho_fila_proximo` | `<Alt>n` | Paste the next item from the queue |
| `atalho_ditado_global` | `<Control><Alt>v` | Global dictation (only when `ditado_global=true`). Press again to transcribe; Esc cancels and deletes the recording (90 s max). |
| `atalho_ditar_ia` | `desligado` | Optional extra shortcut: always sends the transcription to the AI chat (only when `ditado_global=true`). |
| `atalho_snippets` | `<Alt>semicolon` | Open the snippets list |
| `atalho_historico` | `<Alt>c` | Open the clipboard history (read by the Quickshell interface; GNOME uses its own custom shortcut) |
| `atalhos_globais` | `true` | Quickshell interface only: `false` leaves the always-on shortcuts (launcher, AI, actions, history, assistant, game mode) to the compositor config, which calls `clippit-shell <function>` |

Shortcuts that only work **inside the launcher** (same format; `desligado` disables them; also in
**Settings → Shortcuts**). Keys that don't type anything (`Tab`, `Escape`, `Delete`, `F1`…) can be used alone.
The modifiers must match exactly (`<Control><Shift>n` is not `<Control>n`); a modifier the extension doesn't
know (`<Hyper>`, `<Mod2>`) disables the shortcut. Two shortcuts can share a key: both actions run.

| Key | Default | Action |
|---|---|---|
| `atalho_fechar` | `Escape` | Close the launcher. On GNOME an AI answer in progress keeps running in the background (a notification says when it is done); in the Quickshell interface the first press still stops the answer |
| `atalho_parar` | `<Shift>Escape` | Stop the AI answer in progress (GNOME extension) |
| `atalho_lado` | `<Alt>c` | Open or close the clipboard list beside the launcher |
| `atalho_copiar` | `<Control>Return` | Enter with these modifiers copies instead of pasting. It must use Enter and at least one modifier; anything else falls back to the default |
| `atalho_voltar` | `BackSpace` | Back to the start (only with an empty field when it has no modifier) |
| `atalho_ditado` | `<Alt>v` | Dictation in the AI chat |
| `atalho_nova_conversa` | `<Control>n` | New AI conversation |
| `atalho_conversas` | `<Control>h` | Previous AI conversations |
| `atalho_transformar` | `Tab` | Transform the selected history item |
| `atalho_fixar` | `<Control>p` | Pin or unpin (history and emoji) |
| `atalho_categoria` | `Tab` | Next emoji category (Shift goes back) |
| `atalho_apagar` | `<Control>Delete` | Delete (history and conversations) |
| `atalho_ampliar` | `<Control>space` | Enlarge the preview |
| `atalho_colar_texto` | `<Control><Shift>t` | Paste history item as plain text |
| `atalho_colar_html` | `<Control><Shift>h` | Paste with HTML formatting (when stored) |
| `atalho_cor_hex` | `<Control>1` | Copy a color item as hex |
| `atalho_cor_rgb` | `<Control>2` | Copy a color item as `rgb(...)` |
| `atalho_cor_hsl` | `<Control>3` | Copy a color item as `hsl(...)` |
| `atalho_copiar_caminhos` | `<Control><Shift>c` | Copy file paths as text |
| `atalho_fila_adicionar` | `<Control><Shift>q` | Add the selected history item to the queue |
| `atalho_colecao_ant` | `<Control>bracketleft` | Previous collection chip in history |
| `atalho_colecao_prox` | `<Control>bracketright` | Next collection chip in history |
| `atalho_fila_subir` | `<Alt>Up` | Move queue item up (queue view, empty field) |
| `atalho_fila_descer` | `<Alt>Down` | Move queue item down (queue view, empty field) |
| `atalho_fila_limpar` | `<Control><Shift>Delete` | Clear the paste queue |
| `atalho_fila_colar_todos` | `<Control><Shift>Return` | Paste all queued items in order |
| `atalho_menu_acoes` | `<Control>k` | Open the full action list for the selected history or queue item |

Alt+C (history) is a GNOME custom shortcut; change it in **Settings → Shortcuts** or in GNOME Settings →
Keyboard.

### Example

```ini
device = auto
model_gpu = ~/.local/share/clippit/models/Qwen3.5-4B-Q4_K_M.gguf
model_cpu = ~/.local/share/clippit/models/Qwen3.5-0.8B-Q4_K_M.gguf
nomes = Maria Silva, Maria
pastas_projetos = ~/dev
atalho_ia = <Super>i
```

### External agents (MCP)

Read-only stdio MCP server (`clippit-mcp`) for **your own** Claude Code, Cursor, or Codex — not the agent launched from Clippit chat. Off by default.

| Key | Default | Meaning |
|---|---|---|
| `mcp_externo` | `false` | Master switch. While `false`, `tools/list` is empty and `tools/call` is refused. **Settings → Artificial intelligence → External agents.** |
| `mcp_externo_historico` | `true` | Allow clipboard history tools (`historico_buscar`, `historico_item`) when `mcp_externo` is on. |
| `mcp_externo_documentos` | `true` | Allow `documentos_buscar` when `mcp_externo` is on (also requires `docs_ativo=true`). |

See [mcp.md](mcp.md) for tools, client setup, and limits. Test locally with `clippit-mcp --testar`. For automated tests only: `CLIPPIT_BUSCA_CMD`, `CLIPPIT_CORRECT_CMD` override script paths; both programs respect `CLIPPIT_DATA_DIR` and `XDG_*`.

### Launcher extras

Two small additions to the launcher search. Both run locally; nothing here sends data anywhere.

| Key | Default | Meaning |
|---|---|---|
| `devtools` | `true` | Developer toolbox in the launcher (`>` or command **Ferramentas de desenvolvedor**): JSON, Base64, URL, hashes (SHA-256/SHA-1/MD5 via `GLib.Checksum`), UUID v4 (from the system random generator), timestamps, case transforms, JWT decode (read-only, no signature check), counts. Purely local JS; entries over ~1 MiB are rejected. Turn off in **Settings → Launcher**. |
| `cofre` | `true` | Vault UI in the GNOME launcher: encrypted file for secrets (text only); **not** full-history encryption. Open via command **Cofre** or `atalho_cofre` when set. |
| `cofre_limpar_copia_s` | `30` | After copying a vault secret to the clipboard, clear the clipboard after this many seconds **only if** the text is still unchanged (`0` = never). |
| `atalho_cofre` | `desligado` | Global shortcut to open the vault in the launcher (only when `cofre=true`). |
| `navegador_busca` | `false` | Opt-in: show matching browser bookmarks (and optional history) in the root launcher search (`clippit-busca navegador`, read-only, no network). Does **not** add results to clipboard history or the semantic index. Firefox's `places.sqlite` and Chromium's `History` are read from a temporary copy (the browser keeps the original locked) made in a private `0700` folder under `$XDG_RUNTIME_DIR` (the system temp folder if that is missing) and deleted right after the query. URLs with credentials or sensitive query/fragment parameters are dropped. |
| `navegador_historico` | `false` | Also search browser **history** (Chromium `History`, Firefox `moz_places`) when `navegador_busca=true`. Off by default; enable only if you accept the extra privacy exposure. |

For automated tests only: `CLIPPIT_NAVEGADOR_RAIZ` points the browser search at fake browser profiles.

### Screenshot tool

`clippit-captura` is a program of its own (not part of the launcher or the extension), so it works the same on every
desktop. It is on by default and nothing is captured until you press the key; `captura = false` (**Settings → General →
Screenshot**) turns it off and frees `Alt+P` (`atalho_captura`) for other apps. While it is on, Clippit takes that key on
GNOME, Hyprland and Sway. On niri, KDE and X11 bind any key to `clippit-captura` (or `clippit-shell captura`) in your
own config. Pressing the key again while the tool is open closes it.

On GNOME the screen is photographed the instant you press the key, before the tool starts, so what disappears when a
new window appears is still in the picture: Clippit's own launcher, history or assistant panel (which step aside when
the tool shows up, so they never sit on top of the frozen picture or hold the keyboard), a menu, a tooltip.

The screen is frozen by the first of these methods that works:

- `gnome`: GNOME with the Clippit extension. The extension takes the picture inside the shell (one per monitor), with
  no permission prompt.
- `grim`: Hyprland, Sway, niri and other wlroots compositors (never on GNOME). Needs `grim`.
- `portal`: everything else (KDE, X11…) and the last fallback, through `org.freedesktop.portal.Screenshot`; it may ask
  for permission the first time.

Drag to choose an area and adjust it by its handles; there is one window per monitor. Keys:

- `Ctrl+A` selects the whole monitor. The arrows move the area 1 px (`Ctrl`: 10 px); with `Shift` they resize it.
- `V` `P` `L` `A` `R` `E` `H` `T` `M` `N` pick the tool: select and move, pencil, line, arrow, rectangle, ellipse,
  highlighter, text, mosaic, numbered steps. `+` and `-` change the thickness; colour and fill are in the toolbar.
- `Ctrl+Z` undoes; `Ctrl+Shift+Z` or `Ctrl+Y` redoes.
- `Enter` or `Ctrl+C` copies the image (with what you drew). Then the tool closes, unless `captura.fechar_ao_copiar`
  is `false`.
- `Ctrl+S` saves in `captura.pasta` and `Ctrl+Shift+S` lets you choose where. Files are named
  `Clippit 2026-12-31 23-59-59.png` (`.jpg` with `captura.formato = "jpg"`).
- `Esc` closes one thing at a time (open text, a drawing in progress, the AI panel) and then the tool.

The AI actions in the toolbar (`captura.ia_acoes`) always work on the flattened selection, exactly what would be copied:

- **Read the text** reads it with Tesseract, locally, and copies it.
- **Hide sensitive data** finds emails, phone numbers, CPF/CNPJ, card numbers and keys in that text and puts black
  bars over them. Check before copying; `Ctrl+Z` undoes all the bars at once.
- **Ask the AI** opens a panel with a question box and quick buttons (describe, explain an error, extract data,
  summarize, translate). It shows first where the question goes, `Local · model` or `Cloud · provider · model`; with a
  cloud model it says the selected image will be sent to that provider, and nothing is sent before you click.
  A model that can see images looks at the picture; otherwise it answers from the text read from it and says so.
- **Translate** opens the same panel with the question already written (into English, or into Brazilian Portuguese
  if the text is already English). With a local model it is sent at once; with a cloud model it waits for your click
  (Send, or the Translate button, which lights up).

They run through `clippit-correct` (`--ocr-caixas`, `--ver-imagem`, and `--ver-imagem-destino` for the line that says
where the question would go) with the models, the cloud switch (`nuvem`) and the daily limit of the chat: with
`nuvem = false` the panel says so and nothing is sent to a cloud provider. Mosaic and black bars replace the pixels
under them in the image that comes out; they are only undoable until you copy or save.

The picture of the screen lives in memory and, for a moment, in a `0700` folder under `$XDG_RUNTIME_DIR/clippit-captura/`
that is deleted right after (leftovers from a program that died are swept on the next start). There is no upload and no
share link. What you copy is a normal image on the clipboard, so the history can keep it under the usual privacy rules
(`privacy.enable_image_capture`).

Command line, for other launchers and for testing:

```text
clippit-captura                         freeze the screen and start
clippit-captura --imagem a.png[,b.png]  open existing images in a normal window instead of the screen
clippit-captura --metodo grim           force gnome, grim or portal
clippit-captura --selecao X,Y,W,H --saida out.png   save that area (logical pixels, first monitor) and exit
```

For automated tests only: `CLIPPIT_CAPTURA_CORRECT` points the AI actions at another program.

**If `Alt+P` feels slow**, a timeline of one opening shows where the time goes. On GNOME, create the flag file (it
lives in `$XDG_RUNTIME_DIR`, so it disappears at logout), press `Alt+P`, and read the journal:

```text
mkdir -p "$XDG_RUNTIME_DIR/clippit-captura" && touch "$XDG_RUNTIME_DIR/clippit-captura/depurar"
journalctl --user -b -o cat | grep -E 'captura: \+|clippit-captura: \+'
rm "$XDG_RUNTIME_DIR/clippit-captura/depurar"      # when you are done
```

`captura: +N ms …` lines come from the extension and `clippit-captura: +N ms …` lines from the program. Both count
from the instant the key was really pressed (the timestamp the Shell gives the shortcut), so they read as one story:
the key reaching the extension, the pictures taken and handed over, the program launched and ready, its windows
built, presented and drawn, the launcher put away, and a line `o Shell ficou N ms sem responder` for any stretch where
the Shell itself stood still. Without the flag nothing is printed. The same timeline for the program alone, counted
from its own start: `CLIPPIT_CAPTURA_DEBUG=1 clippit-captura` in a terminal.

### AI activity log

| Key | Default | Meaning |
|---|---|---|
| `atividade_registro` | `true` | Record what the AI changes on the computer (notes, moves, volume…). When `false`, nothing is written to `~/.local/share/clippit/atividade/registro.jsonl`. |
| `atividade_dias` | `30` | How many days of activity entries to keep (older lines are dropped on the next write). Set `0` to keep everything until you clear the log. |

## `config.toml` — history (daemon and popup)

Created on first run. The settings app edits the useful parts (**General**). The daemon reads it on
start: restart it after editing by hand (`systemctl --user restart clippit`).

| Section / key | Default | Meaning |
|---|---|---|
| `general.max_history_items` | `100` | Items kept; older ones are removed. |
| `general.poll_interval_ms` | `200` | How often the clipboard is checked. |
| `general.max_text_size` | `10485760` | Larger texts are not saved (bytes). |
| `privacy.ignore_sensitive_apps` | `true` | Master switch for password hints, ignored apps and C1 `sensivel` / `proprio`. |
| `privacy.ignored_apps` | see below | Substrings matched (case-insensitive) against C1 `app_id` or `wm_class`. Default list includes KeePassXC, Bitwarden, 1Password, Enpass, Proton Pass, LastPass, Dashlane, Keeper, Buttercup, Seahorse, `org.gnome.World.Secrets`, `com.belmoussaoui.Authenticator`. |
| `privacy.detect_secrets` | `true` | Do not save text that looks like a private key, cloud key/token, or valid card number (whole string / single line only). JWTs are **not** blocked. |
| `privacy.clear_on_exit` | `false` | On daemon exit (logout / `SIGTERM`), delete non-pinned history (pinned copies in `fixados.json` stay). |
| `privacy.auto_delete_days` | `0` | Delete items older than N days on start and every hour (`0` = off). Pinned entries kept. |
| `privacy.enable_image_capture` | `true` | Save copied images and screenshots. |
| `privacy.max_image_size_mb` | `10` | Larger images are not saved. |
| `history.store_source_title` | `true` | Save the focused window title with each new item (contrato C1 `titulo`, ≤ 120 chars). |
| `history.store_html` | `true` | When the clipboard offers `text/html`, store it in `clipboard_meta` for paste-with-formatting. |
| `features.enable_ocr` | `true` | Read the text in images so you can search for it. |
| `ocr.languages` | `por+eng` | Tesseract languages. |
| `captura.pasta` | empty | Folder where the screenshot tool saves files. Empty means `Clippit` inside your Pictures folder; `~` is accepted. |
| `captura.formato` | `png` | File type of saved screenshots: `png` or `jpg`. |
| `captura.fechar_ao_copiar` | `true` | Close the screenshot tool right after copying or saving. |
| `captura.ia_acoes` | `true` | Show the AI actions (read text, hide sensitive data, ask, translate) in the screenshot toolbar. |
| `vault.auto_lock_minutes` | `5` | Minutes without use until the vault locks itself (`0` = only when you lock it or the screen locks). |
| `ui.language` | `en` | Language of the settings app and popup (`pt`, `en`). |
| `ui.show_notifications` | `true` | Notify on each copy (popup only). |
| `hotkeys.show_history_modifier` / `show_history_key` | `alt` / `c` | The history shortcut. |

### Privacy and history behaviour

- **`x-kde-passwordManagerHint`**: On Xwayland, GNOME exposes Wayland “secret” MIME types as X11 TARGETS. The daemon reads TARGETS when **new** clipboard content appears; if that atom is present, nothing is stored (advisory only — apps may omit it).
- **C1** `$XDG_RUNTIME_DIR/clippit/fonte-copia.json`: recent events (≤ 3 s) supply `sensivel`, `proprio`, and source app for the same rules.
- **C2** `$XDG_RUNTIME_DIR/clippit/captura-pausada`: while the file exists (empty = indefinite, or `{"ate_ms":…}` until time), no new items are saved.

### Search by meaning and documents

- **Derived data is history too.** The vector cache of *Search by meaning* and the document index are built from what you copied or wrote. The cache is erased when you clear the whole history, on clear on exit, or when you turn the feature off; items removed by `auto_delete_days`, the history size limit, or deleting them in the launcher are pruned from it within the hour (immediately for a manual delete). Clipboard text is never written to the vector cache; the document index keeps only the text of the files you chose, in `0600` files inside a `0700` folder.
- **Local only.** Embeddings and answers come from the local models. The only way document text leaves the machine is a cloud model chosen for the chat (`nuvem` on): the retrieved passages go to that provider and the answer says so (`nuvem: true`).
- **Quality.** Search by meaning uses a small embedding model (Qwen3-Embedding-0.6B). Results are best-effort: they come *after* the literal matches under **Por significado**, the model works best with sentences, and a single word in another language or a very short technical term may miss. With fewer than 16 indexed items the ranking is plain similarity; from 16 items on the average vector of your history is subtracted first, which removes the "everything looks similar to short generic items" effect (measured on 178 synthetic items: precision 0.47 → 0.60, recall 0.41 → 0.46).
- **Test knobs.** `CLIPPIT_PORT`, `CLIPPIT_EMBED_PORT` and `CLIPPIT_LLAMA_PORT` move the local server, the embedding server and the chat model server away from `18088`, `18087` and `18089`, so tests never touch a running Clippit. They are environment variables, not `corretor.conf` keys.

### Copy rules

Rules live in **`$XDG_CONFIG_HOME/clippit/regras.toml`** (not in `config.toml`). Edit them in **Settings → Privacy → Copy rules** (list with summaries, live regex validation, reorder, suggestions, and a test dialog) or by hand. The daemon applies them after privacy checks and before writing to history; it reloads the file when its modification time changes (at most one check every 2 seconds). Rules change what is saved in history only; the clipboard contents stay as copied. See [rules.md](rules.md) for the schema, actions, limits, and invalid-file handling. The optional **`reescrever`** field is not applied by the daemon yet.
