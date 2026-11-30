"""Cliente IPC do cofre e orquestração da CLI `clippit-cofre`."""

from __future__ import annotations

import json
import os
import socket
import struct
import sys
from typing import Any, Optional

_CONECTAR_S = 5
_LER_S = 40
_MAX_ADICIONAR = 1 << 20  # 1 MiB
_MAX_SENHAS_STDIN = 64 << 10  # 64 KiB: até duas senhas de 256 caracteres cabem com folga


class ErroCli(Exception):
    def __init__(self, codigo: str, mensagem: str, *, extra: Optional[dict] = None):
        self.codigo = codigo
        self.mensagem = mensagem
        self.extra = extra or {}


def _caminho_ipc() -> str:
    isolado = os.environ.get("CLIPPIT_TESTE_ISOLADO") == "1"
    caminho = os.environ.get("CLIPPIT_IPC_PATH")
    if isolado and not caminho:
        raise ErroCli("bad_request", "Defina CLIPPIT_IPC_PATH nos testes isolados.")
    return caminho or "/tmp/clippit.sock"


def _pedido_json(pedido: Any) -> str:
    return json.dumps(pedido, ensure_ascii=False)


def _dono_do_socket_confere(sock: socket.socket) -> bool:
    """O nome do socket é "abstrato" e não tem permissão de arquivo: qualquer usuário da máquina pode ocupá-lo antes
    do daemon. No Linux o outro lado do `connect` é identificado pelas credenciais de quem fez o `listen`; só
    seguimos (e mandamos senha ou segredo) se for o nosso próprio usuário. Na dúvida, não confia."""
    try:
        bruto = sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("iII"))
        _pid, uid, _gid = struct.unpack("iII", bruto)
    except (OSError, struct.error):
        return False
    return uid == os.geteuid()


def enviar_ipc(pedido: Any) -> Any:
    nome = _caminho_ipc()
    buf = b""
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        sock.settimeout(_CONECTAR_S)
        try:
            sock.connect("\0" + nome)
        except (TimeoutError, OSError):
            raise ErroCli("daemon_offline", "O daemon do Clippit não está respondendo.") from None
        if not _dono_do_socket_confere(sock):
            raise ErroCli(
                "io",
                "O socket do Clippit está nas mãos de outro usuário; não enviei nada.",
            )
        sock.settimeout(_LER_S)
        try:
            sock.sendall((_pedido_json(pedido) + "\n").encode("utf-8"))
            while not buf.endswith(b"\n"):
                pedaco = sock.recv(65536)
                if not pedaco:
                    break
                buf += pedaco
                if len(buf) > 8 << 20:
                    raise ErroCli("io", "Resposta do daemon grande demais.")
        except TimeoutError:
            raise ErroCli("io", "O daemon demorou demais para responder.") from None
        except OSError:
            raise ErroCli("io", "Erro de comunicação com o daemon.") from None
    finally:
        sock.close()
    linha = buf.decode("utf-8", errors="replace").strip()
    if not linha:
        raise ErroCli("io", "Resposta vazia do daemon.")
    try:
        return json.loads(linha)
    except json.JSONDecodeError:
        raise ErroCli("io", "Resposta inválida do daemon.")


def _erro_vault(resposta: dict) -> None:
    err = resposta.get("VaultError")
    if not isinstance(err, dict):
        return
    codigo = str(err.get("code") or "io")
    mensagem = str(err.get("message") or "Erro no cofre.")
    raise ErroCli(codigo, mensagem)


def _estado_de_resposta(resposta: dict) -> dict:
    chave = "VaultStatusResponse"
    if chave not in resposta:
        _erro_vault(resposta)
        raise ErroCli("io", "Formato de estado inesperado.")
    st = resposta[chave]
    itens = st.get("items")
    return {
        "existe": bool(st.get("exists")),
        "destravado": bool(st.get("unlocked")),
        "itens": int(itens) if itens is not None else None,
        "auto_travar_min": int(st.get("auto_lock_minutes") or 0),
        "trava_em_s": int(st["locks_in_secs"]) if st.get("locks_in_secs") is not None else None,
    }


