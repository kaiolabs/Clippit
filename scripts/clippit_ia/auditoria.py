"""Registro de atividade da IA no computador (contrato C9). Biblioteca padrão apenas."""

from __future__ import annotations

import fcntl
import json
import os
import re
import secrets
import threading
import time
from typing import Any, Optional

_CACHE_LOCK = threading.Lock()
_CFG_CACHE: dict = {"stamp": 0.0, "dados": {}}

_OFF = frozenset({"false", "0", "nao", "não", "off", "desligado", "no"})
_ON = frozenset({"true", "1", "sim", "yes", "on", "ligado"})

_SECRET_RES = [
    re.compile(r"(?i)(password|passwd|senha)\s*[=:]\s*\S+"),
    re.compile(r"(?i)--password(?:\s+|=)\S+"),
    re.compile(r"(?i)(api[_-]?key|apikey|token|secret|authorization)\s*[=:]\s*\S+"),
    re.compile(r"(?i)Authorization:\s*\S+"),
    re.compile(r"(?i)\bbearer\s+[a-z0-9._\-]{8,}\b"),
    re.compile(r"-----BEGIN [A-Z ]+ PRIVATE KEY-----"),
    re.compile(r"(?i)\b(sk|pk)_[a-z0-9]{16,}\b"),
]


def _config_dir() -> str:
    base = os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config"))
    return os.path.join(base, "clippit")


def _conf_stamp() -> float:
    try:
        return os.path.getmtime(os.path.join(_config_dir(), "corretor.conf"))
    except OSError:
        return 0.0


def _carregar_cfg() -> dict:
    stamp = _conf_stamp()
    with _CACHE_LOCK:
        if _CFG_CACHE.get("stamp") == stamp and _CFG_CACHE.get("dados"):
            return dict(_CFG_CACHE["dados"])
    out: dict = {}
    path = os.path.join(_config_dir(), "corretor.conf")
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.split("#", 1)[0].strip()
                if "=" in line:
                    k, v = (x.strip() for x in line.split("=", 1))
                    out[k] = v
    except OSError:
        pass
    with _CACHE_LOCK:
        _CFG_CACHE["stamp"] = stamp
        _CFG_CACHE["dados"] = dict(out)
    return out


def _bool_cfg(chave: str, padrao: bool) -> bool:
    cfg = _carregar_cfg()
    if chave not in cfg:
        return padrao
    v = str(cfg.get(chave, "")).strip().lower()
    if v in _OFF:
        return False
    if v in _ON:
        return True
    return padrao


def _int_cfg(chave: str, padrao: int) -> int:
    cfg = _carregar_cfg()
    if chave not in cfg:
        return padrao
    try:
        n = int(str(cfg.get(chave, "")).strip())
    except ValueError:
        return padrao
    return padrao if n < 0 else n


def dados_dir(override: Optional[str] = None) -> str:
    if override:
        return override
    return os.environ.get(
        "CLIPPIT_DATA_DIR",
        os.path.join(os.path.expanduser("~"), ".local/share/clippit"),
    )


def _dir_atividade(base: Optional[str] = None) -> str:
    return os.path.join(dados_dir(base), "atividade")


def _arquivo_registro(base: Optional[str] = None) -> str:
    return os.path.join(_dir_atividade(base), "registro.jsonl")


def _arquivo_pendentes(base: Optional[str] = None) -> str:
    return os.path.join(_dir_atividade(base), "pendentes.json")


def _lock_registro(base: Optional[str] = None) -> str:
    return os.path.join(_dir_atividade(base), "registro.lock")


def _redigir_texto(texto: str) -> str:
    if not texto:
        return ""
    s = str(texto)
    for rx in _SECRET_RES:
        s = rx.sub("…", s)
    s = re.sub(r"(?i)\b[a-z0-9_-]{20,}\b", "…", s)
    return s[:200]


def _garantir_dir(arquivo: str) -> None:
    d = os.path.dirname(arquivo)
    os.makedirs(d, mode=0o700, exist_ok=True)
    try:
        os.chmod(d, 0o700)
    except OSError:
        pass


