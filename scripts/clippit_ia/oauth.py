"""Fluxo OAuth PKCE «Entrar com …» (hoje: OpenRouter)."""

from __future__ import annotations

import base64
import hashlib
import json
import os
import secrets
import shutil
import subprocess
import tempfile
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, HTTPServer

from . import erros, rede

_TTL_PENDENTE = 600  # alinha com a validade do código na OpenRouter
_MAX_CODIGO = 512
_TAMANHO_VERIFIER = 48  # token_urlsafe(48) → ~64 caracteres
_HTML_OK = (
    "<!DOCTYPE html><html lang=\"pt-BR\"><head><meta charset=\"utf-8\">"
    "<title>Clippit</title></head><body><p>Pronto! Pode voltar ao Clippit.</p></body></html>"
)


def gerar_verifier() -> str:
    return secrets.token_urlsafe(_TAMANHO_VERIFIER)


def desafio_s256(verifier: str) -> str:
    digest = hashlib.sha256(verifier.encode()).digest()
    return base64.urlsafe_b64encode(digest).rstrip(b"=").decode()


def _emitir_padrao(evento: dict) -> None:
    print(json.dumps(evento, ensure_ascii=False), flush=True)


def _abrir_navegador_padrao(url: str) -> None:
    for comando in (["xdg-open", url], ["gio", "open", url]):
        if shutil.which(comando[0]):
            try:
                subprocess.Popen(
                    comando,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    stdin=subprocess.DEVNULL,
                )
                return
            except OSError:
                pass


def _caminho_pendente(state_dir: str, provedor_id: str) -> str:
    return os.path.join(state_dir, f"oauth-{provedor_id}.json")


def _gravar_pendente(state_dir: str, provedor_id: str, dados: dict) -> None:
    os.makedirs(state_dir, mode=0o700, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=state_dir, suffix=".tmp")
    try:
        os.fchmod(fd, 0o600)
        os.write(fd, json.dumps(dados, ensure_ascii=False).encode())
    finally:
        os.close(fd)
    destino = _caminho_pendente(state_dir, provedor_id)
    os.replace(tmp, destino)
    os.chmod(destino, 0o600)


def _ler_pendente(state_dir: str, provedor_id: str) -> dict | None:
    caminho = _caminho_pendente(state_dir, provedor_id)
    try:
        with open(caminho, encoding="utf-8") as f:
            dados = json.load(f)
    except (OSError, json.JSONDecodeError):
        return None
    criado = dados.get("criado_em")
    if criado is None or time.time() - float(criado) > _TTL_PENDENTE:
        _apagar_pendente(state_dir, provedor_id)
        return None
    return dados


def _apagar_pendente(state_dir: str, provedor_id: str) -> None:
    try:
        os.unlink(_caminho_pendente(state_dir, provedor_id))
    except OSError:
        pass


def _normalizar_codigo(valor: str) -> str:
    valor = (valor or "").strip()
    if not valor:
        raise erros.ErroConfiguracao("Informe o código de autorização.")
    if len(valor) > _MAX_CODIGO:
        raise erros.ErroConfiguracao("O código de autorização é longo demais.")
    if "://" in valor or "?" in valor:
        bruto = valor if "://" in valor else f"http://local{valor}"
        partes = urllib.parse.urlsplit(bruto)
        qs = urllib.parse.parse_qs(partes.query)
        codigos = qs.get("code")
        if not codigos or not str(codigos[0]).strip():
            raise erros.ErroConfiguracao("Não encontrei o parâmetro code na URL.")
        valor = str(codigos[0]).strip()
    valor = "".join(valor.split())
    if not valor or len(valor) > _MAX_CODIGO:
        raise erros.ErroConfiguracao("Código de autorização inválido.")
    return valor


