# Boitatá

Estação de solo para o que sobe: foguetes de modelismo e de sondagem, sondas em balão, satélites e sondas
para a Lua, Marte e Vênus. Faz a contagem, mostra a telemetria, prevê o voo e o pouso, ajuda a achar o veículo no
mato, acompanha naves em órbita e planeja as manobras delas. Vem com o programa do computador de bordo e com um veículo simulado para treinar sem hardware.

O nome é o da cobra de fogo das lendas brasileiras. O projeto deriva da estação do drone
[Aracuã-7](https://github.com/DrakRosmann/aracua-7).

![Contagem em T−10 s, com todos os critérios em GO](docs/img/lancar.jpg)

> **Antes de usar com foguete de verdade, leia [Limites e segurança](#limites-e-segurança).** Este programa
> nunca voou. Tudo aqui foi testado só com o veículo simulado.

## Experimentar

Com Rust e Node.js 22:

```bash
./iniciar-teste.sh                                     # Linux e macOS
./iniciar-teste.sh --scenario lua                      # missão à Lua, do lançamento à órbita
./iniciar-teste.sh --preset balao --time-scale 10      # balão, dez vezes mais rápido
iniciar-teste.bat                                      # Windows
```

No Linux a ponte precisa da `libudev` (`libudev-dev` no Debian e Ubuntu, `systemd-devel` no Fedora). O app
desktop junta tudo numa janela: veja [`desktop/`](desktop/).

## O que faz

**Treinar.** Vinte e seis cenários prontos: do primeiro foguete com motor C ao dia de vento forte, com o paraquedas que
não abre, o rádio que some ou uma falha surpresa; balões; e missões espaciais inteiras, da contagem à órbita baixa, à
geoestacionária, à Lua, a Marte ou a Vênus, e uma missão tripulada completa, que acopla numa estação e volta para
o mar. O lançador sobe da rampa, solta a nave em órbita, e um piloto
automático faz as queimas, confere a rota e corrige. Dá para pausar, acelerar até um dia por segundo, pular para o próximo
acontecimento, provocar falhas no meio do voo ou desligar o piloto automático e voar com o seu plano.

![Subida rumo à Lua, com a curva prevista e onde caem o primeiro estágio e a coifa](docs/img/subida.jpg)

![Sonda chegando à órbita da Lua](docs/img/lua.jpg)

**Lançar.** Contagem regressiva com esperas programadas, lista de verificação e votação GO ou NO-GO. A
estação confere sozinha telemetria, sensores, bateria, GPS, vento, rajada, continuidade, inclinação e
se 95% dos pousos previstos cabem na área de segurança, com e sem paraquedas. Um critério que falha segura a contagem.

Depois da decolagem a mesma tela acompanha a subida: propelente e motores de cada estágio, empuxo, massa, atitude,
altura, velocidade, aceleração, Mach, pressão dinâmica e a sequência do voo, sempre ao lado do previsto. Num lançador,
também a órbita que ele teria se desligasse agora. Motor sólido não mede o próprio propelente: num foguete, propelente
e empuxo saem da curva do motor, e a tela avisa que são estimados.

![Lançador na subida, com um motor a menos](docs/img/subida-painel.jpg)

**Voo.** Mapa com o rastro, altura medida sobre a prevista, sequência de eventos e anúncio por voz. Na subida, um ✕
mostra onde o foguete cai se nada abrir; na descida, o pouso é recalculado. Depois, a tela guia a pessoa até o veículo, com direção e distância, e o mapa
funciona sem internet se for baixado antes.

![Descida no paraquedas piloto, com o pouso previsto](docs/img/voo.jpg)

**Planejar.** Até quatro estágios, curvas de motor em `.eng` (as do ThrustCurve.org), paraquedas, vento por camadas
digitado ou previsto, e 150 voos sorteados para mostrar onde o foguete pousa e onde cai sem paraquedas, com a
velocidade e a energia do impacto. Há motores genéricos das classes A a O e modelos prontos, do primeiro
foguete com motor C à sonda em órbita de Marte. Para uma nave, escolha o lançador: a tela mostra a hora de lançar, a
curva da subida, a folga de propelente e onde caem as partes.

![Pouso previsto, em laranja, e queda sem paraquedas, em vermelho](docs/img/planejar.jpg)

**Órbita.** Próximas passagens, azimute e elevação, Doppler e frequência a sintonizar, rotor de antena pelo Hamlib
e os modos da nave. Os elementos vêm do CelesTrak, de um TLE colado ou do GPS de bordo.

A vista 3D mostra a Terra com dia e noite, a Lua, Marte, Vênus, o Sol e a trajetória da nave; um globo e um mapa
plano mostram o rastro no chão.

**Manobras.** Clique na trajetória para criar uma queima e puxe as setas para mudar o Δv, como no Kerbal Space
Program; a trajetória se refaz enquanto você puxa. Há manobras prontas (circularizar, mudar a altura ou a
inclinação, Hohmann, ir à geoestacionária), a ida à Lua a partir da órbita em que a nave está e as janelas de
lançamento para Marte e Vênus. O painel diz quanto propelente cada queima gasta, quanto dura, se os estágios dão
conta e se a estação vai estar vendo a nave na hora.

![Ida à Lua: a queima de saída, com as setas de manobra](docs/img/manobras.jpg)

![Janelas de lançamento e a viagem até Marte](docs/img/marte.jpg)

![Passagem de um CubeSat sobre a estação](docs/img/orbita.jpg)

**Pilotar.** Controle fino de uma nave, inspirado na tela da Crew Dragon: a vista do nariz em 3D, um anel com o erro e
a velocidade de rolagem, arfagem e guinada, uma bola de horizonte e dois manches, um para empurrar e outro para girar,
na tela ou no teclado. A nave também aponta sozinha para onde vai, para o Sol, para o chão ou para o porto. O cenário
*Acoplar na estação* começa a 180 m do porto, com a nave torta; o painel diz quando os limites de contato estão
cumpridos, e o piloto automático faz o resto se você pedir. Em *Acoplar com falha surpresa* um propulsor emperra, o sensor de
aproximação mente ou a câmera apaga, e cabe a você descobrir qual e contornar. No fim sai uma nota, com precisão, tempo
e propelente gasto.

Um controle de videogame ligado ao computador também serve: o analógico esquerdo e os gatilhos empurram, o direito gira, A
para, B segura o giro e Y mira o porto.

![Chegando ao porto da estação, vista do nariz](docs/img/pilotar.jpg)

Na *Volta da estação* a nave solta as travas, freia e atravessa a atmosfera. A tela mostra o calor no escudo, a força G e onde
ela vai cair, e você inclina a sustentação para corrigir. Os paraquedas abrem sozinhos, na altura certa, ou à mão.

![Cápsula na reentrada, com o escudo quente](docs/img/reentrada.jpg)

No *Pouso na Lua* a nave começa a 15 km do chão. Cada toque muda a velocidade que você quer, e o computador inclina a nave e
regula o motor. O painel mostra altura, velocidade, distância até o alvo e quanto tempo o propelente ainda segura a nave no
ar. O chão tem crateras, e o trem de pouso aguenta pouco.

![Descendo na Lua com motor](docs/img/pouso-lua.jpg)

**Analisar.** Gráficos, exportação em CSV e KML, diário de voos. Tudo o que passa pelo rádio é gravado e pode
ser reproduzido. O computador de bordo também grava o voo inteiro na memória dele: depois do pouso, a estação baixa
essa gravação pelo rádio, útil quando o sinal sumiu no meio.

A interface está em português e inglês, com tema claro e escuro.

## Ligar num veículo

```bash
cargo run --release -p boitata-bridge --bin boitata-bridge -- --link serial:/dev/ttyUSB0:57600
```

Também aceita `udpin:`, `udpout:` e `tcpout:`. Há três caminhos para o lado de bordo:

* o firmware de [`onboard/firmware`](onboard/firmware/), na placa Aracuã-7;
* o seu computador de bordo, falando o [protocolo](docs/protocolo.md);
* só um rastreador GPS que mande NMEA pelo rádio: dá mapa, altura e recuperação, sem comandos.

Em **Configurar → Estação**, defina a frase secreta, a mesma do veículo. Sem ela vale a chave de
fábrica, que é pública.

## Limites e segurança

* **Não há guiagem.** O programa não dirige foguete nenhum, e não vai passar a dirigir. Ele mede, prevê, abre
  paraquedas e comanda a ignição. O plano de manobras é só um plano: nada dele é enviado a uma nave de verdade. O
  piloto automático e a subida guiada existem só dentro do simulador.
* **Pilotar só funciona no simulador, por enquanto.** Os comandos são do protocolo e vão assinados, mas o firmware
  daqui não tem controle de atitude e os recusa. Uma nave de verdade precisa do controle dela, que os receba e mande
  o pacote de atitude. Acoplagem, reentrada e pouso na Lua são para treinar: a física é
  simplificada, e a estação, a cápsula e o chão são inventados.
* **O plano de manobras não serve para navegar uma nave de verdade.** As queimas contam como instantâneas, não
  há arrasto nem pressão da luz, e as posições da Lua e dos planetas erram até uns minutos de arco. Serve para
  escolher datas, motores e propelente, e para aprender.
* **O firmware compila, mas nunca rodou numa placa.** Teste em bancada, sem motor e sem carga de
  ejeção, antes de qualquer voo. Voe com um altímetro comercial independente abrindo os paraquedas.
* **Se o computador de bordo reiniciar em voo**, ele retoma de onde estava, depois de conferir pelo barômetro que
  está mesmo subindo ou descendo, o que leva cerca de um segundo. Sem barômetro e sem energia, não retoma. Foi testado só em simulação.
* **A queda sem paraquedas é uma estimativa**: supõe o foguete inteiro, de nariz para baixo. Se ele quebrar, as
  partes caem em outro lugar.
* **A caixa de ignição existe só como lógica e simulação.** Não há firmware nem esquema elétrico para
  ela. Sem uma caixa, escolha **À mão** em Configurar → Contagem: a estação só conta, e o disparo é do
  sistema de lançamento do seu clube.
* **A previsão é um modelo de ponto.** Não calcula centro de pressão, estabilidade nem resistência da
  estrutura. Use o OpenRocket ou outro programa do tipo para projetar.
* **Os motores e os lançadores que vêm com o programa são inventados**, com valores típicos de cada classe. Importe a curva do motor
  que você vai usar.
* **A telemetria não é cifrada nem autenticada.** Só os comandos são assinados.
* **A lei é sua responsabilidade.** Lançar foguetes e balões exige autorização do espaço aéreo (no
  Brasil, do DECEA) e, conforme o motor e a frequência de rádio, outras licenças. A lista de verificação lembra
  disso, mas não confere nada.

## Desenvolver

```bash
cargo test                       # núcleo de bordo, ponte e voos completos
cargo build --bins && node tests/simulador.mjs     # ponta a ponta; ONLY=texto filtra
cd gcs-web && npm ci && npm test && npm run dev    # interface
```

Como as partes se encaixam: [docs/arquitetura.md](docs/arquitetura.md).

## Licença

[MIT](LICENSE). As imagens de satélite nas telas são © Esri, Maxar e Earthstar Geographics. O contorno dos continentes
vem do Natural Earth, em domínio público.
