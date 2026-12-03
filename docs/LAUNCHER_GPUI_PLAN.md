# Plano: launcher único em Rust + GPUI

Status (2026-12-02): etapas 1 a 8 feitas; 8 (FM2 aceita os dois discos) entregue em ramos, sem junção: comum `claude/fm2-dois-discos-1ef3f9`, FM2 `feature/fm2-dois-discos`, BoF4 `docs/guia-disco-patch` (só a linha do guia). Próximo passo: ela testa a build do FM2 e decide a junção.

Uma base de código só, com o mesmo comportamento e as mesmas telas, de onde
cada jogo monta e entrega o seu próprio exe de launcher, com nome, ícone,
cores, fontes e imagens dele. Não existe um launcher que escolhe o jogo. Isso
substitui as cópias
C++ + SDL3 + Dear ImGui que hoje vivem em cada jogo
(`BreathOfFire4Recomp\launcher`, ~11 mil linhas; `WildArms2Recomp\launcher`,
~8 mil linhas, cópia adaptada). Primeiros jogos: Wyrmbreath IV (Breath of Fire
IV), Savage Arms 2 (Wild Arms 2), Vanguard Sortie II (Front Mission 2, que ainda
não tem launcher).

Decisões já tomadas por ela (2026-11-26): Rust + GPUI (gpui-kit); o launcher
inteiro anda por controle e por mouse, com foco sempre visível; interface em
inglês e português, escolhida pelo idioma do sistema; cada jogo mantém suas
cores e tema como base; mockup de todas as telas; direção visual "Tela-título"
(o launcher é a tela-título do jogo: arte cheia, menu à esquerda com o cursor do
jogo, cada tela abre como janela de RPG à direita); opção de idioma do texto do
jogo além do idioma da interface.