class _ServidorRetorno:
    """Escuta um único GET com ?code= em 127.0.0.1."""

    def __init__(self, porta: int | None):
        self._porta = 0 if porta is None else porta
        self._codigo: str | None = None
        self._httpd: HTTPServer | None = None
        self._host_bind = "127.0.0.1"

    @property
    def porta_efetiva(self) -> int:
        if self._httpd is None:
            raise RuntimeError("servidor não iniciado")
        return int(self._httpd.server_address[1])

    @property
    def callback_url(self) -> str:
        return f"http://localhost:{self.porta_efetiva}/callback"

    def iniciar(self) -> None:
        servidor = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def do_GET(self):
                consulta = urllib.parse.urlsplit(self.path).query
                params = urllib.parse.parse_qs(consulta)
                codigo = (params.get("code") or [None])[0]
                if not codigo:
                    self.send_response(404)
                    self.end_headers()
                    return
                if servidor._codigo is not None:
                    self.send_response(200)
                    self.send_header("Content-Type", "text/html; charset=utf-8")
                    self.end_headers()
                    return
                servidor._codigo = codigo.strip()
                corpo = _HTML_OK.encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(corpo)))
                self.end_headers()
                try:
                    self.wfile.write(corpo)
                except (BrokenPipeError, ConnectionResetError):
                    pass

        try:
            self._httpd = HTTPServer((self._host_bind, self._porta), Handler)
        except OSError as e:
            raise erros.ErroConfiguracao(
                f"Não consegui abrir a porta local para o retorno OAuth ({e}).",
            ) from None
        self._httpd.timeout = 0.25

    def aguardar_codigo(self, tempo_limite: float) -> str | None:
        if self._httpd is None:
            return None
        fim = time.monotonic() + max(0.0, tempo_limite)
        while time.monotonic() < fim and self._codigo is None:
            try:
                self._httpd.handle_request()
            except OSError:
                break
        return self._codigo

    def encerrar(self) -> None:
        if self._httpd is None:
            return
        try:
            self._httpd.server_close()
        except OSError:
            pass
        self._httpd = None


class FluxoOpenRouter:
    """PKCE puro, sem `state`: o fluxo da OpenRouter não o leva. Quem protege o retorno é o verifier,
    que só existe neste processo (e no arquivo 0600 do modo colar): um código que outro site empurre
    para a porta local não troca por chave."""

    origem_auth = "https://openrouter.ai/auth"

    def url_autorizacao(self, callback_url: str | None, challenge: str, _provedor) -> str:
        params = {
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "key_label": "Clippit",
        }
        if callback_url:
            params["callback_url"] = callback_url
        return f"{self.origem_auth}?{urllib.parse.urlencode(params)}"

    def trocar_codigo(self, provedor, codigo: str, verifier: str) -> str:
        url = rede.juntar(provedor.base_url, "/auth/keys")
        corpo = {
            "code": codigo,
            "code_verifier": verifier,
            "code_challenge_method": "S256",
        }
        dados = rede.json_post(url, corpo, provedor=provedor, segredos=(verifier, codigo))
        chave = dados.get("key") if isinstance(dados, dict) else None
        if not chave or not isinstance(chave, str) or not chave.strip():
            raise erros.ErroConteudo(
                f"Resposta inesperada de {provedor.nome} ao obter a chave.",
                provedor=provedor.id,
            )
        return chave.strip()


FLUXOS = {
    "openrouter": FluxoOpenRouter(),
}


def _evento_erro(emitir, mensagem: str, codigo=None) -> dict:
    evento = {"estado": "erro", "erro": mensagem, "codigo": codigo}
    emitir(evento)
    return evento


def _evento_ok(emitir, onde: str) -> dict:
    evento = {"estado": "ok", "onde": onde}
    emitir(evento)
    return evento


def _salvar_chave(cliente, provedor, chave: str, emitir) -> dict:
    try:
        onde = cliente.segredos.salvar(provedor, chave, permitir_arquivo=False)
    except erros.ErroConfiguracao as e:
        if getattr(e, "detalhe", None) == "sem_keyring":
            return _evento_erro(emitir, e.mensagem, codigo="sem_keyring")
        return _evento_erro(emitir, e.mensagem)
    return _evento_ok(emitir, onde)


