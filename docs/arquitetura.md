# Arquitetura

```
 navegador ou app ──WebSocket 8775──▶ boitata-bridge ──rádio serial, UDP ou TCP──▶ veículo
                                          │      └────────────────────────────────▶ caixa de ignição
                                          └──TCP──▶ rotctld (rotor de antena)
```

| Pasta | O que é |
|---|---|
| `onboard/core` | protocolo, assinatura, estimador, lógica de voo, lógica da caixa e contas dos sensores. Rust `no_std` |
| `onboard/firmware` | o núcleo na placa Aracuã-7 (STM32H743) |
| `bridge` | ponte: rádio, contagem, planejador, órbita, gravação, diário. Também o veículo simulado |
| `gcs-web` | interface (React, MapLibre, three.js) e o planejador de manobras |
| `desktop` | app Tauri com tudo junto |
| `tests` | cenários de ponta a ponta com a ponte e o veículo simulado de verdade |

## Um núcleo, três lugares

`onboard/core` roda no computador de bordo, no veículo simulado e na ponte. O que o simulador testa é a
mesma lógica que voa, e os dois lados do rádio usam a mesma definição das mensagens.

A cada 10 ms, `FlightComputer::step` recebe as medidas e devolve as saídas (paraquedas, apito). Ele não conhece
pino nem relógio: o tempo entra junto com as medidas.

**Estimador.** Filtro de altitude e velocidade com barômetro e acelerômetro, mais a atitude pelo giroscópio. No
chão ele acompanha a pressão para não confundir a mudança do tempo com subida. Perto do som o barômetro erra por
causa da onda de choque: acima de `MACH_LOCK` vale só a inércia, e o apogeu não é declarado.

**Fases.** Decolagem por aceleração mantida ou por altura com velocidade, e só com o veículo armado. Apogeu
quando a velocidade passa a ser de descida ou quando já caiu 5 m do máximo. `APOGEE_TMR` é a reserva por tempo.

**Reinício em voo.** A cada passo o núcleo entrega uma foto de 64 bytes do que os sensores não contam: fase, estágio,
o que já foi comandado, pressão da rampa, relógio. A placa a guarda na RAM de backup. Ao ligar, a foto pode ser de
ontem, então ela só vale se o barômetro mostrar movimento vertical acima de 3 m/s. Sem movimento por 3 s, o
veículo liga como novo, desarmado. Um paraquedas já comandado recebe o pulso de novo, até três reinícios seguidos:
depois disso, o próprio pulso pode ser a causa.

**Gravação de bordo.** Os mesmos quadros do rádio, mais densos na subida (50 por segundo), em blocos de 512 bytes com
soma, do momento da decolagem (mais uns segundos de antes) até o pouso. Nada é apagado sozinho: com menos de 128 KB
livres, a gravação deixa de contar como pronta e o critério segura a contagem. A ponte baixa os blocos depois do
pouso, pede de novo os que faltam e gera um `.bvoo` igual ao do rádio.

## Contagem

A contagem mora na ponte: fechar a janela não a perde. Sem nenhuma interface ligada ela segura. Cada
critério começa a valer num instante (por exemplo, a votação a partir de T−1 min) e, dali em diante, se
falhar por um momento, segura a contagem. Uma espera nos últimos 10 s desarma a caixa e recomeça de T−30 s.
Se o foguete não decola depois da ignição, a tela pede 60 s antes de alguém se aproximar.

A ponte manda armar e acender, mas quem permite é a caixa (veja [protocolo.md](protocolo.md)).

## Painel da subida

A ponte calcula em `propulsion.rs` o que a tela mostra de motores e propelente. O lançador manda empuxo, propelente,
massa e motores acesos no pacote de trajetória. Um foguete de motor sólido não mede nada disso: vale a curva do motor do
perfil, contada desde a ignição que a telemetria anunciou, e o fim da queima anunciado manda mais que a curva. Nos dois
casos a resposta diz se o número foi medido (`measured`).