Aprovado por ela em 2026-11-26 (plano e mockup v3), com um acréscimo sem
mockup: **Arte do launcher** vira item do menu inicial, logo abaixo de
Configurações, em vez de ficar em Mais. Ele troca o fundo e o logo da
tela-título: o original do jogo, uma das artes do SteamGridDB (pede a chave,
como no atalho da Steam) ou um arquivo do jogador. A escolha vai para
`launcher_custom\` (fora do git, ao lado do exe), a tela-título troca na hora
e "Voltar ao original" desfaz.

Contexto de produto: [`launcher/PRODUCT.md`](../launcher/PRODUCT.md). Contrato
visual: `launcher/.impeccable/surfaces/launcher.md`. Mockup navegável (fora do
repositório, por usar arte dos jogos):
`K:\src\psxrecomp-gestao\launcher-mockups\launcher-telas.html`, montado por
`build.py` a partir de `launcher.src.html`.

---

## 1. O que os launchers de hoje fazem

O que precisa sobreviver ao porte. "BoF4" e "WA2" indicam onde só um tem.

| Tela / função | O que faz | Onde (BoF4) |
| --- | --- | --- |
| Início | Jogar, estado da instalação, atalhos para as outras telas, Ko-fi no rodapé | `screens.cpp` main_screen :1748, rodapé :1700 |
| Instalar do disco | Escolhe o `.cue`, confere série e hash do disco, roda o kit escondido (`kit\python\python.exe kit\kit_build.py --cue <cue> --game-dir <dir>`) e lê o progresso de `build\progress.txt` | setup_screen :2095, install_screen :2001, comando :711 |
| Dois discos (WA2) | SCPS-10089 e SCPS-10090; `[disc] cue` e `cue2` | `WildArms2Recomp\launcher\src\disc.cpp` |
| Idioma do texto (WA2) | Passo de instalação: texto japonês (`WA2_TEXT=0`) ou inglês | WA2 `screens.cpp` :588 |
| Configurações | As abas da tabela de opções do jogo (tela, HDR, gráficos, CRT, efeitos, luzes, filtros, turbo); grava `settings.toml` e a ini do launcher | config.cpp :487-525; adv_graphics_screen :3326 |
| Teclas e controle | Teclado e controle por botão; captura do controle (só BoF4); grava `keybinds.ini` e `config.ini [KeyMap]` pelo código do framework | `controls_cfg.cpp` |
| Update | Release mais recente do repositório do jogo no GitHub; zip + `.sig` ECDSA P-256 sobre `"<Nome> <versão>\n<sha256>"` com `assets\update-key.pub`; reabre com `--updated`; nunca mexe em saves | `update.cpp`, update_modal :1564, :1527 |
| Manual | `manual_en.md` / `manual_pt.md`, idioma pelo sistema, troca na tela | manual_modal :2993, :2983 |
| Hacks (BoF4) | Aplica patches no disco (vcdiff + xz, ferramenta GPL `bof4_hackdisc.exe`); `[hacks] japanese_disc` | hacks_modal :2762, `hackfiles.cpp` |
| Conquistas | RetroAchievements: entrar, modo, lista; `retroachievements.ini` | achievements_screen :2346, login_modal :2541 |
| Saves e backup | Cópia dos saves, pasta de nuvem (`--cloud-home`) | `userdata.cpp`, files_modal :1412 |
| Atalho na Steam | Escreve `shortcuts.vdf`, arte do SteamGridDB | steam_modal :2611, `steam.cpp` |
| Desinstalar | Apaga o que o kit gerou, chave de registro do desinstalador | uninstall_modal :1653 |
| Abrir o jogo | `<exe> --no-launcher` (pula o launcher interno do runtime) | :906 |

Diferenças por jogo, que viram configuração (seção 3): nome público, exe,
série(s) do disco, repositório e chave do update, id do RetroAchievements
(WA2 11313), chave de registro, pasta do jogador (`Documents\My Games\<nome>`),
nome da ini do launcher (`bof4_launcher.ini`, `sa2_launcher.ini`), hacks,
passo de idioma, captura do controle, arte e paleta.

### Opções de linha de comando (iguais nos dois, `main.cpp` :85-116)

`--play`, `--dry-run`, `--allow-writes`, `--game-dir DIR`, `--steam-root DIR`,
`--shot out.png`, `--keys`, `--state N`, `--install CUE`, `--uninstall`,
`--update-api URL`, `--cloud-home DIR`, `--selftest NAME [ARG]` (hacks,
controls, disc, files, userdata, restamp, update, steam, login, ra) e `--updated`
(vindo do próprio update). `--shot` e `--state` ligam `--dry-run` sozinhos, a
menos que venha `--allow-writes`. Variáveis de teste: `BOF4_TEST_SGDB_KEY`,
`BOF4_TEST_PASS`.

Quem usa: no BoF4, `tools\local\fps60\wt.py`, `tools\local\sgl\*.py`,
`tools\local\turbo_audio\*.py`, `tools\perf_walk.py`, `tools\local\prof_*.py`.

---

## 2. Onde mora no framework

- **A base comum** mora no framework, na pasta `launcher/` da raiz, irmã de
  `runtime/` e `recompiler/`: um workspace Cargo próprio (`launcher/Cargo.toml`)
  com o crate `psxrecomp-launcher` (todas as telas e o comportamento). Fica fora
  do CMake do runtime: o runtime não depende dele e ele não depende do runtime,
  a não ser pelos arquivos C da seção 4. Os jogos já trazem o framework como
  submódulo (`psxrecomp/`), então a base chega a cada um sem cópia.
- **O que é de cada jogo** mora no repositório do jogo, em `launcher/`:
  `launcher.toml` (seção 3), as fontes, o ícone, o manual en/pt e a chave do
  update. Nenhuma linha de código Rust por jogo; se um dia um jogo precisar de
  uma tela só dele, ela entra na base, ligada por `[features]`.
- **Cada exe é montado no build do jogo.** O CMake do jogo chama uma função nova
  do framework,
  `psxrecomp_add_launcher(OUTPUT "Wyrmbreath IV Launcher.exe" CONFIG launcher/launcher.toml)`,
  que roda `cargo build --release` com `PSX_LAUNCHER_GAME=<caminho do launcher.toml>`.
  O `build.rs` lê esse arquivo, valida, e grava dentro do exe a configuração, o
  tema, as fontes, o ícone e os dados de versão do Windows (nome do produto,
  descrição) do jogo. Sai um exe com a identidade do jogo, que não depende de
  arquivo de configuração ao lado e não serve para outro jogo. O `target/` é
  separado por jogo (`<build do jogo>/launcher-target`), para dois jogos não
  trocarem arquivos no meio do build.
- Ficam fora do exe, ao lado dele: o manual (o jogador pode ler o arquivo) e a
  arte, que continua local (`launcher_art\`, fora do git) ou do SteamGridDB, como
  hoje.
- Alvo Rust `x86_64-pc-windows-msvc` (toolchain em `K:\rust`, MSVC em
  `K:\BuildTools`). Todo build pela fila
  (`pwsh -NoProfile -File ~/.claude/scripts/fila-build.ps1 -Nome launcher-gpui cargo build --release`).

Módulos do crate (um arquivo cada, sem camadas a mais):

| Módulo | Papel |
| --- | --- |
| `main.rs` | CLI, escolha da tela inicial, `--selftest` |
| `game.rs` | lê e valida `launcher.toml` |
| `files/` | pasta do jogador, inis, `settings.toml`, `retroachievements.ini` |
| `ffi.rs` + `build.rs` | o código C do framework compilado junto (seção 4) |
| `pad.rs` | controle por SDL3 numa thread, vira Actions do GPUI |
| `disc.rs`, `kit.rs` | série e hash do disco; rodar o kit e ler o progresso |
| `update.rs` | release, download, assinatura, troca e reabertura |
| `ra.rs`, `steam.rs`, `saves.rs`, `hacks.rs`, `uninstall.rs` | uma função cada, como hoje |
| `ui/` | uma view por tela, tema, fontes, texto en/pt |

---

## 3. Como cada jogo configura o launcher

Um arquivo `launcher/launcher.toml` no repositório do jogo. Exemplo do BoF4:

```toml
[game]
name = "Wyrmbreath IV"            # nome público, nunca o oficial
exe = "WyrmbreathIV.exe"
user_dir = "Wyrmbreath IV"        # Documents\My Games\<user_dir>
registry_key = "WyrmbreathIV"
id = "SLUS-01324"              # o id do game.toml: pasta e conferência dos pacotes de textura
launcher_ini = "bof4_launcher.ini" # mesmo nome de hoje: o jogador não perde nada

[[disc]]
serial = "SLUS-01324"
label = { en = "Disc", pt = "Disco" }
# WA2: dois [[disc]], SCPS-10089 e SCPS-10090, com rótulos Disco 1 / Disco 2
# FM2: [disc.patch] = a outra versão (tamanho/MD5), o patch (nome/MD5) e a imagem que sai
# (nome/tamanho/MD5); o passo Disco monta a imagem em <jogo>\disc (game_schema.rs, DiscPatch)

[install]
kit = "kit/kit_build.py"
python = "kit/python/python.exe"

[game_language]                   # idioma do texto DENTRO do jogo (não o da interface)
values = [ { id = "en", label = "English" }, { id = "pt-BR", label = "Português (Brasil)" } ]
env = "<variável que o jogo lê>"  # BoF4: a definir junto com a tradução pt-BR; escolha em [game] language
# WA2: values = en e ja, env = "WA2_TEXT", ja com env = "0". FM2: sem [game_language] (o jogo é recompilado do disco traduzido)

[update]
repo = "maliquem/Wyrmbreath-IV"
key = "launcher/update-key.pub"