def _trocar_e_salvar(cliente, provedor, fluxo, codigo: str, verifier: str, state_dir: str, emitir) -> dict:
    try:
        chave = fluxo.trocar_codigo(provedor, codigo, verifier)
        _apagar_pendente(state_dir, provedor.id)
        return _salvar_chave(cliente, provedor, chave, emitir)
    except erros.ErroProvedor as e:
        _apagar_pendente(state_dir, provedor.id)
        return _evento_erro(emitir, e.mensagem)
    except Exception as e:  # noqa: BLE001 — última linha antes do painel
        _apagar_pendente(state_dir, provedor.id)
        return _evento_erro(emitir, rede.redigir(str(e), verifier, codigo))


def _url_modo_colar(fluxo, challenge: str) -> str:
    return fluxo.url_autorizacao(None, challenge, None)


def entrar(
    cliente,
    provedor_id,
    codigo=None,
    emitir=None,
    abrir_navegador=None,
    porta=None,
    tempo_limite=300,
) -> dict:
    """Fluxo 'Entrar com <provedor>'. Emite eventos {"estado": ...} por `emitir(dict)`
    e devolve o ultimo evento (ok/erro/colar_codigo)."""
    emitir = emitir or _emitir_padrao
    abrir_navegador = abrir_navegador or _abrir_navegador_padrao
    state_dir = cliente.state_dir

    provedor = cliente.registro.obter(provedor_id)
    if provedor is None:
        return _evento_erro(emitir, f"O provedor '{provedor_id}' não existe.")
    if not provedor.oauth:
        return _evento_erro(emitir, f"{provedor.nome} não oferece entrada por OAuth nesta versão.")
    fluxo = FLUXOS.get(provedor.oauth)
    if fluxo is None:
        return _evento_erro(emitir, f"Fluxo OAuth '{provedor.oauth}' não está disponível.")

    if codigo is not None:
        return _concluir_com_codigo(cliente, provedor, fluxo, codigo, state_dir, emitir)

    verifier = gerar_verifier()
    challenge = desafio_s256(verifier)
    servidor = _ServidorRetorno(porta)
    try:
        servidor.iniciar()
    except erros.ErroConfiguracao:
        url = _url_modo_colar(fluxo, challenge)
        _gravar_pendente(state_dir, provedor.id, {
            "verifier": verifier,
            "criado_em": time.time(),
            "url": url,
        })
        emitir({"estado": "navegador", "url": url})
        evento = {"estado": "colar_codigo", "url": url}
        emitir(evento)
        return evento

    callback_url = servidor.callback_url
    url_auth = fluxo.url_autorizacao(callback_url, challenge, provedor)
    _gravar_pendente(state_dir, provedor.id, {
        "verifier": verifier,
        "criado_em": time.time(),
        "url": url_auth,
    })

    emitir({"estado": "navegador", "url": url_auth})
    emitir({"estado": "aguardando"})
    abrir_navegador(url_auth)

    codigo_recebido = servidor.aguardar_codigo(tempo_limite)
    servidor.encerrar()

    if codigo_recebido:
        return _trocar_e_salvar(cliente, provedor, fluxo, codigo_recebido, verifier, state_dir, emitir)

    evento = {"estado": "colar_codigo", "url": url_auth}
    emitir(evento)
    return evento


def _concluir_com_codigo(cliente, provedor, fluxo, codigo_bruto, state_dir, emitir) -> dict:
    pendente = _ler_pendente(state_dir, provedor.id)
    if not pendente:
        return _evento_erro(
            emitir,
            "Não há autorização pendente ou ela expirou. Clique em Entrar de novo.",
        )
    verifier = pendente.get("verifier")
    if not verifier:
        _apagar_pendente(state_dir, provedor.id)
        return _evento_erro(emitir, "Dados de autorização inválidos. Comece de novo.")
    try:
        codigo = _normalizar_codigo(codigo_bruto)
    except erros.ErroConfiguracao as e:
        return _evento_erro(emitir, e.mensagem)
    return _trocar_e_salvar(cliente, provedor, fluxo, codigo, verifier, state_dir, emitir)