A pressão dinâmica usa o ar padrão na altitude medida e não conta o vento. O apogeu "se parar agora" integra a subida
livre com arrasto; a órbita do lançador sai da posição e da velocidade do momento.

## Previsão

O planejador integra o voo em três graus de liberdade, com atmosfera padrão, arrasto que varia com o
Mach, curva de empuxo do motor e vento por camadas. A dispersão repete o voo variando vento, empuxo, arrasto e
inclinação da rampa. Em voo, o pouso é recalculado com a descida medida e o vento que o próprio veículo
mediu na subida.

Cada voo sorteado também é repetido sem paraquedas. Em voo, até o piloto abrir, a ponte integra a queda a partir da
posição e da velocidade medidas, e continua mostrando o ponto se o paraquedas foi comandado mas a descida está
rápida demais.

É um modelo de ponto: não calcula centro de pressão, margem estática nem esforços na estrutura.

A órbita usa SGP4, com elementos do CelesTrak, colados à mão ou calculados pelo GPS de bordo. Sem nenhum deles,
vale a órbita de partida escrita no perfil. Quem manda a trajetória (posição e velocidade) é acompanhado por ela, com a
mesma conta numérica das manobras, o que vale também longe da Terra.

## Manobras

As contas ficam na interface (`gcs-web/src/lib/astro.ts`), para a trajetória acompanhar o arrasto do mouse. A nave é
integrada passo a passo (Dormand-Prince 5(4)) num referencial equatorial centrado na Terra, com a gravidade da
Terra e do achatamento dela, da Lua, do Sol, de Marte e de Vênus. Assim não há emenda entre esferas de influência:
"em volta de quem a nave está" só decide os eixos da queima e os números mostrados.

* **Posições:** série curta de Montenbruck e Gill para a Lua, elementos médios do JPL para os planetas. Os testes
  conferem com o exemplo do Meeus e com distâncias conhecidas.
* **Lua:** procura com arcos de Lambert a hora em que o plano da órbita passa por onde a Lua vai estar.
* **Marte e Vênus:** uma grade de datas de saída e duração, com Lambert em volta do Sol. A saída da Terra é a hipérbole
  na direção certa a partir de uma órbita de estacionamento.
* **Pontaria:** a solução de duas massas erra por milhares de km. A queima é corrigida mirando ao lado do destino, sem a
  gravidade dele, onde a conta é quase linear; o desvio que falta vem da trajetória completa.

O plano (ponto de partida e queimas) é guardado no perfil, na ponte, que confere os limites. Ele não é enviado a nave nenhuma de verdade; o simulador o recebe e voa.

A vista 3D (`space-view.ts`) desenha a trajetória em relação ao astro em foco e só redesenha quando algo muda. A Terra
usa as imagens do mapa, reprojetadas; sem rede, o contorno dos continentes. A Lua e os planetas são desenhos: a cor é
a deles, o relevo não.

## Simulador

`boitata-vehicle` roda o computador de bordo de verdade dentro de um mundo simulado. Um cenário (`scenario.rs`) junta
lugar, veículo, vento e falhas; a ponte aplica tudo isso só na memória e volta à sua configuração quando o simulador sai.

**Subida.** `ascent.rs` voa o lançador em três dimensões, da rampa à órbita de partida: empuxo que muda com a pressão
do ar, arrasto, estágios, coifa e o giro da Terra. O primeiro estágio sobe, inclina um pouco e segue o vento; o segundo
é guiado para chegar ao perigeu na velocidade certa. A inclinação inicial é procurada até sobrar mais propelente. O
lançador não desliga e religa no caminho, então a nave é solta no perigeu, perto de onde o segundo estágio apaga.

**Hora de lançar.** Cada missão tem a sua: quando o plano da órbita, a partir daquela rampa, passa por onde a Lua vai
estar, ou aponta para a saída rumo a Marte ou Vênus. O relógio do treino espera dez minutos antes dessa hora e pula para ela
quando o motor acende.