[achievements]
ra_game_id = 0                    # 11313 no WA2; 0 esconde a tela

[features]
hacks = true                      # só BoF4; lista em [[hack]]
pad_capture = true

[art]
background = "launcher_art/background.png"   # local ou launcher_custom do jogador
logo = "launcher_art/logo.png"

[manual]
en = "launcher/manual/manual_en.md"
pt = "launcher/manual/manual_pt.md"

[theme]                           # papéis, não cores soltas; valores do ui.h do launcher original
surface      = "#b5ad8c"          # janela (pergaminho do BoF4)
field        = "#a39b78"          # caixa de texto, caminho
foreground   = "#393939"
text_shadow  = "#9c9c7b"
muted        = "#4f4a3e"
border       = "#634a5a"
bevel        = "#ded6ad"          # filete interno da janela
selection    = "#d8b07c"          # linha em foco: fundo, filete e texto
selection_line = "#dd5765"
selection_ink  = "#c4362f"
tab          = "#3a3436"          # aba ativa e o texto dela
tab_ink      = "#efe8cf"
bar          = "#848c73"          # barras de progresso e medidores
primary      = "#634a5a"          # botão padrão
on_primary   = "#efe8cf"
success      = "#3d6a31"
warning      = "#97560f"
danger       = "#b0322a"
font_display = "launcher/fonts/DotGothic16-Regular.ttf"
font_body    = "launcher/fonts/DotGothic16-Regular.ttf"
cursor = "triangle"               # forma do cursor de foco do jogo

