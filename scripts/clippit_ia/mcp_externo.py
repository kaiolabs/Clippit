"""Servidor MCP stdio para agentes externos (somente leitura, desligado por padrão)."""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import subprocess
import sys

from clippit_ia.redacao_documentos import trecho_tem_segredo

_VERSAO = "1.12.1"
_LIMITE_RESPOSTA = 60_000
_LIMITE_TEXTO_BUSCA = 600
_LIMITE_TEXTO_ITEM = 20_000
_LIMITE_SUBPROC = 20
_LIMITE_SEMANTICA = 45
_PROTO_VERSOES = frozenset({"2024-11-05", "2025-03-26", "2025-06-18"})
_OFF = frozenset({"false", "0", "nao", "não", "off", "desligado", "no"})

_MSG_DESLIGADO = (
    "O MCP externo do Clippit está desligado. Ligue em Configurações → Agentes externos."
)
_MSG_HIST_OFF = "Acesso ao histórico via MCP externo está desligado nas configurações."
_MSG_DOCS_OFF = (
    "Acesso a documentos via MCP externo está desligado ou os documentos não estão ativos."
)

try:
    from clippit_ia import auditoria
except ImportError:
    auditoria = None  # type: ignore[misc, assignment]

_ANNOT = {"readOnlyHint": True, "openWorldHint": False}

_TOOL_SCHEMAS: list[dict] = [
    {
        "name": "historico_buscar",
        "description": "Search clipboard history by literal text and optionally by meaning.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "consulta": {"type": "string", "description": "Search query"},
                "limite": {"type": "integer", "minimum": 1, "maximum": 20},
                "significado": {"type": "boolean"},
                "colecao": {"type": "string"},
                "app": {"type": "string"},
            },
            "required": ["consulta"],
        },
        "annotations": _ANNOT,
    },
    {
        "name": "historico_item",
        "description": "Fetch full text of one clipboard history item by id.",
        "inputSchema": {
            "type": "object",
            "properties": {"id": {"type": "integer"}},
            "required": ["id"],
        },
        "annotations": _ANNOT,
    },
    {
        "name": "documentos_buscar",
        "description": "Search indexed local documents and return matching snippets.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "consulta": {"type": "string"},
                "limite": {"type": "integer", "minimum": 1, "maximum": 8},
            },
            "required": ["consulta"],
        },
        "annotations": _ANNOT,
    },
    {
        "name": "clippit_status",
        "description": "Report which MCP data sources are enabled and indexed counts.",
        "inputSchema": {"type": "object", "properties": {}},
        "annotations": _ANNOT,
    },
]