**Piloto automático.** `mission.rs` faz o que a equipe faria: calcula a próxima queima com o estado de agora, queima com o
motor de verdade (empuxo finito, estágio que seca e cai), confere a rota e corrige. Por isso uma queima que para no meio é
refeita, se ainda houver propelente. Ele existe só no simulador. Mexer nas queimas pela interface o desliga.

**Tempo.** Na viagem o relógio corre até dez dias por segundo e freia perto de cada acontecimento. A ponte usa o relógio do
simulador para tudo o que é hora da missão; a contagem e os prazos de rádio seguem o relógio da parede.

## Pilotar

Os comandos de pilotagem seguem o caminho de todos os outros: a ponte assina, o computador de bordo confere o modo e
os argumentos e só então os entrega ao controle de atitude, por `Outputs::guide`. No simulador esse controle é o
[`adcs.rs`](../bridge/src/adcs.rs): guarda a atitude e o alvo, gira com aceleração e velocidade limitadas e diz que
jatos estão acesos. [`dock.rs`](../bridge/src/dock.rs) tem a estação, a posição relativa ao porto, os limites de
contato e a guiagem do piloto automático. A menos de 350 m do porto, o tempo não passa de 20×.

**Encontro em órbita.** A nave sai do lançador numa órbita mais baixa que a da estação, no plano dela. O piloto
automático, em `mission.rs`, espera o ângulo certo, sobe com duas queimas calculadas pelo problema de Lambert e corrige a
rota quantas vezes precisar, até parar perto do porto.

**Volta.** [`entry.rs`](../bridge/src/entry.rs) escolhe a próxima passagem por uma das áreas de pouso, de dia se der, e calcula
quanto frear. Na atmosfera a cápsula voa com o escudo na frente e o centro de massa fora do eixo, o que dá um pouco de
sustentação: girar em torno do nariz muda o lado para onde ela puxa, e é assim que se corrige o lugar da queda. Sempre
que a conta diz que vai passar do ponto, o piloto automático inclina mais. O computador de bordo, e não o simulador,
reconhece a atmosfera e abre os paraquedas pela altura. Com muito calor em volta o rádio some, se não houver satélites de
comunicação no meio.

**Pouso com motor.** Em [`lander.rs`](../bridge/src/lander.rs) o piloto, ou a pessoa, pede uma velocidade, e o computador inclina
a nave e regula o motor para chegar nela. O chão sai do arquivo `gcs-web/src/assets/moon-site.json`, lido pelos dois
lados: a cratera que aparece na tela é a mesma em que a nave pode pousar torta.

**Falhas e nota.** Um propulsor emperrado continua empurrando até o grupo dele ser fechado; o sensor torto erra mais quanto
mais perto do porto; a câmera só apaga a imagem. A nota, em [`score.rs`](../bridge/src/score.rs), vem de uma tabela: valor
que ganha tudo, valor que não ganha nada e quanto vale cada item.

Na interface, `lib/attitude.ts` faz as contas de atitude, `lib/pilot.ts` suaviza o que chega a 5 Hz e
`lib/pilot-view.ts` desenha a vista do nariz em three.js. Sem WebGL os instrumentos continuam funcionando.
Na reentrada e no pouso a câmera vai para fora da nave (`lib/chase.ts`). `lib/gamepad.ts` lê o controle de videogame:
como o rádio aceita um comando por vez, o que se empurra entre um pedido e outro é somado.

## Segurança da ponte

Escuta só em `127.0.0.1`. Aberta na rede (`--ws 0.0.0.0:8775`), exige token; sem `--token`, gera um e mostra no
log. A frase secreta fica em `estacao.json` e não é mandada à interface.

Saem da máquina só três pedidos: imagens do mapa (Esri), vento previsto (Open-Meteo, com a posição
arredondada a três casas) e elementos orbitais (CelesTrak). Os dois últimos só quando alguém clica.