[support]
kofi = "https://ko-fi.com/maliquem"
```

- O tema vira um `Palette` global do launcher na partida (`ui/theme.rs`): as
  telas só usam papéis (fundo, superfície, texto, primário, borda, estados, e os
  da tela-título e da moldura, que o `Theme` do gpui-kit não tem), nunca hex no
  código, como pedem as Design Guides. Se o porte usar componentes do kit, o
  `Theme` dele recebe as mesmas cores na partida.
- Uma tela ou recurso que o jogo não declara não aparece (sem hacks, sem
  RetroAchievements, um disco só).
- O `build.rs` valida o arquivo no build do jogo e recusa com mensagem clara campo
  faltando, cor ilegível ou contraste de texto abaixo de 4.5:1.
- Textos da interface ficam em `ui/text.rs` (en e pt), escolhidos pelo idioma do
  sistema (`sys-locale`), com troca manual nas Configurações gravada na ini.
- Idioma do jogo (pedido dela, 2026-11-26): é outra opção, separada da interface.
  Aparece no passo 2 da instalação e em Configurações → Jogo, nos três jogos,
  com os valores de `[game_language]`. No BoF4 são English e Português (Brasil),
  com a tradução pt-BR que está sendo terminada; o jogo também troca por dentro,
  então o launcher só grava a chave que o jogo lê e mostra o valor atual. Na
  primeira vez, o valor inicial segue o idioma do sistema.
- Cores das janelas (pedido dela, 2026-11-26): cada janela usa as cores do
  launcher original do jogo, tiradas do `ui.h` dele (BoF4: pergaminho com borda
  vinho e filete claro; WA2: verde-escuro com borda dourada; FM2: o tema atual).
  A arte e o menu da tela-título continuam como no mockup. Três pares do BoF4
  ficam abaixo de 4.5:1 de propósito, por fidelidade: texto fraco #4f4a3e no
  pergaminho (cerca de 3.9:1), texto em foco #c4362f no fundo de seleção
  (cerca de 3.1:1) e texto #393939 nas caixas de texto #a39b78 (cerca de
  4.1:1). A etapa 2 somou mais três, as cores de estado do original no
  pergaminho: sucesso #3d6a31 (cerca de 2.8:1), aviso #97560f (cerca de
  2.6:1) e perigo #b0322a (cerca de 2.8:1). O `build.rs` aceita esses pares só
  com `allow_low_contrast` declarado no `launcher.toml`, para ela decidir.
  *Decisão dela (2026-11-26):* "pode clarear, mas deixe a fonte como está". As
  seis cores de texto do BoF4 escureceram no mesmo matiz só até 4.5:1, e o
  `allow_low_contrast` saiu: texto fraco #443f35, foco #842420, texto #313131,
  sucesso #294721, aviso #5f3609, perigo #76221c. A fonte do WA2 e do FM2 fica
  como está, mesmo com o "f" parecido com "F".
- Todas as opções do original (pedido dela, 2026-11-26): as Configurações não
  têm lista própria. Abas, linhas, valores, padrões, peso na placa, "pede outra
  opção" e perfis vêm da tabela de opções de cada jogo (`bof4_options.c`,
  `wa2_options.c`, `fm2_options.c`), lida pela mesma FFI. Abas de hoje: BoF4
  Tela, HDR, Gráficos, CRT, Efeitos, Luzes, Filtros; WA2 Tela, Gráficos, CRT,
  Filtros; FM2 Gráficos, CRT, Filtros, Tela, Turbo. O launcher só soma duas
  abas suas: Jogo (disco, idioma do jogo, abrir pela Steam) e Launcher (idioma,
  procurar update). Uma opção que depende de outra desligada aparece apagada,
  com o motivo, e não recebe foco.
- Teclas e controle saem do modelo de controles de cada jogo
  (`bof4_controls_model.c`: Controle, Teclado, Mouse; `wa2_controls_model.c`:
  Controle, Teclado; FM2, sem launcher hoje, usa a lista genérica de botões do
  framework). Tecla já usada por outra ação abre a pergunta antes de trocar.
- Setup inicial (pedido dela, 2026-11-26): os passos do original, mais o idioma
  do jogo. BoF4: Disco, Idioma, Hacks, Conquistas, Backup, Steam, Instalar.
  WA2: Discos, Idioma, Conquistas, Backup, Steam, Instalar. FM2: o mesmo sem Idioma. O disco
  mostra os estados do `disc.cpp` (nenhum, imagem completa com faixas e série,
  erro com o motivo) e Continuar só acende com o disco certo. Instalar tem
  pronto, montando (com detalhes), parou (abrir o log, tentar de novo) e pronto
  para jogar.

---

## 4. Formato dos arquivos e opções de linha de comando

**Regra: nenhum arquivo do jogador muda de nome, de formato ou de lugar.** Quem
atualiza abre o launcher novo e encontra tudo como deixou.

- `keybinds.ini` e `config.ini [KeyMap]`: o dono do formato é o framework
  (`runtime/src/psx_keybinds.c` com a API de rebind para o launcher, `write_ini`
  L241, `load_ini` L289; `runtime/src/host_keymap.c`, `host_keymap_load` L192,
  `host_keymap_save` L347). O launcher compila esses arquivos C com o crate `cc`
  e chama por FFI, como o launcher C++ faz hoje. Um formato, uma fonte. O mesmo
  vale para a escolha do perfil de GPU (`quality_tier.c`, `quality_probe.c`).
- `<jogo>_launcher.ini`, `retroachievements.ini`, `disc.cfg`, `userdir.cfg`:
  reescritos em Rust com um leitor e gravador de ini que guarda chaves
  desconhecidas, comentários e ordem.
- `settings.toml`: `toml_edit`, que muda só a chave tocada e mantém o resto.
- Teste de ouro: arquivos gravados pelo launcher C++ atual (BoF4 e WA2) entram
  em `launcher/tests/fixtures/`; o launcher novo lê, grava sem mudar nada e o
  resultado sai igual byte a byte; depois muda uma opção e confere só a linha
  dela.
- Linha de comando: as mesmas opções da seção 1, com o mesmo sentido, os mesmos
  códigos de saída e a mesma saída dos `--selftest`, para que os scripts de teste
  dos jogos rodem sem mudança. As variáveis `BOF4_TEST_*` ganham nomes neutros
  (`PSX_LAUNCHER_TEST_*`) e os nomes antigos seguem aceitos.
- `--shot out.png` tira a foto da janela sem mostrá-la (o equivalente do
  `--hidden-window`); `--keys` entra como Actions do GPUI, o mesmo caminho do
  teclado e do controle; `--state N` abre a tela N.

---

## 5. Protótipo no Windows, antes de portar

Pasta `launcher/` com o mínimo para provar o que pode derrubar o plano. Só
depois dele passar começa o porte.

O protótipo tem: a janela de 1280×800 na escala do monitor; a tela inicial no
tema lido do `launcher.toml`, trocando entre os três jogos só pela config; o
menu andado por teclado, mouse e controle; os três exes (um por jogo) montados
pela mesma base, cada um só com o `launcher.toml` do seu jogo; uma tela de Configurações com linhas
que mudam no lugar; textos en/pt pelo idioma do sistema; `--shot` e `--state`.

Passa quando:

1. Compila pela fila com MSVC, com `psx_keybinds.c` e `host_keymap.c` no build
   (o framework hoje compila com MinGW; ver
   [`C11_SOURCE_COMPATIBILITY.md`](C11_SOURCE_COMPATIBILITY.md)) e lê e grava um
   `keybinds.ini` de verdade igual ao do launcher C++.
2. O controle anda pelo menu com o foco visível. O GPUI não lê controle: o SDL3
   (já usado pelo framework) roda só o subsistema de gamepad numa thread e manda
   Actions para a janela. Os nomes de botão e GUIDs têm de ser os mesmos que o
   jogo grava, por isso SDL3 e não `gilrs`.
3. As fontes pixel saem nítidas em tamanho inteiro e a arte escala sem borrar
   (vizinho mais próximo).
4. `--shot` grava o PNG com a janela escondida.
5. Números medidos, sozinho na fila: tamanho do exe, tempo até a primeira tela,
   CPU parada (o GPUI só redesenha quando algo muda), memória. Referência: o
   launcher C++ atual na mesma máquina.

Se o item 2 ou o 4 não fechar, para e volta para ela antes de seguir.

### Resultado do protótipo (2026-11-26)

1. Passa. MSVC (rustc 1.99.1) pela fila, os dois `.c` do framework no
   `build.rs`. `--selftest controls DIR`: o `keybinds.ini` de uma build real
   volta byte a byte depois de ler e gravar, e trocar um botão muda uma linha
   só. O `[KeyMap]` do `config.ini` é reescrito pelo C no formato dele (pode
   mudar de lugar na primeira gravação) e fica estável depois; o launcher C++
   usa o mesmo C, então o formato é o mesmo.
2. Feito, falta conferir com um controle de verdade: thread SDL3 só com
   gamepad (SDL 3.4.20 do `sdl3-sys`, o framework fixa 3.4.10), D-pad e
   analógico com repetição, A/B, LB/RB nas abas; só age com a janela em foco.
3. Passa nas fotos: fontes na grade de 16 pixels do dispositivo, logo ampliado
   por fator inteiro (vizinho mais próximo) ou reduzido quando não cabe. O
   fundo é ilustração (jpg) e cobre a janela com escala suave; se algum jogo
   trouxer fundo em pixel art, ele ganha o mesmo tratamento do logo.
4. Passa: a janela escondida só ganha tamanho de verdade depois de um
   `resize`; aí desenha e grava. 2560×1600 na escala 2.
5. Medido sozinho na fila, 5 vezes cada, BoF4:

   | | GPUI | C++ |
   |---|---|---|
   | exe | 26,4 MB | 7,3 MB |
   | `--shot` até o PNG | 0,71 s | 2,06 s |
   | memória (pico) | 122 MB | 131 MB |

   O exe maior é o GPUI e o DirectX dele. CPU parada não foi medida: precisa
   da janela visível na tela dela.

Fica para o porte: a janela tem 1280×800 lógicos fixos e não cabe numa tela
1920×1080 a 150% (área útil de 1280×720). O porte reduz o conteúdo por igual
quando a tela é menor, como o launcher C++ faz.

---

## 6. Ordem do porte

Cada etapa termina com o teste dela passando e as telas conferidas por foto
(subagente) nos três temas.

1. **Núcleo sem tela:** `launcher.toml`, arquivos do jogador, FFI, CLI,
   `--selftest` (disc, files, userdata, controls, restamp) e os testes de ouro
   da seção 4.
   *Feito (2026-11-26):* `files/` (ini e settings.toml editados no lugar),
   `disc.rs`, `userdata.rs`, `states.rs`, `platform.rs`, `selftest.rs` e a
   linha de comando inteira do C++. Testes de ouro em `launcher/tests/fixtures`
   (arquivos do C++ do BoF4 e do WA2, chave e token trocados por falsos) e
   `launcher/tests/compare_cpp.py`, que roda os selftests disc, userdata,
   restamp e restamp-dir nos dois launchers: saída, código de saída e arquivos
   iguais (o files foi comparado à mão, por causa das linhas de gráficos).
   `--play`, `--install` e `--uninstall` recusam até a etapa 2. Diferenças aceitas: um
   settings.toml em CRLF fica em CRLF (o C++ passava tudo para LF); um
   disco que dá boot de subpasta tem serial `SCPS-10089` (o C++ do BoF4
   dizia `EXE\SCPS-10089`); o arquivo do launcher sem uma chave fica sem ela
   (o C++ escrevia todas com o padrão; a falta é lida como o padrão). Ficam
   para a etapa 3, com as telas que os usam: o visual de gráficos
   (`bof4_graphics.txt`, `[visual] enhanced_look` no selftest files) e o
   modelo de controles do BoF4 (o selftest controls de hoje é a ida e volta
   de keybinds/config.ini pelo C do framework). `PSX_LAUNCHER_TEST_*` (aceitando
   `BOF4_TEST_*`) entra com o controle, a Steam e o login, que são quem os lê;
   `remove_after_exit` entra com o desinstalar (etapa 2).
2. **Início e Instalar:** Jogar com `--no-launcher`, detecção do disco (um ou
   dois), passo de idioma do jogo (os três), kit escondido com progresso, desinstalar.
   *Feito (2026-11-26):* `player.rs` (o estado do jogador), `kit.rs` (o kit
   escondido e o progress.txt), `ui/flow.rs` (o que cada botão faz) e
   `ui/panels.rs` (janelas Instalar e Mais, diálogo, aviso, painel de estado,
   cobertura do Jogar). `--play`, `--install CUE` e `--uninstall` como no C++;
   `--state` vai de 0 a 10 para as fotos. O menu troca Instalar por Jogar quando
   o jogo está montado. Desinstalar fica em Mais… e só aparece num jogo
   instalado pelo pacote (ou em teste), para nunca apagar uma pasta de
   desenvolvimento; o C++ só o oferecia por `--uninstall`. O painel de estado
   diz "Disco SERIAL conferido" sem o nome do jogo original (o `launcher.toml`
   não o tem). Ficam para a etapa 4: refazer os carimbos dos states depois de
   montar. Ficam para a etapa 6: a imagem dos Mods, Steam e Arte em Mais…, os
   passos de RetroAchievements, Backup, Steam e Mods do setup e o START do
   controle. Ficam para a etapa 4, com o Update, que mexe no kit: o status e o
   motivo de erro que o kit escreve no progress.txt vêm em inglês e aparecem
   assim na interface pt. A janela some 1,5 s depois do Jogar (o C++ escondia na
   hora) para a cobertura "Abrindo…" aparecer enquanto o jogo abre. `--install`
   só monta e não conclui o setup, como no C++.
3. **Configurações e Teclas:** linhas fixas com valor mudando no lugar, captura
   do controle.
   *Feito (2026-11-26):* as abas de opções de cada jogo vêm do C do próprio jogo
   (`proto/<jogo>/options.c`, `c/launcher_options.h`, `options.rs`), com perfis,
   render, HDR, discos, idioma do jogo e do launcher em `ui/settings.rs`. A janela
   Controles é a mesma janela sobre as abas do C de controles do jogo
   (`proto/<jogo>/controls.c`, `c/launcher_controls.h`, `controls.rs`): escolhas,
   botões de face, linhas fixas, títulos de seção e teclas. Uma linha de tecla
   espera a nova tecla como o jogo (Esc cancela, Backspace/Delete deixa sem
   tecla, linha de atalho leva o Ctrl/Alt/Shift junto, linha de botão aceita o
   modificador sozinho); tecla já usada noutra linha da aba abre "Tecla em uso"
   com Cancelar, Usar nas duas (ou Mover, quando o jogo não deixa as duas) e
   Trocar. Grava keybinds.ini, config.ini, input.ini (faces, como o runtime
   lê e escreve) e o arquivo próprio do jogo. Textos pt em
   `proto/<jogo>/controls_pt.toml` (por texto inglês, com modelos `{}`);
   `--selftest controls-ui DIR` lista a janela nos dois idiomas e falha se faltar
   português. `--state 11` abre Controles, `12` o "Tecla em uso" e `13` a
   captura do botão do controle (BoF4: o botão apertado troca de função com o
   da linha, Back cancela). Como no original, a janela mostra o controle em uso
   ("Controller: nome (família)") e, no BoF4, as ações fora dos atalhos e o
   quadro do mouse (`lc_tab_note`). keybinds.ini e config.ini são gravados num
   `.tmp` e trocados de uma vez. Ficam de fora: captura de botão do mouse; o
   GPUI não diferencia teclado numérico nem modificador da direita (fica o da
   esquerda); o português só é conferido nos textos do estado atual (rótulos
   que mudam com outra escolha podem faltar); as
   teclas reservadas do FM2; no WA2, as teclas das 9 ações e a segunda tecla
   (como no launcher antigo, ficam no jogo: a tabela de botões das ações está
   no save).
   *Buracos fechados (2026-12-02):* perfil sugerido pela placa de vídeo
   (`lo_profile_for_gpu`, BoF4: `bof4_gpu_pick.c` + `quality_tier.c` do
   framework); HDR do Windows lido pelo DXGI (`platform::screen_in_hdr`): ajuda
   e aviso mudam com ele; "Ligados agora: pesados, médios, leves"
   (`lo_option_off_value`, só BoF4); de Personalizado, esquerda ou direita volta
   ao último perfil, também pelo botão "Voltar para <perfil>"; cauda "Pede a
   Correção 3D · Com o HDR ligado..." (`lo_option_needs`); Ícones
   "Auto (família)" e as dicas do pé seguem o controle em uso ou a escolha de
   Ícones (`lc_icons`, `pad::family`, relido quando o jogo volta); barra de
   rolagem na lista. Padrões: por aba e "Restaurar todos os gráficos" (decisão
   dela, 2026-12-02). Fotos: `PSX_LAUNCHER_TEST_PAD` (none, ps, xbox, switch) e
   `PSX_LAUNCHER_TEST_HDR` (on, off) fazem as vezes do controle e da tela.
4. **Update:** `ureq` + `rustls`, `p256` para a assinatura, `zip`; mesma
   mensagem assinada e mesma chave, reabre com `--updated`; teste com
   `--update-api` num servidor local (selftest update).
   *Feito (2026-11-26):* `update.rs` (o release, a assinatura, o download e a
   troca dos arquivos, que volta atrás se um arquivo falhar) e `ui/updating.rs`
   (o diálogo, a pergunta dos states, a janela de remarcar, "Remarcar states" no
   menu). A janela não fecha enquanto os arquivos são trocados. As frases do
   `progress.txt` do kit do BoF4 aparecem em português (`kit_text`; as de um kit
   novo entram ali, e uma frase desconhecida aparece em inglês). O selftest
   `update` imprime a mesma linha do antigo; o caminho com o servidor local está
   nos testes de `update.rs`, com chave própria do teste. As notas da versão
   mostram só as nove primeiras linhas, e "Restaurar a cópia" copia na própria
   thread da janela.
5. **Manual:** markdown en/pt (componente de markdown do gpui-kit, ou
   `pulldown-cmark` se ele não servir).
   *Feito (2026-12-02):* `ui/manual.rs` lê o formato dos manuais antigos
   (`#`, `##` capítulo, `###` seção, `- `, `![legenda](arquivo)`, `**negrito**`)
   sem dependência nova. `[manual] en`, `pt` e `pictures` no `launcher.toml`.
   Abre por Manual no menu, F1 ou Y; linha "Idioma do manual", lista de
   capítulos, texto rolável com barra. Figuras lidas em segundo plano.
   FM2 sem manual (o repositório não tem). Os manuais citam teclas do launcher
   antigo: atualizar na etapa 7.
