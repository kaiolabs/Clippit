"""Servidor MCP stdio do Clippit: lista e chama as ferramentas do registro via HTTP local."""

from __future__ import annotations

import json
import os
import sys
import urllib.error
import urllib.request

from clippit_ia import ferramentas_clippit as fc

_VERSAO = "0.1"
_LIMITE_TEXTO = 20000
_TIMEOUT = 55.0

_AGUARDANDO_ESCOLHA = "AGUARDANDO_ESCOLHA"
_AGUARDANDO_CONFIRMACAO = "AGUARDANDO_CONFIRMACAO"

_ORIENTACAO = {
    _AGUARDANDO_ESCOLHA: (
        "A pergunta foi mostrada ao usuário na tela do Clippit. "
        "Encerre a sua resposta agora e espere a escolha dele."
    ),
    _AGUARDANDO_CONFIRMACAO: (
        "O comando foi enviado para a tela do Clippit, onde o usuário confere e aperta Rodar. "
        "Diga isso em uma frase e encerre."
    ),
}


def _escrever_saida(objeto: dict) -> None:
    sys.stdout.write(json.dumps(objeto, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def _ler_token(caminho: str) -> str:
    if not caminho:
        return ""
    try:
        with open(caminho, encoding="utf-8") as f:
            return f.read().strip()
    except OSError:
        return ""


def _lista_ferramentas(registro: dict, acesso: str) -> list:
    saida = []
    for nome in fc.oferecidas(acesso):
        item = registro.get(nome)
        if not item:
            continue
        _fn, rotulo, descricao, props = item
        requeridos = list(props)[:1] if props else []
        saida.append({
            "name": nome,
            "description": descricao,
            "inputSchema": {"type": "object", "properties": props, "required": requeridos},
            "annotations": {
                "readOnlyHint": fc.somente_leitura(nome),
                "destructiveHint": False,
                "title": rotulo,
            },
        })
    return saida


def _traduzir_texto(texto: str) -> str:
    t = (texto or "").strip()
    if t in _ORIENTACAO:
        return _ORIENTACAO[t]
    if len(t) > _LIMITE_TEXTO:
        return t[:_LIMITE_TEXTO] + "…"
    return t


def _chamar_ponte(porta: int, token: str, ferramenta: str, argumentos: dict, acesso: str) -> tuple:
    corpo = json.dumps({"ferramenta": ferramenta, "args": argumentos or {}, "acesso": acesso}).encode()
    url = f"http://127.0.0.1:{porta}/tool"
    req = urllib.request.Request(
        url,
        corpo,
        {"Content-Type": "application/json; charset=utf-8", "X-Clippit-Token": token},
    )
    try:
        with urllib.request.urlopen(req, timeout=_TIMEOUT) as resp:
            dados = json.loads(resp.read().decode())
            return bool(dados.get("ok")), str(dados.get("texto") or "")
    except urllib.error.HTTPError as e:
        try:
            dados = json.loads(e.read().decode())
            return False, str(dados.get("texto") or f"Erro HTTP {e.code}")
        except Exception:
            return False, f"O Clippit não está respondendo (HTTP {e.code})."
    except urllib.error.URLError:
        return False, "O Clippit não está respondendo. O servidor parou ou ainda não subiu."
    except TimeoutError:
        return False, "A ferramenta do Clippit demorou demais (mais de 55 segundos)."
    except Exception:
        return False, "O Clippit não está respondendo."


def servir(registro: dict, *, porta: int, arquivo_token: str, acesso: str, versao: str = _VERSAO) -> None:
    """Laço NDJSON MCP (stdio). Diagnóstico só no stderr; nunca loga argumentos nem token."""
    nivel = str(acesso or "perguntar")
    token = _ler_token(arquivo_token)

    for linha in sys.stdin:
        linha = linha.strip()
        if not linha:
            continue
        try:
            mensagem = json.loads(linha)
        except ValueError:
            continue
        ident = mensagem.get("id")
        metodo = mensagem.get("method")
        if metodo == "initialize":
            params = mensagem.get("params") or {}
            _escrever_saida({
                "jsonrpc": "2.0",
                "id": ident,
                "result": {
                    "protocolVersion": params.get("protocolVersion", "2024-11-05"),
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "clippit", "version": versao},
                },
            })
        elif metodo == "notifications/initialized" or (metodo is None and ident is None):
            continue
        elif metodo == "ping":
            _escrever_saida({"jsonrpc": "2.0", "id": ident, "result": {}})
        elif metodo == "tools/list":
            _escrever_saida({
                "jsonrpc": "2.0",
                "id": ident,
                "result": {"tools": _lista_ferramentas(registro, nivel)},
            })
        elif metodo == "tools/call":
            params = mensagem.get("params") or {}
            nome = str(params.get("name") or "")
            args = params.get("arguments") or {}
            if not token:
                _escrever_saida({
                    "jsonrpc": "2.0",
                    "id": ident,
                    "result": {
                        "content": [{"type": "text", "text": "O Clippit não está respondendo (token ausente)."}],
                        "isError": True,
                    },
                })
                continue
            ok, texto = _chamar_ponte(porta, token, nome, args, nivel)
            texto = _traduzir_texto(texto)
            _escrever_saida({
                "jsonrpc": "2.0",
                "id": ident,
                "result": {
                    "content": [{"type": "text", "text": texto}],
                    "isError": not ok,
                },
            })
        elif ident is not None:
            _escrever_saida({
                "jsonrpc": "2.0",
                "id": ident,
                "error": {"code": -32601, "message": "Método não suportado"},
            })


if __name__ == "__main__":
    # Uso direto em testes: CLIPPIT_PORT, CLIPPIT_TOKEN_FILE, CLIPPIT_ACESSO.
    porta = int(os.environ.get("CLIPPIT_PORT", "18088"))
    arquivo = os.environ.get("CLIPPIT_TOKEN_FILE", "")
    acesso = os.environ.get("CLIPPIT_ACESSO", "perguntar")
    servir({}, porta=porta, arquivo_token=arquivo, acesso=acesso)