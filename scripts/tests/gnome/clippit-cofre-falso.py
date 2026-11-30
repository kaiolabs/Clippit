#!/usr/bin/env -S python3 -I
"""clippit-cofre falso para fumaça headless (mesmo contrato JSON da CLI real)."""
from __future__ import annotations

import hashlib
import json
import os
import sys
import time

AUTO = 5


def _state_path() -> str:
    p = os.environ.get("COFRE_FALSO_STATE")
    if p:
        return p
    data = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    return os.path.join(data, "clippit", "cofre-falso.json")


def _log_path() -> str:
    p = os.environ.get("COFRE_FALSO_LOG")
    if p:
        return p
    return os.path.join(os.path.dirname(_state_path()), "cofre-falso-calls.jsonl")


def _log(cmd: str, extra: dict | None = None) -> None:
    path = _log_path()
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    linha = {"ts_ms": int(time.time() * 1000), "cmd": cmd}
    if extra:
        linha.update(extra)
    with open(path, "a", encoding="utf-8") as f:
        f.write(json.dumps(linha, ensure_ascii=False) + "\n")


def _load() -> dict:
    path = _state_path()
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {
            "existe": False,
            "destravado": False,
            "senha": None,
            "itens": [],
            "auto_travar_min": AUTO,
            "tentativas": 0,
            "candidatos": [
                {
                    "ref": "h1",
                    "origem": "historico",
                    "caracteres": 16,
                    "previa": "sk••••••••••••••",
                    "motivo": "parece chave de API",
                    "texto": "sk-falso-historico",
                }
            ],
        }


def _save(st: dict) -> None:
    path = _state_path()
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(st, f)


def _hash(pw: str) -> str:
    return hashlib.sha256(pw.encode("utf-8")).hexdigest()


def _estado(st: dict) -> dict:
    return {
        "existe": bool(st.get("existe")),
        "destravado": bool(st.get("destravado")),
        "itens": len(st.get("itens", [])) if st.get("destravado") else None,
        "auto_travar_min": int(st.get("auto_travar_min", AUTO)),
        "trava_em_s": None,
    }


def _erro(codigo: str, mensagem: str, **extra) -> None:
    body = {"erro": {"codigo": codigo, "mensagem": mensagem, **extra}}
    print(json.dumps(body, ensure_ascii=False))
    sys.exit(0)


def _precisa_destravado(st: dict) -> None:
    if not st.get("existe"):
        _erro("no_vault", "Ainda não há cofre.")
    if not st.get("destravado"):
        _erro("locked", "O cofre está travado.")


def _senha_stdin() -> str:
    return sys.stdin.readline().rstrip("\n")


def _duas_linhas() -> tuple[str, str]:
    dados = sys.stdin.buffer.read()
    partes = dados.split(b"\n")
    if len(partes) < 2:
        _erro("bad_request", "Faltam senhas no stdin.")
    return partes[0].decode("utf-8"), partes[1].decode("utf-8")


def _texto_stdin() -> str:
    return sys.stdin.read()


