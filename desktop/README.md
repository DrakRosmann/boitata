# App desktop

A interface, a ponte (`boitata-bridge`) e o veículo simulado (`boitata-vehicle`) numa janela só, com
[Tauri 2](https://tauri.app).

* A tela **Conectar** escolhe entre simulador, rádio serial, UDP, TCP e reprodução de um voo gravado.
* A ponte escuta só em `127.0.0.1` e exige um token sorteado a cada execução. Token e frase secreta vão por
  variável de ambiente, fora da lista de processos.
* O simulador trabalha numa cópia da configuração e tem diário próprio: treinar não mexe nos dados dos voos de
  verdade.
* Se o app fechar de qualquer jeito, a ponte e o simulador saem sozinhos.
* Os dados ficam em `~/.local/share/io.github.drakrosmann.boitata/` no Linux e em
  `%APPDATA%\io.github.drakrosmann.boitata\` no Windows; as gravações, na subpasta `logs`.
* `BOITATA_WS_PORT` (8775) e `BOITATA_SIM_PORT` (14650) mudam as portas.

## Compilar

Pede Rust, Node.js 22 e as [dependências do Tauri](https://tauri.app/start/prerequisites/).

```bash
(cd ../gcs-web && npm ci)
npm ci
npm run dev      # janela de desenvolvimento
npm run build    # instaladores em src-tauri/target/release/bundle/
```

O ícone vem de `icone.svg`, exportado em 1024 px para `icone.png`; `npx tauri icon icone.png` gera os tamanhos.
No Linux, para usar a porta serial, seu usuário precisa estar no grupo `dialout`.
