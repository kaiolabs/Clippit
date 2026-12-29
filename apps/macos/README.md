# Clippit para macOS — fundação

Primeiro incremento do port nativo. **Ainda não é um aplicativo de uso diário:** não há interface gráfica,
monitor do clipboard, colagem, atalhos, integração de IA ou inicialização no login.

## O que funciona

- Serviço Rust sem dependências de GTK, Wayland, X11 ou Tesseract no macOS.
- Biblioteca Swift `ClippitIPC`, sem dependências externas, com `Ping` e histórico paginado.
- Executável de diagnóstico `clippit-macos-probe`; mostra disponibilidade e contagem, nunca o conteúdo.
- Socket Unix com diretório privado, validação do usuário nas duas pontas, limites e timeouts.
- Lock de instância única e recuperação de socket deixado por encerramento abrupto.
- Fixtures JSON compartilhadas entre testes Rust e Swift.

Swift será responsável por clipboard, interface e atalhos. Rust permanece responsável por banco, regras,
retenção e validação. Não há segundo banco nem ponte FFI. No Linux, monitor e atalhos existentes continuam
no daemon.

## Compilar

Requer macOS 14+, Swift 6 e Rust definido em `rust-toolchain.toml`. Primeiro alvo de desenvolvimento:
Apple Silicon. Compilação do cliente funciona com Command Line Tools; **`swift test` exige Xcode completo**
(XCTest não vem nas Command Line Tools). CI usa macOS com Xcode.

```sh
cargo build --locked -p clippit-daemon
swift build --package-path apps/macos --product clippit-macos-probe
```

Não use `cargo build --workspace` para este port: os outros executáveis ainda dependem de Linux/GTK.
Se `cargo` resolver para um shim de asdf sem versão configurada, use `PATH="$HOME/.cargo/bin:$PATH"`
antes dos comandos; não é necessário alterar configuração global.

## Validar sem tocar nos seus dados

```sh
python3 scripts/tests/macos-smoke.py \
  --daemon target/debug/clippit-daemon \
  --probe apps/macos/.build/debug/clippit-macos-probe
```

Teste cria banco/configuração/socket temporários, verifica Swift ↔ Rust, recusa de JSON inválido,
permissões, instância única, persistência e recuperação após encerramento abrupto. Não acessa clipboard,
microfone, tela, chaves ou provedores. Processos são encerrados e dados temporários removidos ao terminar.

```sh
cargo test --locked -p clippit-core -p clippit-ipc -p clippit-daemon
swift test --package-path apps/macos
```

Testes do CLI Python do cofre e da flag Linux `PR_SET_DUMPABLE` continuam exclusivos de Linux.
Testes do formato do cofre e do serviço Rust continuam nos dois sistemas.

## Diretórios e protocolo

Defaults do Rust no macOS preservam nome `clippit`:

- Dados e configuração: `~/Library/Application Support/clippit/`.
- Socket: `/tmp/clippit-<uid>/ipc.sock`, pasta `0700`, socket `0600`.
- `CLIPPIT_DATA_DIR` e `CLIPPIT_CONFIG_DIR`: diretórios completos, sem acrescentar `clippit`.
- `CLIPPIT_IPC_PATH`: caminho absoluto curto, em pasta privada do usuário.

Swift respeita `CLIPPIT_IPC_PATH`. Mensagens são JSON UTF-8, uma linha por conexão; nomes e formatos do
protocolo Rust são preservados. Linux mantém socket abstrato e caminho padrão anteriores.
Credenciais de usuário não isolam programas da mesma conta: assinatura/hardened runtime ainda fazem parte
da etapa de distribuição.

Core dumps do serviço são desativados no macOS. Isso **não equivale** à proteção Linux `PR_SET_DUMPABLE`.
O cofre não está liberado como funcionalidade macOS: bloqueio por suspensão/tela e cliente Python ainda
precisam integração e validação.

## Pendências

### Próximo incremento — histórico utilizável

Ordem de implementação:

- [ ] Entrada de cópias via IPC com os filtros/regras existentes, sem aceitar caminhos arbitrários de arquivos.
- [ ] Monitor `NSPasteboard` de texto/imagens com marcações de conteúdo sensível e prevenção de recaptura.
- [ ] AppKit/SwiftUI: menu da barra, painel, busca e navegação por teclado.
- [ ] Atalho global configurável, exclusão de itens, pausa e configurações básicas.
- [ ] Colagem no app anterior com restauração do foco e alternativa quando Acessibilidade for negada.
- [ ] Bloqueio de captura durante bloqueio da sessão e retomada sem importar conteúdo antigo.
- [ ] Pacote `.app` com serviço auxiliar e ciclo de vida gerenciado pelo aplicativo.

### Validação e distribuição

- [ ] Executar suíte XCTest com Xcode completo; localmente só o build Swift e teste ponta a ponta rodaram.
- [ ] Executar regressão Linux e acompanhar as duas CIs; adicionar workflow não comprova execução remota.
- [ ] Validar macOS 14, permissões negadas, VoiceOver, múltiplas telas e suspensão em sessões reais.
- [ ] Inicialização no login, assinatura, hardened runtime, notarização e atualização do aplicativo.

Validação local deste incremento: 243 testes Rust passaram (dois testes existentes ignorados), Clippy
sem warnings, formatação Rust, build do cliente Swift e teste ponta a ponta Swift ↔ Rust passaram.

### Etapas posteriores — paridade de funcionalidades

- [ ] Fixados e formatos ricos (HTML/arquivos).
- [ ] Lançador de aplicativos e busca de arquivos.
- [ ] Backend Python adaptado: diretórios, bibliotecas nativas e ferramentas específicas do sistema.
- [ ] Chat, ações de texto, provedores, Keychain e llama.cpp com Metal.
- [ ] Captura de tela, OCR e ditado com permissões solicitadas por recurso.
- [ ] Corretor contextual, assistente e automação via Acessibilidade, com limitações por aplicativo explícitas.
- [ ] Cofre no macOS, incluindo bloqueio por tela/suspensão e cliente Python compatível com IPC Darwin.