def _escrever_saida(objeto: dict) -> None:
    sys.stdout.write(json.dumps(objeto, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def _config_dir() -> str:
    home = os.path.expanduser("~")
    return os.path.join(
        os.environ.get("XDG_CONFIG_HOME") or os.path.join(home, ".config"),
        "clippit",
    )


def _data_dir() -> str:
    return os.environ.get(
        "CLIPPIT_DATA_DIR",
        os.path.join(os.path.expanduser("~"), ".local", "share", "clippit"),
    )


def carregar_config() -> dict:
    cfg: dict = {}
    path = os.path.join(_config_dir(), "corretor.conf")
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.split("#", 1)[0].strip()
                if "=" in line:
                    k, v = (x.strip() for x in line.split("=", 1))
                    cfg[k] = v
    except OSError:
        pass
    return cfg


def config_on(cfg: dict, key: str, default: bool = True) -> bool:
    if key not in cfg:
        return default
    v = str(cfg.get(key, "")).strip().lower()
    if v in _OFF:
        return False
    if v in ("true", "1", "sim", "yes", "ligado", "on"):
        return True
    return default


def docs_ativo(cfg: dict) -> bool:
    v = str(cfg.get("docs_ativo", "false")).strip().lower()
    return v in ("true", "1", "sim", "yes", "ligado", "on")


def cmd_busca() -> str:
    env = os.environ.get("CLIPPIT_BUSCA_CMD", "").strip()
    if env:
        return env
    local = os.path.join(os.path.expanduser("~"), ".local", "bin", "clippit-busca")
    if os.access(local, os.X_OK):
        return local
    found = shutil.which("clippit-busca")
    if found:
        return found
    return os.path.join(os.path.dirname(os.path.dirname(os.path.realpath(__file__))), "clippit-busca")


def cmd_correct() -> str:
    env = os.environ.get("CLIPPIT_CORRECT_CMD", "").strip()
    if env:
        return env
    local = os.path.join(os.path.expanduser("~"), ".local", "bin", "clippit-correct")
    if os.access(local, os.X_OK):
        return local
    found = shutil.which("clippit-correct")
    if found:
        return found
    return os.path.join(os.path.dirname(os.path.dirname(os.path.realpath(__file__))), "clippit-correct")


def _sanitizar_linhas(texto: str) -> tuple[str, int]:
    if not texto:
        return "", 0
    linhas_ok: list[str] = []
    omitidas = 0
    for linha in texto.splitlines():
        if trecho_tem_segredo(linha):
            omitidas += 1
        else:
            linhas_ok.append(linha)
    out = "\n".join(linhas_ok)
    if omitidas:
        out = (out + "\n\n" if out else "") + f"[{omitidas} linha(s) omitida(s): pareciam segredos]"
    return out, omitidas


def _texto_parece_segredo(texto: str) -> bool:
    t = (texto or "").strip()
    if not t:
        return False
    if trecho_tem_segredo(t):
        return True
    linhas = [ln for ln in t.splitlines() if ln.strip()]
    if not linhas:
        return False
    return all(trecho_tem_segredo(ln) for ln in linhas)


def _cortar(texto: str, limite: int) -> str:
    t = texto or ""
    if len(t) <= limite:
        return t
    return t[: limite - 1] + "…"


def _run(cmd: list[str], *, stdin: str | None = None, timeout: int = _LIMITE_SUBPROC) -> tuple[int, str, str]:
    try:
        proc = subprocess.run(
            cmd,
            input=stdin,
            capture_output=True,
            text=True,
            timeout=timeout,
            shell=False,
        )
        return proc.returncode, proc.stdout or "", proc.stderr or ""
    except subprocess.TimeoutExpired:
        return -1, "", "timeout"
    except OSError as exc:
        return -1, "", str(exc)


def _historico_bruto(
    consulta: str,
    limite: int,
    colecao: str | None,
    app: str | None,
) -> list[dict]:
    busca = cmd_busca()
    args = [busca, "historico", "--limite", str(limite)]
    if colecao:
        args.extend(["--colecao", colecao])
    if app:
        args.extend(["--app", app])
    if consulta:
        # "--" sempre: o texto que o agente mandou nunca vira opção do clippit-busca.
        args.extend(["--", consulta])
    code, out, _ = _run(args)
    if code != 0:
        return []
    try:
        data = json.loads(out)
    except ValueError:
        return []
    return data if isinstance(data, list) else []


def _historico_ids(ids: list[int]) -> list[dict]:
    if not ids:
        return []
    busca = cmd_busca()
    id_str = ",".join(str(i) for i in ids)
    args = [busca, "historico", "--ids", id_str]
    code, out, _ = _run(args)
    if code != 0:
        return []
    try:
        data = json.loads(out)
    except ValueError:
        return []
    return data if isinstance(data, list) else []


def _texto_raw_item(item_id: int) -> tuple[str, bool]:
    busca = cmd_busca()
    code, out, _ = _run([busca, "texto", str(item_id)])
    if code != 0:
        return "", False
    try:
        data = json.loads(out)
    except ValueError:
        return "", False
    txt = str(data.get("texto") or "")
    if txt:
        return txt, True
    row = _item_db(item_id)
    if not row:
        return "", False
    kind, text, ocr = row
    if kind == "image":
        return (ocr or "").strip(), True
    return (text or "").strip(), True


def _item_db(item_id: int) -> tuple[str, str, str] | None:
    db = os.path.join(_data_dir(), "history.db")
    if not os.path.isfile(db):
        return None
    try:
        con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        row = con.execute(
            "SELECT content_type, content_text, ocr_text FROM clipboard_history WHERE id = ?",
            (item_id,),
        ).fetchone()
        con.close()
    except sqlite3.Error:
        return None
    if not row:
        return None
    return row[0], row[1] or "", row[2] or ""


def _texto_exibir_item(item: dict) -> str:
    if item.get("tipo") == "image" or item.get("imagem"):
        return (item.get("ocr") or "").strip()
    return (item.get("texto") or "").strip()


def _normalizar_item_busca(item: dict, *, por_significado: bool) -> dict | None:
    if item.get("fixado"):
        raw = _texto_exibir_item(item)
        if _texto_parece_segredo(raw):
            return None
    texto = _texto_exibir_item(item)
    texto, _ = _sanitizar_linhas(texto)
    texto = _cortar(texto, _LIMITE_TEXTO_BUSCA)
    origem = item.get("origem") or {}
    return {
        "id": item.get("id"),
        "quando": item.get("quando"),
        "formato": item.get("formato"),
        "app": origem.get("app") or origem.get("app_id") or "",
        "fixado": bool(item.get("fixado")),
        "texto": texto,
        "por_significado": bool(por_significado),
    }


def _significado_disponivel(cfg: dict) -> bool:
    return config_on(cfg, "ia", True) and config_on(cfg, "historico_semantico", True)


def ferramenta_historico_buscar(args: dict) -> tuple[bool, dict]:
    consulta = str(args.get("consulta") or "").strip()
    if not consulta:
        return False, {"erro": "Informe o parâmetro consulta."}
    try:
        limite = int(args.get("limite", 10))
    except (TypeError, ValueError):
        return False, {"erro": "limite inválido."}
    limite = max(1, min(20, limite))
    significado = args.get("significado")
    if significado is None:
        significado = True
    else:
        significado = bool(significado)
    colecao = args.get("colecao")
    colecao = str(colecao).strip() if colecao else None
    app = args.get("app")
    app = str(app).strip() if app else None

    cfg = carregar_config()
    literal = _historico_bruto(consulta, limite, colecao, app)
    vistos: set = set()
    saida: list[dict] = []
    for it in literal:
        chave = it.get("id")
        if chave in vistos:
            continue
        row = _normalizar_item_busca(it, por_significado=False)
        if row is None:
            continue
        vistos.add(chave)
        saida.append(row)

    if significado and _significado_disponivel(cfg):
        payload = json.dumps({"q": consulta, "limite": limite}, ensure_ascii=False)
        code, out, _ = _run(
            [cmd_correct(), "--semantica-historico"],
            stdin=payload,
            timeout=_LIMITE_SEMANTICA,
        )
        if code == 0:
            try:
                sem = json.loads(out)
            except ValueError:
                sem = {}
            ids_sem = []
            for x in (sem.get("itens") or []) if isinstance(sem, dict) else []:
                try:
                    if isinstance(x, dict) and x.get("id") is not None:
                        ids_sem.append(int(x["id"]))
                except (TypeError, ValueError):
                    continue
            if ids_sem:
                for it in _historico_ids(ids_sem):
                    chave = it.get("id")
                    if chave in vistos:
                        for row in saida:
                            if row.get("id") == chave:
                                row["por_significado"] = True
                        continue
                    row = _normalizar_item_busca(it, por_significado=True)
                    if row is None:
                        continue
                    vistos.add(chave)
                    saida.append(row)
                    if len(saida) >= limite:
                        break

    return True, {"itens": saida[:limite]}


def ferramenta_historico_item(args: dict) -> tuple[bool, dict]:
    if "id" not in args:
        return False, {"erro": "Informe o parâmetro id (inteiro)."}
    try:
        item_id = int(args["id"])
    except (TypeError, ValueError):
        return False, {"erro": "id deve ser um inteiro."}
    if item_id < 1:
        return False, {"erro": "id inválido."}
    texto, ok = _texto_raw_item(item_id)
    if not ok and not _item_db(item_id):
        return False, {"erro": f"Não há item no histórico com id {item_id}."}
    texto, _ = _sanitizar_linhas(texto)
    if _texto_parece_segredo(texto):
        return False, {"erro": "O conteúdo deste item parece um segredo e não pode ser exibido."}
    texto = _cortar(texto, _LIMITE_TEXTO_ITEM)
    return True, {"id": item_id, "texto": texto}


def ferramenta_documentos_buscar(args: dict) -> tuple[bool, dict]:
    consulta = str(args.get("consulta") or "").strip()
    if not consulta:
        return False, {"erro": "Informe o parâmetro consulta."}
    try:
        limite = int(args.get("limite", 5))
    except (TypeError, ValueError):
        return False, {"erro": "limite inválido."}
    limite = max(1, min(8, limite))
    payload = json.dumps({"q": consulta, "limite": limite}, ensure_ascii=False)
    code, out, err = _run([cmd_correct(), "--documentos-buscar"], stdin=payload)
    if code != 0:
        return False, {"erro": f"Não foi possível buscar nos documentos ({err or 'erro'})."}
    try:
        data = json.loads(out)
    except ValueError:
        return False, {"erro": "Resposta inválida do clippit-correct."}
    motivo = data.get("motivo")
    if motivo == "desligado":
        return False, {"erro": "Documentos desligados no Clippit."}
    itens_out: list[dict] = []
    for it in data.get("itens") or []:
        if not isinstance(it, dict):
            continue
        trecho, _ = _sanitizar_linhas(str(it.get("trecho") or ""))
        if trecho_tem_segredo(trecho):
            continue
        itens_out.append(
            {
                "arquivo": it.get("arquivo"),
                "trecho": trecho,
                "score": it.get("score"),
                "pagina": it.get("pagina"),
            }
        )
    return True, {"itens": itens_out}


def _contar_historico() -> int:
    db = os.path.join(_data_dir(), "history.db")
    if not os.path.isfile(db):
        return 0
    try:
        con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        n = con.execute("SELECT COUNT(*) FROM clipboard_history").fetchone()[0]
        con.close()
        return int(n)
    except sqlite3.Error:
        return 0


def ferramenta_status(_args: dict) -> tuple[bool, dict]:
    cfg = carregar_config()
    hist_on = config_on(cfg, "mcp_externo_historico", True)
    docs_on = config_on(cfg, "mcp_externo_documentos", True) and docs_ativo(cfg)
    sem = _significado_disponivel(cfg)
    doc_info = {"arquivos": 0, "trechos": 0}
    if docs_on:
        code, out, _ = _run([cmd_correct(), "--documentos-status"], stdin="{}")
        if code == 0:
            try:
                st = json.loads(out)
                doc_info["arquivos"] = int(st.get("arquivos") or 0)
                doc_info["trechos"] = int(st.get("trechos") or 0)
            except ValueError:
                pass
    return True, {
        "mcp_externo": True,
        "historico": hist_on,
        "documentos": docs_on,
        "historico_itens": _contar_historico(),
        "documentos_arquivos": doc_info["arquivos"],
        "documentos_trechos": doc_info["trechos"],
        "significado_disponivel": sem,
    }


def ferramentas_visiveis(cfg: dict) -> list[dict]:
    if not config_on(cfg, "mcp_externo", False):
        return []
    out: list[dict] = []
    hist = config_on(cfg, "mcp_externo_historico", True)
    docs = config_on(cfg, "mcp_externo_documentos", True) and docs_ativo(cfg)
    for t in _TOOL_SCHEMAS:
        if t["name"] == "clippit_status":
            out.append(t)
        elif t["name"].startswith("historico_") and hist:
            out.append(t)
        elif t["name"] == "documentos_buscar" and docs:
            out.append(t)
    return out


def _registrar_auditoria(nome: str, ok: bool, n: int) -> None:
    if not auditoria:
        return
    try:
        auditoria.registrar(
            "mcp",
            f"mcp_{nome}",
            f"{nome} ({n} resultados)",
            ok=ok,
        )
    except Exception:
        pass


def _chamar_ferramenta(nome: str, args: dict) -> tuple[bool, str]:
    cfg = carregar_config()
    if not config_on(cfg, "mcp_externo", False):
        return False, _MSG_DESLIGADO
    if nome.startswith("historico_") and not config_on(cfg, "mcp_externo_historico", True):
        return False, _MSG_HIST_OFF
    if nome == "documentos_buscar":
        if not config_on(cfg, "mcp_externo_documentos", True) or not docs_ativo(cfg):
            return False, _MSG_DOCS_OFF

    dispatch = {
        "historico_buscar": ferramenta_historico_buscar,
        "historico_item": ferramenta_historico_item,
        "documentos_buscar": ferramenta_documentos_buscar,
        "clippit_status": ferramenta_status,
    }
    fn = dispatch.get(nome)
    if not fn:
        return False, f"Ferramenta desconhecida: {nome}"

    ok, payload = fn(args or {})
    n = 0
    if isinstance(payload, dict):
        if "itens" in payload:
            n = len(payload.get("itens") or [])
        elif nome == "historico_item" and ok:
            n = 1
    _registrar_auditoria(nome, ok, n)
    texto = json.dumps(payload, ensure_ascii=False, indent=2)
    if len(texto) > _LIMITE_RESPOSTA:
        texto = texto[: _LIMITE_RESPOSTA - 30] + "\n…[resposta truncada]"
    return ok, texto


def cmd_testar() -> int:
    cfg = carregar_config()
    ligado = config_on(cfg, "mcp_externo", False)
    hist = config_on(cfg, "mcp_externo_historico", True)
    docs = config_on(cfg, "mcp_externo_documentos", True) and docs_ativo(cfg)
    busca = cmd_busca()
    correct = cmd_correct()
    tools = ferramentas_visiveis(cfg)
    linhas = [
        f"MCP externo: {'ligado' if ligado else 'desligado'}",
        f"Categoria histórico: {'ligada' if hist else 'desligada'}",
        f"Categoria documentos: {'ligada' if docs else 'desligada'}",
        f"Ferramentas visíveis: {len(tools)}",
        f"clippit-busca: {busca} ({'ok' if os.access(busca, os.X_OK) else 'não executável'})",
        f"clippit-correct: {correct} ({'ok' if os.access(correct, os.X_OK) else 'não executável'})",
    ]
    for ln in linhas:
        print(ln)
    pronto = ligado and os.access(busca, os.X_OK) and os.access(correct, os.X_OK)
    return 0 if pronto else 1


def _erro_rpc(ident, codigo: int, mensagem: str) -> None:
    _escrever_saida({"jsonrpc": "2.0", "id": ident, "error": {"code": codigo, "message": mensagem}})


def _tratar(mensagem: dict) -> None:
    """Responde a UMA mensagem JSON-RPC. Quem chama garante que `mensagem` é um objeto."""
    ident = mensagem.get("id")
    metodo = mensagem.get("method")
    if not isinstance(metodo, str):
        # Resposta do cliente a algo que a gente nunca pediu: não se responde a respostas.
        if ident is not None and "result" not in mensagem and "error" not in mensagem:
            _erro_rpc(ident, -32600, "Requisição inválida")
        return
    if metodo.startswith("notifications/"):
        return

    if metodo == "initialize":
        params = mensagem.get("params")
        params = params if isinstance(params, dict) else {}
        pv = params.get("protocolVersion", "2024-11-05")
        if pv not in _PROTO_VERSOES:
            pv = "2024-11-05"
        _escrever_saida({
            "jsonrpc": "2.0",
            "id": ident,
            "result": {
                "protocolVersion": pv,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "clippit", "version": _VERSAO},
            },
        })
    elif metodo == "ping":
        _escrever_saida({"jsonrpc": "2.0", "id": ident, "result": {}})
    elif metodo == "tools/list":
        cfg = carregar_config()
        _escrever_saida({
            "jsonrpc": "2.0",
            "id": ident,
            "result": {"tools": ferramentas_visiveis(cfg)},
        })
    elif metodo == "tools/call":
        params = mensagem.get("params")
        params = params if isinstance(params, dict) else {}
        nome = str(params.get("name") or "")
        args = params.get("arguments") or {}
        if not isinstance(args, dict):
            args = {}
        try:
            ok, texto = _chamar_ferramenta(nome, args)
        except Exception as e:
            # Um erro dentro da ferramenta não pode derrubar o servidor: o agente recebe `isError`.
            ok, texto = False, f"A ferramenta falhou ({type(e).__name__}). Tente de novo ou veja o Clippit."
        _escrever_saida({
            "jsonrpc": "2.0",
            "id": ident,
            "result": {
                "content": [{"type": "text", "text": texto}],
                "isError": not ok,
            },
        })
    elif metodo in ("resources/list", "prompts/list"):
        _escrever_saida({
            "jsonrpc": "2.0",
            "id": ident,
            "result": {"resources": []} if metodo == "resources/list" else {"prompts": []},
        })
    elif ident is not None:
        _erro_rpc(ident, -32601, "Método não suportado")


def servir() -> None:
    for linha in sys.stdin:
        linha = linha.strip()
        if not linha:
            continue
        try:
            mensagem = json.loads(linha)
        except ValueError:
            continue
        # Lotes (lista), números, texto… não são mensagens que a gente entenda: ignora, sem cair.
        if not isinstance(mensagem, dict):
            continue
        try:
            _tratar(mensagem)
        except BrokenPipeError:
            return  # o agente fechou a conversa
        except Exception:
            ident = mensagem.get("id")
            if ident is not None:
                try:
                    _erro_rpc(ident, -32603, "Erro interno do Clippit")
                except Exception:
                    return
