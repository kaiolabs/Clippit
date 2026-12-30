# Clippit

**Gerenciador de área de transferência, lançador e assistente com IA para o GNOME, tudo rodando no seu
computador.** Histórico do que você copia, um lançador no estilo Raycast, corretor de texto em qualquer
campo, assistente de resposta e um chat com IA que mexe de verdade no sistema. Por padrão nada vai
para a nuvem — só quando você pede uma pesquisa na web ou liga um provedor em **Nuvem e assinaturas**.

🇺🇸 [Read in English](README.md)

## O que ele faz

| | Atalho padrão |
|---|---|
| **Lançador** — apps (achados pelo que fazem, em português ou inglês, até com letra errada), configurações, ações dos apps, pastas e arquivos, sites, contas e conversões, controles do sistema, janelas, emoji, snippets | `Alt+Espaço` |
| **Histórico** — textos, links, código, cores, arquivos e imagens, com o app de onde cada cópia veio; o texto dos prints é lido (OCR) e dá para procurar por ele; busca pelo significado; fixar, transformar, colar (como texto puro ou com formatação) | `Alt+C` |
| **Fila de colagem** — junte várias cópias e cole todas em ordem | `Alt+Q` coleta, `Alt+N` cola |
| **Seus documentos** *(opcional)* — pergunte sobre as pastas que você escolher; o modelo local responde com os trechos que usou | — |
| **Agentes em segundo plano** — feche o lançador e a IA continua; uma notificação avisa quando termina ou precisa de você, e **O que a IA fez** mostra (e desfaz) o que ela fez | `Shift+Esc` para |
| **Regras ao copiar** — ignore, apare, limpe links de rastreamento, substitua ou fixe o que você copia, por app ou tipo | — |
| **Agentes externos** *(opcional)* — um servidor MCP para o Claude Code, o Codex ou o Cursor procurarem no seu histórico e nos documentos (só leitura) | — |
| **Ditado em qualquer lugar** *(opcional)* — fale em qualquer app: o texto é colado no campo em foco, ou **Ditar para a IA** manda para o chat | `Ctrl+Alt+V` grava / termina |
| **Ler texto da tela** *(opcional)* — arraste um retângulo e o texto dele é lido aqui mesmo (OCR) e copiado | `Ctrl+Alt+R` |
| **Captura de tela** — a tela congela, você arrasta uma área e marca por cima (lápis, seta, retângulo, marca-texto, texto, passos numerados, mosaico), depois copia ou salva; a IA pode ler o texto, esconder e-mails, telefones, CPF/CNPJ e chaves, responder perguntas sobre a imagem ou traduzir. Ela nunca envia nem compartilha nada sozinha | `Alt+P` |
| **Caixa de ferramentas do dev** — JSON, Base64, URL, hashes, UUID, timestamps, JWT e trocas de caixa, direto no lançador | `>` no lançador |
| **Favoritos e histórico do navegador** *(opcional)* — favoritos (e histórico) do Firefox e dos navegadores baseados em Chromium na busca do lançador | — |
| **Cofre do histórico** — chaves de API e senhas num arquivo cifrado, fora do histórico; mover uma cópia para lá apaga todas as cópias; trava sozinho parado, ao bloquear a tela e ao suspender | comando **Cofre** (`atalho_cofre` opcional) |
| **Chat com a IA** — modelo local com 38 ferramentas: pesquisar na web, abrir apps, mexer em janelas, volume e brilho, ler e organizar arquivos, converter PDF e imagens, git, tarefas no fundo, notas, lembretes… | `Alt+I` |
| **Ações no texto** — resumir, traduzir, explicar ou reescrever o texto selecionado | `Alt+A` |
| **Corretor** — um selo ao lado de qualquer campo de texto; uma tecla corrige tudo | `Alt+O` / `Alt+S` |
| **Assistente de resposta** — lê a conversa da janela em foco (WhatsApp, Slack…) e sugere respostas | `Alt+K` |
| **Modo jogo** — tira a IA da placa de vídeo; jogos são detectados sozinhos | `Ctrl+Shift+E` |
| **Doutor** — confere todas as partes do Clippit a cada 2 minutos e corrige o que quebrar | — |

Todos os atalhos podem ser trocados em **Configurações → Atalhos**, e os modelos da IA em
**Configurações → Inteligência artificial**. **Configurações → Lançador → Guia de funcionalidades**
explica cada recurso.

## Requisitos