def _ler_stdin_limitado(limite: int, mensagem: str) -> bytes:
    """Lê o stdin até `limite` bytes: um pipe sem fim não pode encher a memória antes de a conferência rodar."""
    dados = sys.stdin.buffer.read(limite + 1)
    if len(dados) > limite:
        raise ErroCli("bad_request", mensagem)
    return dados


def _ler_senha_uma_linha() -> str:
    dados = _ler_stdin_limitado(_MAX_SENHAS_STDIN, "Senha grande demais.")
    if not dados:
        raise ErroCli("bad_request", "Falta a senha no stdin.")
    linhas = dados.split(b"\n", 1)
    return linhas[0].decode("utf-8")


def _ler_senhas_duas() -> tuple[str, str]:
    dados = _ler_stdin_limitado(_MAX_SENHAS_STDIN, "Senha grande demais.")
    if not dados:
        raise ErroCli("bad_request", "Falta a senha no stdin.")
    partes = dados.split(b"\n")
    if len(partes) < 2:
        raise ErroCli("bad_request", "Faltam senhas no stdin.")
    return partes[0].decode("utf-8"), partes[1].decode("utf-8")


def _ler_texto_eof() -> str:
    dados = _ler_stdin_limitado(_MAX_ADICIONAR, "Texto grande demais (máx. 1 MiB).")
    return dados.decode("utf-8")


def cmd_estado() -> dict:
    return _estado_de_resposta(enviar_ipc("VaultStatus"))


def cmd_criar() -> dict:
    senha = _ler_senha_uma_linha()
    return _estado_de_resposta(enviar_ipc({"VaultCreate": {"passphrase": senha}}))


def cmd_destravar() -> dict:
    senha = _ler_senha_uma_linha()
    return _estado_de_resposta(enviar_ipc({"VaultUnlock": {"passphrase": senha}}))


def cmd_travar() -> dict:
    return _estado_de_resposta(enviar_ipc("VaultLock"))


def cmd_listar() -> list:
    resposta = enviar_ipc("VaultList")
    _erro_vault(resposta)
    itens = resposta.get("VaultItems", {}).get("items") or []
    return [
        {
            "id": x["id"],
            "rotulo": x.get("label", ""),
            "origem": x.get("origin", ""),
            "criado_ms": x.get("created_ms", 0),
            "caracteres": x.get("chars", 0),
        }
        for x in itens
    ]


def cmd_obter(item_id: str) -> dict:
    resposta = enviar_ipc({"VaultGet": {"id": item_id}})
    _erro_vault(resposta)
    item = resposta.get("VaultItem")
    if not isinstance(item, dict):
        raise ErroCli("io", "Resposta inesperada ao obter item.")
    return {"id": item["id"], "rotulo": item.get("label", ""), "texto": item.get("text", "")}


def _adicionar_texto(texto: str, rotulo: str, origem: str) -> dict:
    resposta = enviar_ipc(
        {"VaultAddText": {"text": texto, "label": rotulo, "origin": origem}}
    )
    _erro_vault(resposta)
    add = resposta.get("VaultAdded")
    if not isinstance(add, dict):
        raise ErroCli("io", "Resposta inesperada ao adicionar.")
    return {"id": add["id"], "duplicado": bool(add.get("duplicate"))}


def cmd_adicionar(rotulo: str, origem: str) -> dict:
    texto = _ler_texto_eof()
    try:
        return _adicionar_texto(texto, rotulo, origem)
    finally:
        del texto


def _vault_feito(resposta: Any, acao: str) -> None:
    if resposta == "VaultDone":
        return
    if isinstance(resposta, dict):
        _erro_vault(resposta)
    raise ErroCli("io", f"Resposta inesperada ao {acao}.")


def cmd_remover(item_id: str) -> dict:
    _vault_feito(enviar_ipc({"VaultRemove": {"id": item_id}}), "remover")
    return {"ok": True}


def cmd_renomear(item_id: str, rotulo: str) -> dict:
    _vault_feito(enviar_ipc({"VaultRename": {"id": item_id, "label": rotulo}}), "renomear")
    return {"ok": True}


def cmd_trocar_senha() -> dict:
    atual, nova = _ler_senhas_duas()
    _vault_feito(
        enviar_ipc({"VaultChangePassphrase": {"current": atual, "new": nova}}),
        "trocar senha",
    )
    return {"ok": True}


