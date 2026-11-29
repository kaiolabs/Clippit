"""Onde ficam as chaves: chaveiro, arquivo 0600 ou variável de ambiente."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import threading
import time
from typing import Optional

from . import erros

_TIMEOUT_LOOKUP = 10
_TTL_ACHADO = 300
_TTL_NAO_ACHADO = 5
_TTL_KEYRING_CHECK = 30
_MAX_CHAVE = 4096
_MASCARA = "*" * 8


def mascarar(chave: Optional[str]) -> str:
    """A chave abreviada para a tela: o começo, asteriscos e o fim ("sk-or-********3f9a"). Serve para a
    pessoa reconhecer qual chave está salva sem que ela apareça: chave curta demais para mostrar pedaços
    ganha só os asteriscos. "" quando não há chave."""
    chave = (chave or "").strip()
    n = len(chave)
    if n == 0:
        return ""
    if n < 12:
        return _MASCARA
    if n < 24:
        return chave[:2] + _MASCARA + chave[-2:]
    return chave[:6] + _MASCARA + chave[-4:]


class Segredos:
    def __init__(self, config_dir, ambiente=None, executar=None, agora=None):
        self._config_dir = config_dir
        self._ambiente = ambiente if ambiente is not None else os.environ
        self._executar = executar if executar is not None else subprocess.run
        self._agora = agora if agora is not None else time.monotonic
        self._lock = threading.Lock()
        self._cache: dict = {}
        self._keyring_cache: Optional[tuple] = None  # (valido_ate, bool)

    def _chave_valida(self, chave: str) -> str:
        chave = chave.strip()
        if not chave:
            raise erros.ErroConfiguracao("A chave não pode ficar vazia.")
        if "\n" in chave or "\r" in chave:
            raise erros.ErroConfiguracao("A chave não pode ter quebra de linha.")
        if len(chave) > _MAX_CHAVE:
            raise erros.ErroConfiguracao(f"A chave passou de {_MAX_CHAVE} caracteres.")
        return chave

    def _arquivo_gerenciado(self, provedor_id: str) -> str:
        return os.path.join(self._config_dir, "segredos", f"{provedor_id}.key")

    def _ler_arquivo(self, caminho: str) -> Optional[str]:
        try:
            with open(caminho, encoding="utf-8") as f:
                val = f.read().strip()
                return val or None
        except OSError:
            return None

    def _ler_chaveiro(self, provedor_id: str) -> Optional[str]:
        try:
            r = self._executar(
                [
                    "secret-tool", "lookup",
                    "application", "clippit",
                    "provider", provedor_id,
                ],
                capture_output=True,
                text=True,
                timeout=_TIMEOUT_LOOKUP,
            )
        except (OSError, subprocess.TimeoutExpired):
            return None
        if r.returncode != 0:
            return None
        val = (r.stdout or "").strip()
        return val or None

    def _ler_env(self, provedor) -> Optional[str]:
        for nome in (provedor.auth or {}).get("env") or []:
            val = (self._ambiente.get(nome) or "").strip()
            if val:
                return val
        sufixo = provedor.id.upper().replace("-", "_")
        val = (self._ambiente.get(f"CLIPPIT_{sufixo}_API_KEY") or "").strip()
        return val or None

    def _descobrir(self, provedor) -> tuple:
        """Retorna (chave ou None, fonte: keyring|externo|arquivo|env|nenhuma).

        `externo` é o `auth.arquivo` do JSON do provedor (agenix, sops…): o arquivo é de quem configurou,
        o Clippit só lê e nunca apaga. `arquivo` é o que o próprio Clippit guardou em `segredos/`.
        """
        if not provedor.precisa_chave:
            return None, "nenhuma"

        chave = self._ler_chaveiro(provedor.id)
        if chave:
            return chave, "keyring"

        auth_arq = (provedor.auth or {}).get("arquivo")
        if auth_arq:
            chave = self._ler_arquivo(os.path.expanduser(auth_arq))
            if chave:
                return chave, "externo"

        chave = self._ler_arquivo(self._arquivo_gerenciado(provedor.id))
        if chave:
            return chave, "arquivo"

        chave = self._ler_env(provedor)
        if chave:
            return chave, "env"

        return None, "nenhuma"

    def ler(self, provedor) -> Optional[str]:
        if not provedor.precisa_chave:
            return None
        agora = self._agora()
        with self._lock:
            entrada = self._cache.get(provedor.id)
            if entrada:
                expira, chave, _fonte = entrada
                if agora < expira:
                    return chave
        chave, fonte = self._descobrir(provedor)
        ttl = _TTL_ACHADO if chave else _TTL_NAO_ACHADO
        with self._lock:
            self._cache[provedor.id] = (agora + ttl, chave, fonte)
        return chave

    def fonte(self, provedor) -> str:
        if not provedor.precisa_chave:
            return "nenhuma"
        agora = self._agora()
        with self._lock:
            entrada = self._cache.get(provedor.id)
            if entrada and agora < entrada[0]:
                return entrada[2]
        _, fonte = self._descobrir(provedor)
        return fonte

    def _invalidar(self, provedor_id: str) -> None:
        with self._lock:
            self._cache.pop(provedor_id, None)

    def _gravar_arquivo(self, provedor_id: str, chave: str) -> None:
        pasta = os.path.join(self._config_dir, "segredos")
        os.makedirs(pasta, exist_ok=True)
        if os.stat(pasta).st_mode & 0o777 != 0o700:
            os.chmod(pasta, 0o700)
        destino = self._arquivo_gerenciado(provedor_id)
        fd, tmp = tempfile.mkstemp(dir=pasta, suffix=".tmp")
        try:
            os.fchmod(fd, 0o600)
            os.write(fd, (chave + "\n").encode())
        finally:
            os.close(fd)
        os.replace(tmp, destino)

    def salvar(self, provedor, chave, permitir_arquivo=False) -> str:
        chave = self._chave_valida(chave)
        try:
            r = self._executar(
                [
                    "secret-tool", "store",
                    "--label", f"Clippit: {provedor.nome}",
                    "application", "clippit",
                    "provider", provedor.id,
                ],
                input=chave,
                capture_output=True,
                text=True,
                timeout=_TIMEOUT_LOOKUP,
            )
            if r.returncode == 0:
                # Não queremos duas cópias da chave
                try:
                    os.unlink(self._arquivo_gerenciado(provedor.id))
                except OSError:
                    pass
                self._invalidar(provedor.id)
                return "keyring"
        except (OSError, subprocess.TimeoutExpired):
            pass

        if permitir_arquivo:
            self._gravar_arquivo(provedor.id, chave)
            self._invalidar(provedor.id)
            return "arquivo"

        raise erros.ErroConfiguracao(
            "Não há chaveiro do sistema disponível (GNOME Keyring, KWallet, KeePassXC…). "
            "Instale o libsecret ou permita gravar em arquivo.",
            provedor=provedor.id,
            detalhe="sem_keyring",
        )

    def apagar(self, provedor) -> None:
        try:
            self._executar(
                [
                    "secret-tool", "clear",
                    "application", "clippit",
                    "provider", provedor.id,
                ],
                capture_output=True,
                text=True,
                timeout=_TIMEOUT_LOOKUP,
            )
        except (OSError, subprocess.TimeoutExpired):
            pass
        try:
            os.unlink(self._arquivo_gerenciado(provedor.id))
        except OSError:
            pass
        self._invalidar(provedor.id)

    def keyring_disponivel(self) -> bool:
        agora = self._agora()
        with self._lock:
            if self._keyring_cache and agora < self._keyring_cache[0]:
                return self._keyring_cache[1]

        ok = False
        if shutil.which("secret-tool"):
            try:
                r = self._executar(
                    [
                        "secret-tool", "lookup",
                        "application", "clippit",
                        "provider", "__teste__",
                    ],
                    capture_output=True,
                    text=True,
                    timeout=_TIMEOUT_LOOKUP,
                )
                ok = r.returncode == 1 and not (r.stderr or "").strip()
            except (OSError, subprocess.TimeoutExpired):
                ok = False

        with self._lock:
            self._keyring_cache = (agora + _TTL_KEYRING_CHECK, ok)
        return ok