- **GNOME Shell 46–50 no Wayland.** O 46 é o de uso diário (sessão real no Zorin OS 18, base Ubuntu 24.04). O 47,
  48, 49 e 50 (Fedora 41–44) só foram verificados por uma fumaça headless na CI: um GNOME Shell isolado, com
  renderização por software e ferramentas de mentira, que usa o lançador, o menu da barra, um turno da IA em
  segundo plano, o ditado, o OCR por região e a tela do cofre. Ninguém usou essas versões numa sessão real ainda. O
  `metadata.json` lista exatamente as versões que passam nesse teste; numa versão mais nova pode ser preciso
  `disable-extension-version-validation`, ou use **Hyprland / Sway / niri** com a interface Quickshell (abaixo).
- Pacotes do Debian/Ubuntu (o instalador diz quais faltam).
- [Rust](https://rustup.rs) para compilar.
- Para a IA: uns 4 GB de disco. Placa de vídeo com Vulkan (NVIDIA, AMD ou Intel) deixa rápido; também
  roda no processador com o modelo pequeno.

### Prévia nativa para macOS

Histórico experimental em SwiftUI/AppKit disponível em [`apps/macos`](apps/macos/README.md)
(macOS 14+, Swift 6, desenvolvimento inicial em Apple Silicon). Reutiliza serviço Rust, sem precisar
de GNOME/Quickshell. IA e recursos avançados ainda não foram portados. Instruções de build, limites
de privacidade e validações pendentes estão nessa documentação. Instalador abaixo é para Linux.

## Instalar

```bash
git clone https://github.com/kaiolabs/Clippit.git
cd Clippit
./scripts/install.sh --deps
```

O instalador compila, instala só para o seu usuário (`~/.local`), liga os serviços, configura os
atalhos e oferece baixar o motor da IA ([llama.cpp](https://github.com/ggml-org/llama.cpp)) e os
modelos padrão ([Qwen 3.5](https://huggingface.co/unsloth)). Na primeira instalação, saia e entre de
novo na sessão para o GNOME carregar a extensão.

Para remover: `./scripts/uninstall.sh` (seus dados só são apagados se você confirmar).

### Hyprland, Sway, niri (Quickshell)

Fora do GNOME o lançador, o corretor e o assistente rodam numa interface em [Quickshell](https://quickshell.org)
no lugar da extensão do GNOME, com as mesmas telas, teclas e configurações. O `install.sh` escolhe sozinho
quando o GNOME não está rodando; no Nix, use `programs.clippit.quickshell = true;` (e `gnomeExtension = false;`).

- O `clippit-shell` sobe a interface (o serviço de usuário `clippit-shell` faz isso ao entrar). Ele registra
  Alt+Espaço, Alt+C, Alt+I, Alt+A, Alt+K e Ctrl+Shift+E no Hyprland ou no Sway sozinho, de novo a cada recarga da
  configuração. No niri, ligue as teclas na configuração dele a `clippit-shell lancador`, `historico`, `ia`,
  `acoes`, `assistente`, `modo_jogo` e `captura`.
- A captura de tela (`Alt+P`, ligada de fábrica: `captura = false` solta a tecla) é um programa à parte, o `clippit-captura`, e por isso
  funciona igual em qualquer lugar: o Clippit pega a tecla sozinho no GNOME, no Hyprland e no Sway. No niri, no KDE e
  no X11, ligue a tecla que quiser a `clippit-captura` (ou `clippit-shell captura`) na sua própria configuração; ali
  ele tira a foto com o `grim` nos compositores wlroots e com o portal do desktop nos demais.
- O `clippit-wl` lê e edita o campo de texto em foco (input-method-v2) e desenha o selo ao lado do cursor. Só um
  método de entrada roda por vez: não funciona junto com fcitx5 ou ibus.
- Precisa de `quickshell`, `wtype`, `grim`, `wl-clipboard` (o pacote do Nix já traz).
- O compositor precisa exportar `WAYLAND_DISPLAY` (e, no Hyprland, `HYPRLAND_INSTANCE_SIGNATURE`) para o
  systemd, por exemplo com `systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE` ao iniciar.

Diferenças do GNOME, porque o compositor não expõe: o painel de sugestões abre no mouse (Hyprland) ou embaixo da
janela, e não logo acima do cursor; o assistente lê a janela inteira como ela aparece na tela (uma notificação ou outra janela por cima entra no print); rolar fora do lançador não o solta (clicar
fora solta, no Hyprland); sem desfoque atrás dos painéis. No Sway 1.12 não há selo ao lado do cursor (o Sway cai
quando ele fecha); o Alt+O continua abrindo as sugestões. Não perturbe precisa de swaync, mako ou dunst; brilho
precisa do brightnessctl. `clippit-shell estado` mostra o que ele está vendo (compositor, método de entrada,
atalhos, corretor).

### Nix e NixOS

O repositório é um flake. Tem o pacote, um módulo do Home Manager (o recomendado: ele também liga os
serviços, a extensão do GNOME, os atalhos e as suas configurações), um módulo do NixOS e um ambiente de
desenvolvimento.

**Testar sem instalar:**

```bash
nix run github:kaiolabs/Clippit            # abre as Configurações
nix shell github:kaiolabs/Clippit          # todos os comandos clippit-* neste terminal
```

Sem flakes ligados, acrescente `--extra-experimental-features 'nix-command flakes'`.

**Home Manager.** Acrescente a entrada no seu `flake.nix`:

```nix
inputs.clippit = {
  url = "github:kaiolabs/Clippit";
  inputs.nixpkgs.follows = "nixpkgs";
};
```

Depois, na configuração do Home Manager (com `inputs` passado em `extraSpecialArgs`):

```nix
{ inputs, pkgs, ... }:
{
  imports = [ inputs.clippit.homeManagerModules.default ];

  programs.clippit = {
    enable = true;

    # ~/.config/clippit/corretor.conf: IA, modelos, corretor, atalhos
    settings = {
      device = "auto";
      nomes = [ "Maria Silva" "Maria" ];
      atalho_ia = "<Super>i";
    };

    # ~/.config/clippit/config.toml: histórico, privacidade, OCR, idioma
    historySettings = {
      general.max_history_items = 500;
      ui.language = "pt";
    };
  };
}
```

Todas as chaves de `settings` e `historySettings` estão em [docs/configuration.md](docs/configuration.md).
Só as chaves que você definiu são escritas: as Configurações continuam funcionando, e essas chaves
voltam ao valor do Nix no próximo `home-manager switch`.

Outras opções:

| Opção | Padrão | O que faz |
|---|---|---|
| `package` | o pacote do flake | `.override { llama-cpp = pkgs.llama-cpp.override { vulkanSupport = true; }; }` para a IA na placa de vídeo, ou `.override { withAI = false; }` para deixar a IA de fora. |
| `gnomeExtension` | `true` | Liga a extensão do GNOME (entra na lista; as suas outras extensões ficam). |
| `historyShortcut` | `"<Alt>c"` | Atalho do GNOME para o histórico; `null` não mexe nos atalhos do GNOME. |
| `freeAltSpace` | `true` | Libera Alt+Espaço (menu da janela do GNOME) para o lançador. |
| `popupAutostart` | `true` | Abre o popup do histórico escondido ao entrar na sessão. |
| `doctor` | `true` | Roda o doutor a cada 2 minutos. |

**Só NixOS** (sem Home Manager): instala o pacote para todos os usuários e liga os serviços. As
configurações ficam nas Configurações do Clippit.

```nix
{ inputs, ... }:
{
  imports = [ inputs.clippit.nixosModules.default ];
  programs.clippit.enable = true;
}
```

Ou só o pacote, pelo overlay: `nixpkgs.overlays = [ inputs.clippit.overlays.default ];` e
`environment.systemPackages = [ pkgs.clippit ];` (aí os serviços você liga:
`systemctl --user enable --now clippit.service`).

**Desenvolvimento:** `nix develop` traz o Rust, as bibliotecas do GTK/Tesseract e o clippy, e o
`cargo build` funciona como no Ubuntu.

Observações no Nix:

- O motor da IA é o `llama-cpp` do nixpkgs (no processador, por padrão). Não use "instalar llama.cpp" nas
  Configurações: ele baixa uma versão do Ubuntu que não roda no NixOS. Os modelos baixam normalmente.
- A extensão declara o **GNOME Shell 46–50** no `metadata.json`. A fumaça headless roda no 46 na CI e, como
  canário que não bloqueia, no 47–50 (um canário vermelho não derruba o workflow: olhe a cor dele); só o 46 foi
  usado numa sessão real. Numa versão mais nova o GNOME pode recusar carregar a extensão, salvo desativar a
  validação de versão.
- O ditado por voz precisa do `faster-whisper`, que não vem no pacote.

## Provedores de IA

Em **Configurações → Inteligência artificial → Nuvem e assinaturas** você pode ligar modelos na nuvem
(OpenRouter, OpenAI, Anthropic, Gemini, Groq…), apontar para uma URL compatível com a OpenAI ou usar
CLIs oficiais (Claude Code, Codex). As chaves ficam no chaveiro do sistema (ou em arquivo protegido, se
o chaveiro não existir). A nuvem vem **desligada** até você consentir.

## Privacidade

- O histórico ignora o que gerenciadores de senha marcam como sensível, textos que parecem chave ou número de cartão e os
  apps que você ignorar; dá para pausar pelo ícone da barra e só você consegue ler. A busca pelo significado e o
  índice dos documentos nascem dele e são apagados junto.
- Histórico, corretor, ditado e leitura de imagens rodam no seu computador; a IA de chat usa modelos
  locais por padrão.
- Com a nuvem desligada, nenhum conteúdo seu vai a provedores na nuvem (inclusive no modo terminal do chat);
  os limites de uso só são atualizados ao vivo com a nuvem ligada. Veja [Configuração](docs/configuration.md).
- A nuvem só entra se você ligar em **Nuvem e assinaturas** e escolher um provedor para uma tarefa.
- A internet também é usada quando você pede (pesquisa, notícias, cotação, clima) e para baixar modelos.
- A IA nunca lê arquivos que pareçam chaves ou senhas. No lançador, o que muda o sistema pelas ferramentas do
  Clippit (mover arquivos, fechar programa, rodar comando) espera **Rodar**. No chat com Codex ou Claude Code,
  o agente pede aprovação (**Permitir** / **Negar**) antes de mudar algo no nível "Pedir aprovação"; o Enter só
  confirma depois de uma pausa de 0,6 s.
- Os **agentes externos (MCP)** ficam desligados até você ligar; só leem (histórico e documentos, cada um com seu
  interruptor), nunca veem linhas que pareçam segredo, e toda leitura aparece em **O que a IA fez**.
- O **ditado em qualquer lugar** e a **leitura de texto por região** ficam desligados até você ligar, e as teclas
  deles só são reservadas enquanto estiverem ligados. A gravação e a imagem existem por segundos numa pasta que só
  você lê e são apagadas logo depois; o texto que sai passa pela área de transferência, então o histórico pode
  guardá-lo, com as mesmas regras de privacidade. A única exceção ao "roda no seu computador": se você ligar também
  a limpeza do texto ditado e o chat usar um modelo na nuvem, esse texto vai para o provedor. Esses recursos, a
  caixa de ferramentas do dev e a busca no navegador existem só na extensão do GNOME por enquanto.
- A **captura de tela** vem ligada, mas não faz nada até você apertar a tecla dela (`Alt+P`); com `captura = false`
  (**Configurações → Geral → Captura de tela**) ela fica desligada e a tecla, livre para outros programas. A imagem da
  tela existe na memória e, por instantes, numa pasta que só você lê (apagada logo depois); não há envio nem link
  para compartilhar. O mosaico e as tarjas pretas trocam de verdade os pixels que cobrem na imagem que sai (`Ctrl+Z`
  só desfaz até você copiar ou salvar). Ler o texto e esconder dados sensíveis rodam no seu computador (Tesseract);
  **Perguntar à IA** e **Traduzir** mostram antes se a pergunta vai para um modelo local ou para um provedor na nuvem,
  e o provedor só recebe a imagem selecionada depois que você clica para enviar. O que você copia é uma imagem comum
  na área de transferência, então o histórico pode guardá-la pelas regras de sempre (`privacy.enable_image_capture`).
- A **busca no navegador** fica desligada até você ligar; ela só lê seus favoritos (e o histórico, se você
  escolher), descarta endereços com credenciais ou tokens e nunca copia nada para o histórico da área de
  transferência.
- O **cofre do histórico** guarda chaves de API e senhas num arquivo cifrado, fora do histórico da área de
  transferência (XChaCha20-Poly1305, chave derivada da sua senha com Argon2id). Protege contra quem lê o seu disco
  ou um backup dele. **Não** é criptografia do histórico inteiro, guarda só texto, não há recuperação da senha e,
  com o cofre aberto, outro programa rodando como você ainda consegue pedir o conteúdo ao daemon (ele trava sozinho
  parado, ao bloquear a tela e ao suspender). **Mover para o cofre** apaga o original em todo o Clippit (fixados e
  linhas do histórico) com *secure delete* do SQLite, que é o melhor possível em SSD e em sistemas de arquivos
  copy-on-write. Existe na extensão do GNOME e em **Configurações → Privacidade → Cofre**.

## Documentação

- [Como contribuir](CONTRIBUTING.md) — organização do projeto, como rodar em desenvolvimento, os
  scripts e as regras de código, commits e pull requests (em inglês).
- [Configuração](docs/configuration.md) — todas as opções do `config.toml` e do `corretor.conf`.
- [Histórico de versões](CHANGELOG.md)

## Licença

[MIT](LICENSE)
