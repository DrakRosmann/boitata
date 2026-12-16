@echo off
rem Boitata: sobe a ponte, o veiculo simulado e a interface no Windows.
rem Requer Rust (rustup) e Node.js 20.19+ ou 22.12+ no PATH.
cd /d "%~dp0"

where cargo >nul 2>nul || (echo [erro] cargo nao encontrado. Instale o Rust em https://rustup.rs & pause & exit /b 1)
where npm >nul 2>nul || (echo [erro] npm nao encontrado. Instale o Node.js LTS em https://nodejs.org & pause & exit /b 1)

echo == Compilando a ponte e o veiculo simulado (a primeira vez demora alguns minutos)
cargo build --release -p boitata-bridge --bins || (pause & exit /b 1)

echo == Instalando dependencias da interface
pushd gcs-web
if not exist node_modules call npm install || (popd & pause & exit /b 1)
popd

start "Boitata - ponte" cmd /k "target\release\boitata-bridge.exe"
timeout /t 2 /nobreak >nul
start "Boitata - veiculo simulado" cmd /k "target\release\boitata-vehicle.exe %*"
start "Boitata - interface" cmd /k "cd gcs-web && npm run dev"
timeout /t 6 /nobreak >nul
start "" http://localhost:5173
echo Pronto. Feche as tres janelas para encerrar.
