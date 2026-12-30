# Clippit para macOS — prévia nativa

Histórico nativo em SwiftUI/AppKit, sobre serviço Rust compartilhado. **Prévia de desenvolvimento:**
compilação e fluxos isolados são testados; interface, atalhos e colagem ainda precisam validação em
sessões reais. IA, captura de tela, ditado, cofre e inicialização no login ainda não foram portados.

## O que funciona

- Serviço Rust sem dependências de GTK, Wayland, X11 ou Tesseract no macOS.
- App de barra de menus com painel, busca, paginação, exclusão e configurações básicas.
- Captura de texto, PNG e TIFF via `NSPasteboard`. TIFF vira PNG sem redimensionamento silencioso.
- Captura **desligada no primeiro uso**. Ative no menu ou no painel; conteúdo anterior não é importado.
- Atalhos predefinidos configuráveis: `Ctrl+Option+C` (padrão), `Option+Espaço`, `Cmd+Shift+V` ou nenhum.
  Se houver conflito, o app mantém atalho anterior e avisa; não altera atalhos de outros apps.
- Copiar/colar item no app anterior. Sem Acessibilidade, só copia e permite colagem manual com `Cmd+V`.
- Pausa e bloqueio por sessão/suspensão, com descarte das cópias pendentes ao retomar ou trocar de app.
- Biblioteca Swift `ClippitIPC`, sem dependências externas, para captura, opções, busca e histórico.
- Executável de diagnóstico `clippit-macos-probe`; mostra disponibilidade e contagem, nunca o conteúdo.
- Socket Unix com diretório privado, validação do usuário nas duas pontas, limites e timeouts.
- Lock de instância única e recuperação de socket deixado por encerramento abrupto.
- Fixtures JSON compartilhadas entre testes Rust e Swift.
- `.app` com daemon embutido, ciclo de vida gerenciado e assinatura ad hoc com hardened runtime.

Swift é responsável por clipboard, interface e atalhos. Rust permanece responsável por banco, regras,
retenção e validação. Não há segundo banco nem ponte FFI. No Linux, monitor e atalhos existentes continuam
no daemon.

## Compilar e abrir

Requer macOS 14+, Swift 6 e Rust definido em `rust-toolchain.toml`. Primeiro alvo de desenvolvimento:
Apple Silicon. Compilação do cliente funciona com Command Line Tools; **`swift test` exige Xcode completo**
(XCTest não vem nas Command Line Tools). CI usa macOS com Xcode.

```sh
cargo build --locked -p clippit-daemon
swift build --package-path apps/macos -Xswiftc -warnings-as-errors
python3 scripts/build-macos.py
open dist/Clippit.app
```

Para reconstruir mesmo pacote gerado, use `python3 scripts/build-macos.py --replace`.
`--configuration release` gera build otimizado. Script não abre aplicativo, não altera serviços de login
nem publica nada. Assinatura ad hoc serve para teste local, não substitui Developer ID/notarização.
Novos builds podem exigir conceder Acessibilidade novamente.

Não use `cargo build --workspace` para este port: os outros executáveis ainda dependem de Linux/GTK.
Se `cargo` resolver para um shim de asdf sem versão configurada, use `PATH="$HOME/.cargo/bin:$PATH"`
antes dos comandos; não é necessário alterar configuração global.

## Validar sem tocar nos seus dados

```sh
python3 scripts/tests/macos-smoke.py \
  --daemon target/debug/clippit-daemon \
  --probe apps/macos/.build/debug/clippit-macos-probe
apps/macos/.build/debug/clippit-desktop-selftest --daemon target/debug/clippit-daemon
```

Smoke cria banco/configuração/socket temporários, verifica Swift ↔ Rust, recusa de JSON inválido,
permissões, instância única, persistência e recuperação após encerramento abrupto. Não acessa clipboard,
microfone, tela, chaves ou provedores. Processos são encerrados e dados temporários removidos ao terminar.
Self-test adicional usa **pasteboard com nome aleatório, nunca o clipboard geral**, e verifica marcadores
sensíveis, apps ignorados, pausa/bloqueio, cópias próprias, PNG/TIFF, limites, ingestão real, busca, exclusão
e encerramento do serviço que ele iniciou. Não registra atalhos, envia teclas ou mostra janelas.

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
Credenciais de usuário não isolam programas da mesma conta. Pacote local já habilita hardened runtime;
assinatura Developer ID, notarização e validação de distribuição continuam pendentes.