def main(argv: list[str]) -> int:
    if not argv:
        _erro("bad_request", "Comando?")
    cmd = argv[0]
    st = _load()

    if cmd == "estado":
        _log("estado")
        print(json.dumps(_estado(st), ensure_ascii=False))
        return 0

    if cmd == "criar":
        _log("criar")
        pw = _senha_stdin()
        if len(pw) < 8:
            _erro("weak_passphrase", "A senha precisa ter pelo menos 8 caracteres.")
        if st.get("existe"):
            _erro("vault_exists", "Já existe um cofre.")
        st = {
            "existe": True,
            "destravado": True,
            "senha": _hash(pw),
            "itens": st.get("itens", []),
            "candidatos": st.get("candidatos", []),
            "auto_travar_min": AUTO,
            "tentativas": 0,
        }
        _save(st)
        print(json.dumps(_estado(st), ensure_ascii=False))
        return 0

    if cmd == "destravar":
        _log("destravar")
        if not st.get("existe"):
            _erro("no_vault", "Ainda não há cofre.")
        pw = _senha_stdin()
        if st.get("senha") != _hash(pw):
            st["tentativas"] = int(st.get("tentativas", 0)) + 1
            _save(st)
            if st["tentativas"] >= 5:
                _erro("rate_limited", "Muitas tentativas. Espere um pouco.")
            _erro("wrong_passphrase", "Senha incorreta.")
        st["destravado"] = True
        st["tentativas"] = 0
        _save(st)
        print(json.dumps(_estado(st), ensure_ascii=False))
        return 0

    if cmd == "travar":
        _log("travar")
        if st.get("existe"):
            st["destravado"] = False
            _save(st)
        print(json.dumps(_estado(st), ensure_ascii=False))
        return 0

    if cmd == "listar":
        _log("listar")
        _precisa_destravado(st)
        out = [
            {
                "id": it["id"],
                "rotulo": it.get("rotulo", ""),
                "origem": it.get("origem", "manual"),
                "criado_ms": it.get("criado_ms", 0),
                "caracteres": len(it.get("texto", "")),
            }
            for it in st.get("itens", [])
        ]
        print(json.dumps(out, ensure_ascii=False))
        return 0

    if cmd == "obter":
        _log("obter", {"id": argv[1] if len(argv) > 1 else ""})
        _precisa_destravado(st)
        if len(argv) < 2:
            _erro("bad_request", "Falta o id.")
        for it in st.get("itens", []):
            if it["id"] == argv[1]:
                print(
                    json.dumps(
                        {"id": it["id"], "rotulo": it.get("rotulo", ""), "texto": it.get("texto", "")},
                        ensure_ascii=False,
                    )
                )
                return 0
        _erro("not_found", "Item não encontrado.")
        return 0

    if cmd == "adicionar":
        _log("adicionar")
        _precisa_destravado(st)
        rotulo, origem = "Sem rótulo", "manual"
        i = 1
        while i < len(argv):
            if argv[i] == "--rotulo" and i + 1 < len(argv):
                rotulo = argv[i + 1]
                i += 2
            elif argv[i] == "--origem" and i + 1 < len(argv):
                origem = argv[i + 1]
                i += 2
            else:
                i += 1
        texto = _texto_stdin()
        dup = next((x for x in st.get("itens", []) if x.get("texto") == texto), None)
        if dup:
            print(json.dumps({"id": dup["id"], "duplicado": True}, ensure_ascii=False))
            return 0
        nid = f"v{len(st.get('itens', [])) + 1}-{int(time.time() * 1000)}"
        st.setdefault("itens", []).append(
            {"id": nid, "rotulo": rotulo, "texto": texto, "origem": origem, "criado_ms": int(time.time() * 1000)}
        )
        _save(st)
        print(json.dumps({"id": nid, "duplicado": False}, ensure_ascii=False))
        return 0

    if cmd == "remover":
        _log("remover", {"id": argv[1] if len(argv) > 1 else ""})
        _precisa_destravado(st)
        if len(argv) < 2:
            _erro("bad_request", "Falta o id.")
        antes = len(st.get("itens", []))
        st["itens"] = [x for x in st.get("itens", []) if x["id"] != argv[1]]
        if len(st["itens"]) == antes:
            _erro("not_found", "Item não encontrado.")
        _save(st)
        print(json.dumps({"ok": True}, ensure_ascii=False))
        return 0

    if cmd == "renomear":
        _log("renomear")
        _precisa_destravado(st)
        if len(argv) < 3:
            _erro("bad_request", "Falta id ou rótulo.")
        for it in st.get("itens", []):
            if it["id"] == argv[1]:
                it["rotulo"] = argv[2]
                _save(st)
                print(json.dumps({"ok": True}, ensure_ascii=False))
                return 0
        _erro("not_found", "Item não encontrado.")

    if cmd == "trocar-senha":
        _log("trocar-senha")
        _precisa_destravado(st)
        atual, novo = _duas_linhas()
        if st.get("senha") != _hash(atual):
            _erro("wrong_passphrase", "Senha atual incorreta.")
        if len(novo) < 8:
            _erro("weak_passphrase", "A senha precisa ter pelo menos 8 caracteres.")
        st["senha"] = _hash(novo)
        _save(st)
        print(json.dumps({"ok": True}, ensure_ascii=False))
        return 0

    if cmd == "exportar":
        _log("exportar", {"path": argv[1] if len(argv) > 1 else ""})
        _precisa_destravado(st)
        if len(argv) < 2:
            _erro("bad_request", "Falta o arquivo.")
        path = os.path.abspath(argv[1])
        if os.path.exists(path):
            _erro("bad_request", "O arquivo já existe.")
        _senha_stdin()
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"itens": st.get("itens", [])}, f)
        print(json.dumps({"ok": True}, ensure_ascii=False))
        return 0

    if cmd == "importar":
        _log("importar")
        _precisa_destravado(st)
        if len(argv) < 2:
            _erro("bad_request", "Falta o arquivo.")
        path = os.path.abspath(argv[1])
        _senha_stdin()
        try:
            with open(path, encoding="utf-8") as f:
                dados = json.load(f)
        except OSError:
            _erro("io", "Não consegui ler o arquivo.")
        add, ign = 0, 0
        for it in dados.get("itens", []):
            texto = it.get("texto", "")
            if any(x.get("texto") == texto for x in st.get("itens", [])):
                ign += 1
                continue
            nid = f"imp-{add}-{int(time.time() * 1000)}"
            st.setdefault("itens", []).append({**it, "id": nid, "origem": "importado"})
            add += 1
        _save(st)
        print(json.dumps({"adicionados": add, "ignorados": ign}, ensure_ascii=False))
        return 0

    if cmd == "candidatos":
        _log("candidatos")
        lista = [
            {k: c[k] for k in ("ref", "origem", "caracteres", "previa", "motivo")}
            for c in st.get("candidatos", [])
        ]
        print(json.dumps(lista, ensure_ascii=False))
        return 0

    if cmd == "mover":
        _log("mover", {"ref": argv[1] if len(argv) > 1 else ""})
        _precisa_destravado(st)
        if len(argv) < 2:
            _erro("bad_request", "Falta a referência.")
        ref = argv[1]
        rotulo = ""
        i = 2
        while i < len(argv):
            if argv[i] == "--rotulo" and i + 1 < len(argv):
                rotulo = argv[i + 1]
                i += 2
            else:
                i += 1
        cand = next((c for c in st.get("candidatos", []) if c.get("ref") == ref), None)
        if not cand:
            _erro("not_found", "Origem não encontrada.")
        texto = cand.get("texto", "")
        dup = next((x for x in st.get("itens", []) if x.get("texto") == texto), None)
        if dup:
            print(json.dumps({"id": dup["id"], "duplicado": True, "apagado_do_historico": True}, ensure_ascii=False))
            return 0
        nid = f"m{ref}-{int(time.time() * 1000)}"
        st.setdefault("itens", []).append(
            {
                "id": nid,
                "rotulo": rotulo or "Do histórico",
                "texto": texto,
                "origem": cand.get("origem", "historico"),
                "criado_ms": int(time.time() * 1000),
            }
        )
        st["candidatos"] = [c for c in st.get("candidatos", []) if c.get("ref") != ref]
        _save(st)
        print(json.dumps({"id": nid, "duplicado": False, "apagado_do_historico": True}, ensure_ascii=False))
        return 0

    _erro("bad_request", "Comando desconhecido.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))