def _com_trava(base: Optional[str], fn):
    _garantir_dir(_arquivo_registro(base))
    fd = os.open(_lock_registro(base), os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    with os.fdopen(fd, "a") as lf:
        fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
        try:
            return fn()
        finally:
            fcntl.flock(lf.fileno(), fcntl.LOCK_UN)


def _ler_json(path: str):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _ler_entradas(path: str) -> list[dict]:
    if not os.path.exists(path):
        return []
    entradas = []
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    obj = json.loads(line)
                except ValueError:
                    continue
                if isinstance(obj, dict):
                    entradas.append(obj)
    except OSError:
        pass
    return entradas


def _reter(entradas: list[dict], dias: int) -> list[dict]:
    if dias <= 0:
        return entradas
    limite = int(time.time() * 1000) - dias * 86_400_000
    return [e for e in entradas if int(e.get("ts_ms") or 0) >= limite]


def _reescrever_jsonl(path: str, entradas: list[dict]) -> None:
    tmp = f"{path}.{os.getpid()}.tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        for e in entradas:
            f.write(json.dumps(e, ensure_ascii=False) + "\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)
    try:
        os.chmod(path, 0o600)
    except OSError:
        pass


def _novo_id(entradas: list[dict]) -> str:
    usados = {str(e.get("id") or "") for e in entradas}
    for _ in range(32):
        cid = secrets.token_hex(4)
        if cid not in usados:
            return cid
    return secrets.token_hex(6)


def registro_ligado() -> bool:
    return _bool_cfg("atividade_registro", True)


def registrar(
    origem: str,
    acao: str,
    resumo: str,
    *,
    alvo: str = "",
    ok: bool = True,
    desfeito: bool = False,
    desfazer: Any = None,
    dados_dir: Optional[str] = None,
) -> Optional[str]:
    try:
        if not registro_ligado():
            return None
        base = dados_dir
        path = _arquivo_registro(base)
        resumo = _redigir_texto(resumo)
        alvo = _redigir_texto(alvo)[:120] if alvo else ""
        dias_cfg = _int_cfg("atividade_dias", 30)

        def gravar():
            entradas = _ler_entradas(path)
            entradas = _reter(entradas, dias_cfg)
            eid = _novo_id(entradas)
            ent = {
                "id": eid,
                "ts_ms": int(time.time() * 1000),
                "origem": str(origem or "chat")[:12],
                "acao": str(acao or "acao")[:40],
                "resumo": resumo,
                "alvo": alvo,
                "ok": bool(ok),
                "desfeito": bool(desfeito),
                "desfazer": desfazer,
            }
            entradas.append(ent)
            _reescrever_jsonl(path, entradas)
            return eid

        return _com_trava(base, gravar)
    except Exception:
        return None


def listar(limite: int = 50, dados_dir: Optional[str] = None) -> list[dict]:
    try:
        path = _arquivo_registro(dados_dir)
        entradas = _ler_entradas(path)
        entradas.sort(key=lambda e: int(e.get("ts_ms") or 0), reverse=True)
        return entradas[: max(1, int(limite))]
    except Exception:
        return []


def _atualizar_entrada(base: Optional[str], eid: str, patch: dict) -> Optional[dict]:
    path = _arquivo_registro(base)

    def mutar():
        entradas = _ler_entradas(path)
        alvo = None
        for e in entradas:
            if str(e.get("id")) == str(eid):
                e.update(patch)
                alvo = e
                break
        if alvo is None:
            return None
        _reescrever_jsonl(path, entradas)
        return dict(alvo)

    return _com_trava(base, mutar)


def _desfazer_mover(meta: dict) -> tuple[bool, str]:
    pares = meta.get("pares") or []
    feitos, pulados = [], []
    for item in pares:
        if not isinstance(item, (list, tuple)) or len(item) < 2:
            continue
        dest = os.path.expanduser(str(item[0]))
        orig = os.path.expanduser(str(item[1]))
        tam = int(item[2]) if len(item) > 2 else None
        mtime = float(item[3]) if len(item) > 3 else None
        if not os.path.exists(dest):
            pulados.append(f"{dest} não existe mais")
            continue
        try:
            st = os.stat(dest)
        except OSError:
            pulados.append(f"não li {dest}")
            continue
        if tam is not None and st.st_size != tam:
            pulados.append(f"{dest} mudou de tamanho")
            continue
        if mtime is not None and abs(st.st_mtime - mtime) > 0.002:
            pulados.append(f"{dest} foi alterado")
            continue
        if os.path.exists(orig):
            pulados.append(f"origem ocupada: {orig}")
            continue
        pasta = os.path.dirname(orig)
        try:
            os.makedirs(pasta, mode=0o700, exist_ok=True)
        except OSError as e:
            pulados.append(f"não recriei pasta {pasta}: {e}")
            continue
        try:
            os.rename(dest, orig)
            feitos.append(orig)
        except OSError as e:
            pulados.append(f"erro ao mover {dest} → {orig}: {e}")
    if not feitos and pulados:
        return False, "; ".join(pulados[:6])
    msg = f"Desfeito: {len(feitos)} arquivo(s)"
    if pulados:
        msg += f"; pulado: {'; '.join(pulados[:4])}"
    return True, msg


def _desfazer_nota(meta: dict, base: Optional[str]) -> tuple[bool, str]:
    nid = str(meta.get("id") or "")
    if not nid:
        return False, "Sem id da nota"
    notas = os.path.join(dados_dir(base), "notas.json")
    try:
        items = _ler_json(notas)
    except (OSError, ValueError):
        return False, "Não achei as notas"
    keep = [n for n in items if str(n.get("id")) != nid]
    if len(keep) == len(items):
        return False, "Nota já não existe"
    try:
        with open(notas, "w", encoding="utf-8") as f:
            json.dump(keep, f, ensure_ascii=False, indent=1)
    except OSError as e:
        return False, str(e)
    return True, "Nota apagada"


def _desfazer_lembrete(meta: dict, base: Optional[str]) -> tuple[bool, str]:
    lid = str(meta.get("id") or "")
    path = os.path.join(dados_dir(base), "lembretes.json")
    try:
        items = _ler_json(path)
    except (OSError, ValueError):
        return False, "Não achei os lembretes"
    novo = [x for x in items if x.get("feito") or str(x.get("id")) != lid]
    if len(novo) == len(items):
        return False, "Lembrete já cancelado"
    try:
        with open(path, "w", encoding="utf-8") as f:
            json.dump(novo, f, ensure_ascii=False)
    except OSError as e:
        return False, str(e)
    return True, "Lembrete cancelado"


def _desfazer_snippet(meta: dict, base: Optional[str]) -> tuple[bool, str]:
    gat = str(meta.get("gatilho") or "")
    if not gat:
        return False, "Sem gatilho"
    conf = os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config"))
    path = os.path.join(conf, "clippit", "snippets.json")
    try:
        items = _ler_json(path)
    except (OSError, ValueError):
        return False, "Não achei os snippets"
    keep = [x for x in items if x.get("gatilho") != gat]
    if len(keep) == len(items):
        return False, "Snippet já não existe"
    try:
        with open(path, "w", encoding="utf-8") as f:
            json.dump(keep, f, ensure_ascii=False, indent=2)
    except OSError as e:
        return False, str(e)
    return True, "Snippet removido"


def _wpctl_set_volume(valor: str) -> None:
    import subprocess

    v = str(valor or "").strip()
    if v.endswith("%"):
        subprocess.run(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"], check=False, timeout=5)
        subprocess.run(["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", v], check=False, timeout=5)
    elif "mudo" in v.lower():
        subprocess.run(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "1"], check=False, timeout=5)
    else:
        subprocess.run(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"], check=False, timeout=5)
        subprocess.run(["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", v], check=False, timeout=5)


def _desfazer_controle(meta: dict) -> tuple[bool, str]:
    tipo = str(meta.get("tipo") or "")
    if tipo == "volume":
        if str(meta.get("valor") or "").strip() in ("", "?"):
            return False, "Não sei qual era o volume antes"
        try:
            _wpctl_set_volume(str(meta.get("valor") or ""))
        except Exception as e:
            return False, str(e)
        return True, f"Volume restaurado ({meta.get('valor', '?')})"
    if tipo == "brilho":
        try:
            import subprocess

            subprocess.run(["brightnessctl", "set", f"{int(meta.get('valor', 50))}%"], check=False, timeout=5)
        except Exception as e:
            return False, str(e)
        return True, f"Brilho restaurado ({meta.get('valor')}%)"
    if tipo == "energia":
        try:
            import subprocess

            perfil = str(meta.get("perfil") or "balanced")
            subprocess.run(["powerprofilesctl", "set", perfil], check=False, timeout=10)
        except Exception as e:
            return False, str(e)
        return True, "Modo de energia restaurado"
    return False, "Tipo de controle desconhecido"


def desfazer(eid: str, dados_dir: Optional[str] = None) -> dict:
    try:
        path = _arquivo_registro(dados_dir)
        entradas = _ler_entradas(path)
        ent = next((e for e in entradas if str(e.get("id")) == str(eid)), None)
        if not ent:
            return {"ok": False, "mensagem": "Registro não encontrado"}
        if ent.get("desfeito"):
            return {"ok": True, "mensagem": "Já estava desfeito"}
        meta = ent.get("desfazer")
        if not meta:
            return {"ok": False, "mensagem": "Esta ação não dá para desfazer"}
        tipo = str(meta.get("tipo") or "")
        if tipo == "mover":
            ok, msg = _desfazer_mover(meta)
        elif tipo == "nota":
            ok, msg = _desfazer_nota(meta, dados_dir)
        elif tipo == "lembrete":
            ok, msg = _desfazer_lembrete(meta, dados_dir)
        elif tipo == "snippet":
            ok, msg = _desfazer_snippet(meta, dados_dir)
        elif tipo in ("volume", "brilho", "energia"):
            ok, msg = _desfazer_controle(meta)
        else:
            return {"ok": False, "mensagem": "Desfazer não disponível para este tipo"}
        if ok:
            _atualizar_entrada(dados_dir, eid, {"desfeito": True})
        return {"ok": ok, "mensagem": msg}
    except Exception as e:
        return {"ok": False, "mensagem": str(e)[:200]}


def limpar(dias: Optional[int] = None, dados_dir: Optional[str] = None) -> int:
    try:
        path = _arquivo_registro(dados_dir)

        def mutar():
            entradas = _ler_entradas(path)
            antes = len(entradas)
            if dias is None:
                entradas = []
            else:
                entradas = _reter(entradas, int(dias))
            _reescrever_jsonl(path, entradas)
            return antes - len(entradas)

        return int(_com_trava(dados_dir, mutar) or 0)
    except Exception:
        return 0


# ---- planos pendentes (confirmação Rodar) ---------------------------------

AUDIT_TAG = "# clippit-auditoria:"


def anexar_token_comando(cmd: str, token: str) -> str:
    return f"{cmd.rstrip()}\n{AUDIT_TAG}{token}\n"


def extrair_token_comando(cmd: str) -> tuple[str, Optional[str]]:
    if not cmd:
        return cmd, None
    m = re.search(rf"^{re.escape(AUDIT_TAG)}(\w+)\s*$", cmd, re.M)
    if not m:
        return cmd, None
    token = m.group(1)
    limpo = re.sub(rf"\n?{re.escape(AUDIT_TAG)}{re.escape(token)}\s*$", "", cmd, flags=re.M).rstrip()
    return limpo, token


def guardar_pendente(
    token: str,
    meta: dict,
    *,
    dados_dir: Optional[str] = None,
) -> None:
    try:
        path = _arquivo_pendentes(dados_dir)
        _garantir_dir(path)

        def gravar():
            try:
                dados = _ler_json(path)
            except (OSError, ValueError):
                dados = {}
            if not isinstance(dados, dict):
                dados = {}
            agora = time.time()
            velhos = {k: v for k, v in dados.items()
                      if isinstance(v, dict) and agora - float(v.get("ts", 0)) < 86_400}
            copia = dict(meta)
            copia["ts"] = agora
            velhos[str(token)] = copia
            tmp = f"{path}.{os.getpid()}.tmp"
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(velhos, f, ensure_ascii=False)
            os.chmod(tmp, 0o600)
            os.replace(tmp, path)

        _com_trava(dados_dir, gravar)
    except Exception:
        return


def consumir_pendente(token: str, *, dados_dir: Optional[str] = None) -> Optional[dict]:
    try:
        path = _arquivo_pendentes(dados_dir)

        def ler():
            try:
                dados = _ler_json(path)
            except (OSError, ValueError):
                return None
            meta = dados.pop(str(token), None)
            tmp = f"{path}.{os.getpid()}.tmp"
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(dados if isinstance(dados, dict) else {}, f, ensure_ascii=False)
            os.chmod(tmp, 0o600)
            os.replace(tmp, path)
            return meta

        return _com_trava(dados_dir, ler)
    except Exception:
        return None