def cmd_exportar(arquivo: str) -> dict:
    senha = _ler_senha_uma_linha()
    _vault_feito(
        enviar_ipc({"VaultExport": {"path": os.path.abspath(arquivo), "passphrase": senha}}),
        "exportar",
    )
    return {"ok": True}


def cmd_importar(arquivo: str) -> dict:
    senha = _ler_senha_uma_linha()
    resposta = enviar_ipc({"VaultImport": {"path": os.path.abspath(arquivo), "passphrase": senha}})
    _erro_vault(resposta)
    imp = resposta.get("VaultImported")
    if not isinstance(imp, dict):
        raise ErroCli("io", "Resposta inesperada ao importar.")
    return {"adicionados": int(imp.get("added", 0)), "ignorados": int(imp.get("skipped", 0))}


def cmd_candidatos() -> list:
    resposta = enviar_ipc("VaultCandidates")
    _erro_vault(resposta)
    itens = resposta.get("VaultCandidatesResponse", {}).get("items") or []
    return [
        {
            "ref": x.get("reference", ""),
            "origem": x.get("origin", ""),
            "caracteres": x.get("chars", 0),
            "previa": x.get("preview", ""),
            "motivo": x.get("reason", ""),
        }
        for x in itens
    ]


def _carregar_busca():
    import importlib.util
    from importlib.machinery import SourceFileLoader

    raiz = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    caminho = os.path.join(raiz, "clippit-busca")
    loader = SourceFileLoader("clippit_busca_orq", caminho)
    spec = importlib.util.spec_from_loader("clippit_busca_orq", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def _interpretar_ref(ref: str) -> tuple[str, str]:
    """Devolve (id para apagar, origem do cofre)."""
    ref = (ref or "").strip()
    if ref.startswith("p"):
        return ref, "fixado"
    if ref.startswith("h"):
        ref = ref[1:]
    try:
        int(ref)
    except ValueError:
        raise ErroCli("bad_request", "Referência inválida.")
    return ref, "historico"


def _texto_da_origem(busca, ref_apagar: str, origem: str) -> str:
    if origem == "fixado":
        pin = next((x for x in busca._pins() if x.get("id") == ref_apagar), None)
        if not pin:
            raise ErroCli("not_found", "Fixado não encontrado.")
        if pin.get("tipo") == "image" or pin.get("imagem"):
            raise ErroCli("bad_request", "Só é possível mover texto para o cofre.")
        return pin.get("texto") or ""
    try:
        eid = int(ref_apagar)
    except ValueError:
        raise ErroCli("bad_request", "ID de histórico inválido.")
    with busca._db() as c:
        row = c.execute(
            "SELECT content_type, content_text FROM clipboard_history WHERE id = ?",
            (eid,),
        ).fetchone()
    if not row:
        raise ErroCli("not_found", "Entrada do histórico não encontrada.")
    kind, texto = row
    if kind != "text":
        raise ErroCli("bad_request", "Só é possível mover texto para o cofre.")
    return texto or ""


def _referencias_do_texto(busca, texto: str, ref_escolhida: str) -> list[str]:
    """Todas as cópias em texto do mesmo segredo fora do cofre: os fixados e as linhas de texto do histórico.

    Apagar só a entrada escolhida deixaria o segredo à vista: a mesma coisa copiada duas vezes vira duas
    linhas, e um fixado convive com a linha de onde veio. A escolhida vem primeiro. Imagens (um print que mostre
    o segredo, com ou sem OCR) são outro conteúdo e ficam como estão.
    """
    refs = [ref_escolhida]
    # Espaços e quebras de linha nas pontas não mudam o segredo: a mesma chave copiada com e sem o "\n" final
    # (ou colada de um terminal) é a mesma coisa para quem a olha.
    alvo = texto.strip()
    if not alvo:
        return refs
    for pin in busca._pins():
        if pin.get("id") and pin.get("tipo") != "image" and not pin.get("imagem"):
            if (pin.get("texto") or "").strip() == alvo:
                refs.append(pin["id"])
    with busca._db() as c:
        # `instr` só afunila (as linhas que contêm o texto); quem decide é a comparação abaixo.
        for eid, conteudo in c.execute(
            "SELECT id, content_text FROM clipboard_history WHERE content_type = 'text' AND instr(content_text, ?) > 0",
            (alvo,),
        ):
            if (conteudo or "").strip() == alvo:
                refs.append(str(eid))
    return list(dict.fromkeys(refs))


def cmd_mover(ref: str, rotulo: str) -> dict:
    ref_apagar, origem_ipc = _interpretar_ref(ref)
    busca = _carregar_busca()
    texto = _texto_da_origem(busca, ref_apagar, origem_ipc)
    try:
        add = _adicionar_texto(texto, rotulo or "", origem_ipc)
        # Só depois de guardado: se guardar falhar, nada é apagado.
        refs = _referencias_do_texto(busca, texto, ref_apagar)
    finally:
        del texto
    apagou_tudo = True
    for r in refs:
        try:
            ok = busca.apagar(r)
        except Exception:
            ok = False
        apagou_tudo = apagou_tudo and bool(ok)
    if not apagou_tudo:
        raise ErroCli(
            "source_not_removed",
            "Guardei no cofre, mas não consegui apagar do histórico",
            extra={"id": add["id"]},
        )
    return {
        "id": add["id"],
        "duplicado": add["duplicado"],
        "apagado_do_historico": True,
        "copias_apagadas": len(refs),
    }


def imprimir_ok(dados: Any) -> None:
    sys.stdout.write(json.dumps(dados, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def imprimir_erro(erro: ErroCli) -> None:
    corpo = {"erro": {"codigo": erro.codigo, "mensagem": erro.mensagem}}
    corpo["erro"].update(erro.extra)
    sys.stdout.write(json.dumps(corpo, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def executar(argv: list[str]) -> int:
    try:
        if not argv:
            raise ErroCli("bad_request", "Comando ausente.")
        cmd = argv[0]
        if cmd == "estado":
            imprimir_ok(cmd_estado())
        elif cmd == "criar":
            imprimir_ok(cmd_criar())
        elif cmd == "destravar":
            imprimir_ok(cmd_destravar())
        elif cmd == "travar":
            imprimir_ok(cmd_travar())
        elif cmd == "listar":
            imprimir_ok(cmd_listar())
        elif cmd == "obter":
            if len(argv) < 2:
                raise ErroCli("bad_request", "Falta o id.")
            imprimir_ok(cmd_obter(argv[1]))
        elif cmd == "adicionar":
            rotulo, origem = "", "manual"
            i = 1
            while i < len(argv):
                if argv[i] == "--rotulo" and i + 1 < len(argv):
                    rotulo = argv[i + 1]
                    i += 2
                elif argv[i] == "--origem" and i + 1 < len(argv):
                    origem = argv[i + 1]
                    i += 2
                else:
                    raise ErroCli("bad_request", "Opção desconhecida em adicionar.")
            imprimir_ok(cmd_adicionar(rotulo, origem))
        elif cmd == "remover":
            if len(argv) < 2:
                raise ErroCli("bad_request", "Falta o id.")
            imprimir_ok(cmd_remover(argv[1]))
        elif cmd == "renomear":
            if len(argv) < 3:
                raise ErroCli("bad_request", "Falta id ou rótulo.")
            imprimir_ok(cmd_renomear(argv[1], argv[2]))
        elif cmd == "trocar-senha":
            imprimir_ok(cmd_trocar_senha())
        elif cmd == "exportar":
            if len(argv) < 2:
                raise ErroCli("bad_request", "Falta o arquivo.")
            imprimir_ok(cmd_exportar(argv[1]))
        elif cmd == "importar":
            if len(argv) < 2:
                raise ErroCli("bad_request", "Falta o arquivo.")
            imprimir_ok(cmd_importar(argv[1]))
        elif cmd == "candidatos":
            imprimir_ok(cmd_candidatos())
        elif cmd == "mover":
            if len(argv) < 2:
                raise ErroCli("bad_request", "Falta a referência.")
            rotulo = ""
            i = 2
            while i < len(argv):
                if argv[i] == "--rotulo" and i + 1 < len(argv):
                    rotulo = argv[i + 1]
                    i += 2
                else:
                    raise ErroCli("bad_request", "Opção desconhecida em mover.")
            imprimir_ok(cmd_mover(argv[1], rotulo))
        else:
            raise ErroCli("bad_request", f"Comando desconhecido: {cmd}")
        return 0
    except ErroCli as e:
        imprimir_erro(e)
        return 0