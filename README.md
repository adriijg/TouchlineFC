# Touchline FC

**Touchline FC** es una aplicación de escritorio portátil (Tauri v2 + Rust + React + SQLite) diseñada para transformar el **Modo Carrera de EA FC 25** en un simulador de fútbol más denso, realista y personalizable.

> **Estado del proyecto:** `v0.10.0` — Aplicación de escritorio **Tauri v2 + Rust + React + SQLite + Bridge Lua** con HUB estilo Football Manager, lector en segundo plano de RAM (`fc25_mem.rs`) y del save `ManagerCareer*` (`fc25_save.rs`), simulación determinista de ligas extranjeras, ruedas de prensa, charlas, ojeo, enfermería realista y **Editor/Compilador nativo de Equipaciones** (`.zip` de FIFA Kit Creator → `.fifamod` con icono Touchline FC + minikits Legacy `.dds` + `teamkits`/`player.lua`).

---

## Características previstas
- **Dificultad dinámica real:** ajuste pre-partido en caliente de parámetros de gameplay (`GameplayAttribulator`), fatiga y atributos según rival, localía y contexto.
- **Economía y Fair Play Financiero:** contabilidad real en SQLite sincronizada con el presupuesto del club dentro del juego.
- **Desarrollo y declive controlados:** progresión realista vinculada a minutos jugados, rendimiento y edad.
- **Historial ilimitado y ligas vivas:** archivo histórico permanente temporada tras temporada y simulación en paralelo (Rust + `rayon`) de las ligas que el juego no detalla.
- **100 % portátil:** `1 partida = 1 archivo .db` SQLite local, sin servidores ni bases de datos externas.

---

## Requisitos
- **EA FC 25** (PC)
- **EA FC 25 Live Editor** (v25.4.1 o compatible)
- Para desarrollo: Node.js, Rust (`cargo`), y dependencias de **Tauri v2** en Windows.

---

## Instalación rápida de scripts Lua (Fase actual)
1. Configura la variable de entorno `FC25_LE_SCRIPTS_DIR` apuntando a la carpeta `lua\scripts` de tu instalación de Live Editor, o pásala por parámetro:
   ```powershell
   .\tools\deploy-lua.ps1 -LeScriptsDir "C:\ruta\a\FC 25 Live Editor\lua\scripts"
   ```
2. Esto copiará los scripts `touchline_*.lua` y preparará el directorio de intercambio en:
   `%USERPROFILE%\Documents\TouchlineFC\bridge\`
3. Para exportar los CSV base desde la memoria del juego (sin herramientas externas), ejecuta `touchline_export_seed.lua` desde **Live Editor → Features → Lua Engine** en el menú principal. Los CSV se guardarán en `%USERPROFILE%\Documents\TouchlineFC\data-seed\`.

---

## Ejecución en desarrollo
```powershell
npm install
npm run tauri dev
```
Para compilar únicamente el frontend:
```powershell
npm run build
```

## Estructura del repositorio
```text
TouchlineFC/
├── .github/                  # Plantillas de bugs, features y PRs
├── bridge-lua/               # Scripts Lua para EA FC 25 Live Editor y esquemas JSON
│   ├── probes/
│   └── schemas/
├── data-seed/                # Directorio para CSVs locales (ignorado en git)
├── docs/
│   ├── ARQUITECTURA.md       # Diseño técnico y hoja de ruta
│   └── IDEAS_Y_ROADMAP.md    # Ideas futuras y funcionalidades pendientes
├── src/                      # Frontend React + TypeScript (HUB, filtros, modales)
├── src-tauri/                # Backend Rust (Tauri v2, SQLite WAL, Bridge IPC, motor de fichajes)
├── tools/                    # Utilidades PowerShell de despliegue y diagnóstico
├── CHANGELOG.md
└── README.md
```

---

## Flujo de ramas y versiones
Este repositorio sigue un modelo de ramas estructurado:
- `main`: versiones estables y releases etiquetadas (`v0.x.y`).
- `develop`: integración continua de funcionalidades probadas antes de pasar a `main`.
- `feature/<nombre>`: desarrollo de cada módulo o fase (ej. `feature/fase1-tauri-sqlite`).
- `fix/<nombre>`: corrección de errores concretos documentados en Issues y `CHANGELOG.md`.

Consulta [CHANGELOG.md](CHANGELOG.md) para el historial de cambios y errores corregidos.
