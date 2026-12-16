# Starling Dragons (MVP)

Um mod nativo do Starling com uma espécie de dragão e um ovo para chocá-lo. É inspirado no estilo de
mods como o DragonFire, mas não copia código nem arquivos de nenhum deles: o modelo do dragão é
procedural (caixas coloridas desenhadas em código) e não usa textura própria.

## O que faz

- **Ovo de Dragão** (`starling_dragons:dragon_egg`): um bloco declarado em código, com a aparência do
  ovo do dragão vanilla. Está na aba de busca do inventário criativo e, com o pacote de conteúdo
  ligado, na aba própria "Dragões".
- **Eclosão em 20 segundos**: ao colocar o ovo, ele solta partículas, racha três vezes (aos 5, 10 e 15
  segundos, com o som de rachadura) e, aos 20 segundos, quebra e nasce um filhote. Tocar no ovo não o
  teleporta; um ovo colocado antes de fechar o mundo recomeça a contagem quando é tocado.
- **O dragão**: nasce domesticado. Cresce sozinho em 2 minutos, ou na hora se você der carne ou peixe
  (cru ou cozido). Adulto, ganha uma sela (arreio) e pode ser montado com um toque.
- **Voo**: o joystick move, a direção da câmera aponta o voo, **Pular** sobe e **Agachar** desce
  enquanto ele está no ar (no chão, Agachar desmonta como de costume).
- **Bola de fogo**: tecla **R** por padrão, montado. Troque em **Opções > Mods > Starling Dragons**.
  No celular, crie um botão personalizado no editor de controles (GoyControl) que envia a tecla escolhida.
- **Hitbox**: o dragão é um happy ghast por baixo (voo, montaria e salvamento vêm do jogo). O modelo
  preenche a caixa dele, 4 x 4 x 4 blocos no adulto e cerca de 1 bloco no filhote, então a colisão com
  o terreno é a do jogo. Asas e ponta da cauda passam da caixa, só no visual.

## Arquivos

```
starling_dragons/
  horizon-native.json            manifesto do .hnmod
  mixins/starling_dragons/
    horizon-mixin.toml           as 12 injeções (todas em pontos de gancho nomeados), o módulo e o crate
    glue.rs                      o lado do jogo: servidor (ovo, eclosão, sela, fogo) e cliente (modelo, tecla, voo)
    *.rs                         um helper por gancho, cada um chama glue.rs
    engine/Cargo.toml            o crate do mod, sem dependências
    engine/src/lib.rs            lógica sem o jogo: contagem do ovo, matemática de voo, modelo, mensagem de fogo
  content/                       pacote de conteúdo (.hmod): aba do criativo e nomes em pt_BR e en_US
```

## Empacotar

O `.hnmod` é um zip com `horizon-native.json` e `mixins/starling_dragons/`; o `.hmod` é um zip do
conteúdo de `content/`:

```sh
cd native-mods/starling_dragons
zip -r starling_dragons.hnmod horizon-native.json mixins
(cd content && zip -r ../starling_dragons.hmod horizon-mod.toml assets data)
```

Abra os dois arquivos com o Starling e toque em **Compilar** na página de Mods.

## Testes

`cargo test` em `engine/` roda os testes da lógica (contagem do ovo, direção do voo, limites da
hitbox, mensagem de fogo). Para checar o jogo com o mod aplicado, siga os passos de
`packaging/android/native_build.sh` até `horizon-mixins apply` e rode `cargo check -p horizon-client`
na pasta gerada.

## Limites do MVP

- O dragão usa o happy ghast do jogo: o voo montado é o dele, com um empurrão extra para frente.
- Ovos em contagem não são salvos: ao reabrir o mundo, toque no ovo para recomeçar.
- O nome "Dragão" marca o mob como dragão; renomear com etiqueta faz ele voltar a ser um happy ghast.
- Ainda não testado num aparelho: falta compilar pelo serviço do Starling e jogar.