6. **O resto:** Conquistas e conta (RetroAchievements), Saves e backup, Steam e
   SteamGridDB, Arte do launcher (fundo e logo), Mods.
   - **Mods, não Hacks** (pedido dela, 2026-11-26): o jogador nunca lê "Hacks";
     menu, setup, telas, textos e manuais dizem "Mods" nos dois idiomas. Os
     patches de disco do BoF4 (`[hacks]`, `bof4_hackdisc.exe`) entram nessa
     página; os nomes internos do `launcher.toml` podem ficar.
   - **Texturas HD em Mods** (pedido dela, 2026-11-26), como
     `docs/HD_TEXTURE_PACKS.md` descreve a página Mods (plugin
     `psx.hd-textures`, pacotes do DuckStation em PNG/JPEG/WebP): ligar e
     desligar; pasta do pacote com "Abrir pasta" e "Trocar pasta" (padrão
     `mods/texture-packs/<game-id>`, criando `replacements` e `dumps`);
     "Carregar substituições"; "Extrair texturas". Valem no Jogar. As
     substituições aparecem em "Vulkan (Recommended)" e em OpenGL (correção
     da Gestão, 2026-11-26: o "só OpenGL" do doc era do Vulkan antigo; provado
     no ramo `claude/hd-tex-vulkan-17ff9d`). Só "Software" e "Vulkan (direct)"
     mostram a arte original: se o launcher oferecer um desses, o aviso fica
     só nele. O launcher não troca o render sozinho.
   - **Conferir o pacote ao escolher a pasta** (pedido dela, 2026-11-26): mesma
     regra de `gpu_hd_textures_validate_install` (`runtime/src/texture_pack_install.cpp`
     do PSXRecomp original): acha a pasta do pacote mesmo escolhendo uma acima
     ou a própria `replacements`, confere o código do jogo (`game_ids` do
     `texture-pack.toml` ou o nome da pasta) e que há um pacote só, recusa
     links, abre cada imagem e confere nome no formato do DuckStation, escala
     inteira e igual nos dois eixos, até 65536 imagens e 4 GB. Mostra
     "N imagens validadas" ou o motivo. Caminho escolhido: ligar ao launcher o
     próprio C++ do framework (como os dois arquivos C de hoje), trazendo o
     `.cpp` do original para `runtime/src` neste ramo; ele usa o
     `duck_texture_parse_name` e o `texture_image_decode` que o runtime usa,
     então aceita e recusa exatamente o mesmo. Um port para Rust teria de
     repetir os decodificadores. Referências no original: `gpu_hd_textures.h:19`,
     `mod_runtime.cpp` 1058-1103 e 1456-1488 (recurso `texture_game_id`),
     `tests/test_mod_runtime.cpp:143`, `docs/MOD_PACKAGES.md` ("Owner-selected
     resources").
   *Conquistas feitas (2026-12-02):* `ra.rs` (login2, achievementsets,
   unlocks normal e Hardcore, insígnias; cache em `launcher_cache`) e
   `ui/account.rs`: item Conquistas no menu quando `[achievements] ra_game_id`
   existe (BoF4 11292, WA2 11313; FM2 sem), lista com filtro (todas, ganhas,
   faltam, perdíveis), insígnia apagada até ganhar, ligar/desligar, sair, abrir
   no site; janela Entrar (usuário e senha, a senha nunca é gravada, só o token
   no `retroachievements.ini`) e passo Conquistas no setup. Campos de texto
   com contexto `LauncherTyping` (letras não viram atalho; setas, Tab, Enter
   e Esc andam como no resto). Selftests `login USER` (senha em
   `PSX_LAUNCHER_TEST_PASS`) e `ra DIR`; `--state 20` a `23`. O modo
   online/local não aparece (o antigo também não mostrava).
   *Steam e Arte feitas (2026-12-02):* `steam.rs` (shortcuts.vdf binário, app id
   crc32, arte em `config\grid`, conta do loginusers.vdf, fecha e reabre a
   Steam, SteamGridDB v2 pelo nome do original em `[steam] sgdb_search`) e
   `ui/shortcut.rs`: Mais… › Atalho na Steam… (nome, chave, cinco artes com
   ←→, Pela Steam, estado da Steam, Adicionar/Atualizar com as fases), passo
   Steam no setup de todos os jogos, linha Pela Steam na aba Jogo (vale na
   próxima vez que o jogo for posto na Steam). A chave só fica salva quando
   funciona. `ui/art.rs`: Arte do launcher no menu (Fundo e Logo: o seu,
   Original, SteamGridDB n de m, Arquivo…; prévias; Usar; Voltar ao original);
   `launcher_custom\background` e `logo` vêm antes da arte do jogo.
   `--steam-root` faz as vezes da Steam; `--selftest steam [ROOT]` (arte com
   `PSX_LAUNCHER_TEST_SGDB_KEY`); `--state 24` a `29`.
   *Mods feito (2026-12-02):* item Mods no menu (antes de Conquistas) quando o
   jogo tem patches de disco (`[features] hacks`, BoF4) ou o pacote
   `mods/bundled/psx.enhancement.hd-textures` (BoF4 e FM2), com uma aba para
   cada. Patches (`hacks.rs`, `ui/mods.rs`): os quatro do BoF4 com autor,
   site, créditos e se mantêm as conquistas; os dados ficam em `hacks.rs` e
   `ui/text.rs`, não em `[[hack]]` do toml. Pasta padrão `mods\Patches`
   (`mods\Hacks` dos launchers antigos vale enquanto só ela existir; a etapa 7
   troca o nome no pacote e no README do BoF4). Disco japonês achado sozinho
   ou escolhido; aviso do Uncensored; leia-me com os passos; Jogar monta a
   cópia `mods\Disc\Breath of Fire IV (hacks).cue` com `bof4_hackdisc.exe`
   (barra, cancelar; o nome do arquivo é o da ferramenta) e a apaga quando
   nenhum patch fica ligado, com a da pasta `hacks` dos antigos. Os erros fixos
   da ferramenta saem traduzidos (`tool_reason`). START com uma janela aberta
   não faz nada, como no antigo. `[game] id` no `launcher.toml` (o do
   `game.toml`) dá a pasta e a conferência dos pacotes de textura. Conquistas mostra o
   aviso quando os patches mudam o disco. Texturas HD (`mods.rs`): liga,
   substituições, extrair, pasta padrão ou escolhida, conferida pelo
   `texture_pack_install.cpp` do framework (ligado ao exe com libwebp pelo
   `build.rs`, fixado em `third_party/deps.manifest`), gravadas no
   `mods/state.toml` que o jogo lê. Passo Mods no setup do BoF4. START do
   controle, F5 e Shift+Enter: Jogar no título, Próximo no setup.
   Selftests `texpack PASTA` e `hacks [build]` (cópia real feita e conferida:
   SLUS-01324, 2 faixas); `--state 30` a `35`.
   *Saves e backup feito (2026-12-02; opção B, escolha dela):* item no menu
   depois de Conquistas (`saves.rs`, `ui/saves.rs`). Janela: onde tudo fica,
   linhas Memory cards, Save states, Screenshots e Configurações com contagem
   e Abrir pasta; Copiar para (Só este PC, nuvens achadas, Outra pasta…) e O
   que copiar movem as pastas como o antigo (`move_dir`, atalho em
   Documentos, `[paths] cloud` e `screenshots`, `memcard_dir_save`), com
   Aplicar. Fazer cópia agora: saves (`.mcd`, `.options`, `.pst`, fora
   `backup_states`) em `Backups\AAAA-MM-DD HH.MM.SS`, inteira ou nada (`.part`).
   Restaurar cópia…: lista da mais nova para a mais velha, pergunta, e os saves
   de agora viram uma cópia antes. Ficam as 10 mais novas (`saves::KEEP`,
   decisão dela 2026-12-03); a restaurada nunca é apagada na mesma hora. Pasta do jogo sem pasta própria: só as
   linhas e o aviso. Passo Backup no setup (depois de Conquistas; Próximo
   aplica). `--cloud-home`; `--state 36` a `40`.
7. **Troca nos jogos:** BoF4 primeiro (tem tudo), depois WA2, depois FM2 (novo).
   O launcher C++ de cada jogo só sai do repositório dele quando os scripts de
   teste daquele jogo passarem com o novo. Manuais do jogador (en/pt, com e sem
   imagens) atualizados no mesmo commit da troca.
   *Feito (2026-12-02), em ramos `feature/launcher-gpui` de cada jogo, sem junção
   (ela decide):* framework com `psxrecomp_add_launcher` (`cmake/psx_launcher.cmake`:
   cargo MSVC, `VERSION`, ícone e VERSIONINFO pelo `[game] icon`, Rewind no F8 com
   `PSX_HAS_RBENGINE_SNAP`, `<destino>/launcher/THIRD_PARTY.txt` pelo
   `launcher/third_party_licenses.py`). BoF4 (`K:\src\bof4-launcher-gpui`): toml e
   adaptadores em `launcher/`, `bof4_hackdisc.exe` mantido (só com o que ele usa),
   manual en/pt (teclas, Arte do launcher, cópias dos saves, Mods), regras e guia;
   launcher C++ e PixelifySans fora. Testado no build do jogo (`K:\src\b4l`):
   selftests disc, controls e hacks build, fotos de título, Configurações,
   Controles, Manual, Mods, Saves e Arte em pt/en. WA2 (`K:\src\wa2-launcher-gpui`)
   e FM2 (`K:\src\fm2-launcher-gpui`): mesma troca; WA2 passa a montar o launcher
   pelo build raiz (`WA2_LAUNCHER`), FM2 ganha o primeiro (`FM2_LAUNCHER`, serial
   SLPM-87331, Mode com 2 valores no `fm2_options.c`). Os submódulos `psxrecomp`
   dos jogos só sobem depois do framework juntado; até lá o build usa
   `-DPSXRECOMP_ROOT=<worktree do framework>`. FM2 segue sem manual do jogador.
   Revisão (/analise) dos três feita e corrigida: framework 15f16fa0, WA2 65648a77, FM2 b866440.
8. **FM2 aceita os dois discos** (decisão dela, 2026-12-02: "Disco traduzido direto, ou
   japonês limpo + xdelta que o launcher aplica. Sem escolha de idioma."). *Feito, em ramos:*
   - `[disc.patch]` no `[[disc]]` (game_schema.rs `DiscPatch`, validado): outra versão por
     tamanho/MD5, patch por nome/MD5, imagem por nome/tamanho/MD5. Nada do FM2 no framework.
   - `vcdiff.rs`: decodificador VCDIFF próprio (RFC 3284 + app header e Adler-32 do xdelta3);
     recusa compressão secundária e tabela própria (o `FM2_ENG_EXT.xdelta` não usa: cabeçalho
     `d6c3c4 00 04`, janelas `VCD_SOURCE|ADLER32`, 52 janelas de 8 MB).
   - `discpatch.rs`: qual versão é o disco (tamanho; MD5 só da imagem, uma vez: `[disc] cue_ok`
     guarda tamanho, hora e caminho), patch certo, `mount` (confere o disco, aplica em
     `.bin.part`, confere a imagem, grava `.bin`/`.cue` em `<jogo>\disc\`). Status novos
     `NeedsPatch` e `OtherRelease`; Continuar só com a imagem certa; o kit recebe sempre ela.
   - Passo Disco (`ui/discpatch.rs`): disco lido fora da janela, linha Patch com Procurar e
     arrastar (arrastar vale também no campo do disco), janela "Montando o disco do jogo" com
     barra e Parar, erros no idioma; Configurações › Jogo leva ao passo Disco quando falta o
     patch. Desinstalar apaga a imagem. `--state 41`-`48`; `--selftest mount CUE PATCH`.
   - Disco salvo que ainda não foi lido (sem `cue_ok` que bata) fica `Unread` e é lido depois que
     a janela abre; o que a abertura faz (setup, rebuild, Play) espera essa leitura.
   - Testado: `cargo test` com os três protos; `--selftest mount` com o disco e o patch reais
     (imagem com o MD5 certo em 2 s); `--selftest disc`: japonês 5, traduzido 4, imagem alterada
     6; launcher do FM2 montado pelo `psxrecomp_add_launcher`; fotos `--state 41`-`48` em en/pt
     conferidas pelo `fotos-teste` (`K:\src\fm2-dois-discos\fotos-disco`).

---

## 7. O que fica de fora

- O menu dentro do jogo e o launcher interno do runtime (recomp-ui, ImGui): ficam
  como estão. O launcher novo segue abrindo o jogo com `--no-launcher`.
- Linux e macOS: o GPUI roda neles, mas registro, `shortcuts.vdf` e desinstalador
  são do Windows. Nada é feito para eles agora; o código de Windows fica em
  `platform.rs`, para não espalhar.
- Recursos novos: o porte faz o que os launchers fazem hoje, com a interface
  nova. Lobby de netplay, loja de mods e afins ficam para depois.
- Mudar o kit, o formato dos arquivos ou o processo de release.
- Arte e logos dos jogos no repositório: continuam locais ou vindos do
  SteamGridDB, escolhidos pelo jogador.

---

## 8. Riscos

- **GPUI no Windows é novo:** o backend existe (DirectX 11), mas é o menos usado.
  O protótipo existe para achar isso cedo.
- **Controle:** sem suporte nativo no GPUI; a ponte SDL3 → Actions tem de dar o
  mesmo foco e o mesmo caminho do teclado em todas as telas.
- **Update que troca o próprio exe:** o launcher em uso não pode se sobrescrever
  no Windows. Manter o truque de hoje (renomear e reabrir com `--updated`) e
  testar antes de soltar.
- **C do framework no MSVC:** se `psx_keybinds.c` não compilar no `cl`, compila
  como objeto MinGW e linka, ou o arquivo vira C11 portável no framework (a
  correção certa).