Core dumps do serviço são desativados no macOS. Isso **não equivale** à proteção Linux `PR_SET_DUMPABLE`.
O cofre não está liberado como funcionalidade macOS: bloqueio por suspensão/tela e cliente Python ainda
precisam integração e validação.

## Limites e privacidade

- Até 256 KiB de texto e 2 MiB de PNG por cópia; imagens até 4096 pixels por lado. Valores mais restritos
  em `config.toml` continuam valendo. Cópias acima dos limites são recusadas, não truncadas.
- IPC limita pedido a 4 MiB. Texto com muitos escapes junto de imagem pode atingir esse limite antes
  dos limites individuais; a cópia é recusada inteira.
- Marcas explícitas de conteúdo sensível e cópias do próprio Clippit nunca são persistidas, mesmo que
  filtros opcionais estejam desligados. Filtros de texto, apps ignorados e regras são reaplicados no Rust.
- App em foco é **contexto estimado**, não prova de quem produziu clipboard. Troca de foco descarta
  cópias pendentes; cópias muito rápidas entre apps podem ser perdidas em vez de atribuídas incorretamente.
- Imagens ainda não passam por OCR. Marcações e filtros não detectam todo segredo nos pixels ou todo
  texto sensível. Histórico continua SQLite local, sem criptografia integral; outra aplicação da mesma
  conta pode ler dados. Não use prévia para guardar segredos.
- Configurações locais de captura/imagens/atalho usam `UserDefaults`; demais regras/privacidade/retenção
  usam `config.toml` e `regras.toml` compartilhados. Reconecte serviço pelo menu após alterar configuração.
- Fechar painel não encerra aplicativo. Use **Sair do Clippit**; somente daemon iniciado pelo app é
  encerrado junto. Serviço externo compatível pode ser reutilizado e não é encerrado pelo app. Há até
  dez segundos para encerramento gracioso; limpeza configurada para saída continua de melhor esforço
  se processo precisar ser forçado, sistema cair ou disco falhar.

## Pendências

### Histórico nativo implementado — validação manual pendente

Ordem de implementação:

- [x] Entrada de cópias via IPC com os filtros/regras existentes, sem aceitar caminhos arbitrários de arquivos.
- [x] Monitor `NSPasteboard` de texto/imagens com marcações de conteúdo sensível e prevenção de recaptura.
- [x] AppKit/SwiftUI: menu da barra, painel, busca e navegação por teclado.
- [x] Atalho global configurável, exclusão de itens, pausa e configurações básicas.
- [x] Colagem no app anterior com restauração do foco e alternativa quando Acessibilidade for negada.
- [x] Bloqueio de captura durante bloqueio da sessão e retomada sem importar conteúdo antigo.
- [x] Pacote `.app` com serviço auxiliar e ciclo de vida gerenciado pelo aplicativo.

### Validação e distribuição

- [ ] Executar suíte XCTest com Xcode completo; localmente só o build Swift e teste ponta a ponta rodaram.
- [ ] Executar regressão Linux e acompanhar as duas CIs; adicionar workflow não comprova execução remota.
- [ ] Validar macOS 14, permissões negadas, VoiceOver, múltiplas telas e suspensão em sessões reais.
- [x] Assinatura ad hoc local com hardened runtime e verificação do pacote.
- [ ] Inicialização no login, assinatura Developer ID, notarização e atualização do aplicativo.

Validação local atual: 262 testes Rust passaram (dois testes existentes ignorados), Clippy e build
Swift sem warnings, checks de ingestão/clipboard isolado/ciclo de vida e serviço dentro do pacote
assinado passaram. Actionlint verifica workflow localmente. Preparação do ambiente Linux em Docker
esgotou prazo; regressão Linux e execução remota das CIs não foram concluídas. XCTest continua exigindo
Xcode completo. Não confundir self-tests com validação manual de interface, foco, permissões ou
comportamento de outros aplicativos.

### Etapas posteriores — paridade de funcionalidades

- [ ] Fixados e formatos ricos (HTML/arquivos).
- [ ] Lançador de aplicativos e busca de arquivos.
- [ ] Backend Python adaptado: diretórios, bibliotecas nativas e ferramentas específicas do sistema.
- [ ] Chat, ações de texto, provedores, Keychain e llama.cpp com Metal.
- [ ] Captura de tela, OCR e ditado com permissões solicitadas por recurso.
- [ ] Corretor contextual, assistente e automação via Acessibilidade, com limitações por aplicativo explícitas.
- [ ] Cofre no macOS, incluindo bloqueio por tela/suspensão e cliente Python compatível com IPC Darwin.
