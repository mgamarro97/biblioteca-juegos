# Media Tracker — guía para sesiones de Claude

App de escritorio para Windows (Tauri 2) que sigue juegos, series y películas: horas, estados, etiquetas,
deseados con precios, dónde ver, tráileres, duración, chat de recomendaciones y asistente para editar con
lenguaje natural. Repositorio `mgamarro97/biblioteca-juegos` (el identificador Tauri sigue siendo
`com.mgamarro.bibliotecajuegos`: **no cambiarlo**, la carpeta de datos del usuario depende de él).

## Idioma y estilo

- Todo en **español**: interfaz, mensajes de error, comentarios, commits, PR y documentación.
- Textos de la interfaz cercanos y sin jerga ("Sin datos todavía. Pulsa Actualizar todo.").
- Comentarios breves que explican el porqué, no el qué.

## Comandos

```bash
npm ci                                   # dependencias del frontend
npx tsc --noEmit -p .                    # tipos del frontend
node --test scripts/*.test.mjs           # pruebas de los scripts de la CI
cd src-tauri && cargo test               # pruebas (unas 90; 5 ignoradas necesitan red)
cd src-tauri && cargo clippy --all-targets   # debe quedar sin avisos
cd src-tauri && cargo fmt                # formato
npm run build:preview                    # vista previa web en dist-preview/ (sin Tauri, datos simulados)
npm run tauri build                      # instalador (solo en Windows; lo hace la CI)
```

La vista previa (`src/preview.ts`) simula todos los comandos de Tauri en el navegador. Al añadir un comando o
un campo nuevo, **añade también su simulación** ahí, o la vista previa fallará.

## Arquitectura

```
src/                       React 19 + TypeScript + Vite
  api.ts                   tipos compartidos, llamadas `invoke` y utilidades (formatHours, sourceLabel…)
  preview.ts               simulación de los comandos para la vista previa web
  App.tsx                  pestañas de categoría (Ctrl+1/2/3), pestañas de vista, ajustes
  components/
    Library.tsx            biblioteca, filtro «Pendientes» (antes Backlog), filtros, orden, secciones por año
    Overview.tsx           pestaña Overview: todos los años y los títulos del elegido (reparto por años en src/years.ts; «Próximamente» en src/upcoming.ts)
    SeasonYears.tsx        línea de tiempo de la ficha: temporadas vistas cada año
    Endless.tsx            ∞ de los juegos «Sin final» (marca aparte del estado, tabla endless; antes «Pozo de horas»)
    TitleYears.tsx         lo mismo en juegos y películas: años en que se terminó (tabla title_years; completed_year = el más reciente)
    GameDetail.tsx         ficha por secciones (progreso, duración, dónde ver, tráiler, sobre)
    Wishlist.tsx           deseados con precios de gg.deals
    SettingsView.tsx       Ajustes: Integraciones / Inteligencia artificial / La app, índice lateral
    SeasonSources.tsx      Ajustes → Temporadas de las series: elegir IMDb o TMDB en las que no coinciden
    MetaCandidates.tsx     fichas parecidas para elegir (en Ajustes y en cada ficha)
    Copilot.tsx            ventana flotante, una sola para toda la app (fuera de las vistas): plan → «¿Te refieres a…?» → aplicar, o respuesta
    CopilotButton.tsx      el Copilot minimizado: botón redondo que avisa de lo que termina
    CopilotAction.tsx, CopilotParts.tsx   tarjeta de cada cambio; iconos, aro y portada pequeña
    CopilotRecs.tsx, ChatPast.tsx   tarjetas de recomendaciones y lista de «Anteriores»
  copilot.ts               turnos del Copilot: qué se aplica, qué se confirma, sugerencias y lectura de lo guardado
  review.ts                «Revisar todo»: estado y progreso, fuera de los componentes (sigue al cerrar Ajustes)
  hooks/useConversation.ts conversación del Copilot, guardada en la base (chats/chat_messages, un «turn» JSON por vuelta)
  chatPlace.ts, hooks/useChatPlace.ts  sitio y tamaño del chat (ventana o tira): se arrastra, se recuerda y se aparta de la ficha
  hooks/useIncremental.ts  pinta listas largas por tandas
  hooks/useRemembered.ts   filtros/orden/scroll recordados por categoría y vista

src-tauri/src/             Rust (Tauri 2, rusqlite, reqwest + rustls, tokio)
  lib.rs                   todos los `#[tauri::command]`, claves de ajustes (KEY_*), refresh() = «Actualizar todo»
  db.rs                    SQLite: esquema, migraciones, GameView/WishView, triggers de «última modificación»
  main_window.rs           esconder, descargar a los 5 minutos y volver a crear la ventana principal (src/unload.ts dice si hay algo a medias)
  kinds.rs                 tipos (juego/serie/pelicula) y plataformas locales (manual*, propio_*)
  meta_match.rs            empareja títulos con su ficha y repasa todas (fichas, dudosas y notas) con pocas peticiones
  sources.rs               junta un juego presente en varias tiendas (horas sumadas) al listar
  import_excel.rs, xlsx.rs importación del Excel por años y reconcile() (enlaza locales con tiendas)
  game_import.rs           juegos de golpe desde el Excel, a partir de year_log (qué cambia: src/excelGames.ts)
  season_import.rs         temporadas vistas de golpe desde el Excel (solo filas con color)
  steam.rs epic.rs psn.rs xbox.rs nintendo.rs   conectores de tiendas
  ea.rs ubisoft.rs gog.rs battlenet.rs   tiendas que se conectan con una ventana (login_window.rs); Battle.net se relee en una oculta
  igdb.rs tmdb.rs          fichas y portadas
  ggdeals.rs               precios de deseados
  scores.rs                nota de IMDb (fichero semanal en la caché) y % de reseñas de Steam (tabla scores); en la interfaz, ratingOf()
  imdb_seasons.rs          temporadas de IMDb: compara con TMDB, elección por serie (tabla season_sources) y paso de lo apuntado
  hltb.rs                  duración de HowLongToBeat (API no oficial)
  premiere.rs              dónde se estrena lo que está por salir: plataforma (series) y cines (películas), tabla premiere
  episodes.rs              guía de temporadas y capítulos
  seasons.rs               año en que se vio cada temporada (tabla season_years; completed_year = el más reciente)
  year_log.rs              lo que dice el Excel de cada título en cada año (tabla year_log), para Overview
  ai.rs ollama.rs gemini.rs  modelo de IA (Ollama local o Gemini) y prompts del chat
  gemini_quota.rs          uso del plan gratuito de Gemini (contador local y límites de los 429)
  assistant.rs             Copilot: cada acción lleva su `kind`, que sale del mensaje (la pantalla es solo una pista); interpreta el mensaje (con historial), localiza títulos (find, similar, similarity)
  update.rs                actualizador propio desde GitHub Releases
```

## Convenciones

- **Datos sincronizados vs. datos del usuario**: `games`/`wishlist` se reescriben al sincronizar; lo del usuario
  (estado, notas, horas manuales, `title_override`…) vive en `user_data` y tablas aparte. Nunca guardes datos del
  usuario en `games`.
- Tablas por elemento (`episodes`, `hltb`, `watch`, `trailer`…) con clave `(platform, external_id)`. Al crear una
  nueva, añádela en `copy_user_data` y `delete_game` de `db.rs`, y como columna en la consulta de `list_games`.
- Campos nuevos de `GameView`: también en los *fixtures* de pruebas (`assistant.rs`, `import_excel.rs`,
  `ollama.rs`, `sources.rs`) y en `src/api.ts`.
- Serde en `camelCase` hacia el frontend.
- Conectores no oficiales (PSN, Xbox, Nintendo, Epic, HowLongToBeat): URLs base sobreescribibles por variable de
  entorno para pruebas, errores claros en español y pruebas de *parsing* con JSON de ejemplo.
- Claves y tokens **solo en la base local** (tabla de ajustes). Nunca en el repositorio ni en logs.
- **Nunca** subir el Excel ni la base de datos del usuario (`.gitignore` cubre `*.xlsx`, `*.sqlite3*`).
- La app no debe enviar datos personales del usuario a servicios externos más allá de lo necesario para cada
  integración (títulos que se buscan).

## Reglas

### Seguridad de los datos del usuario
- **Nunca** borrar la base de datos del usuario ni la carpeta de datos de la app, tampoco para probar.
- Migraciones **solo aditivas**: tablas o columnas nuevas (`CREATE TABLE IF NOT EXISTS`, `ALTER TABLE … ADD
  COLUMN`). Nunca borrar ni renombrar tablas o columnas: una actualización no puede romper la biblioteca.
- Importar el Excel no cuenta como modificación («Última modificación»), y los elementos del Excel no se suman
  con las tiendas en las horas.

### Antes de dar algo por terminado
- Pasar `npx tsc --noEmit -p .`, `cargo test`, `cargo clippy --all-targets` (sin avisos) y `cargo fmt`.
- Actualizar la simulación de `src/preview.ts` y comprobar la pantalla con una captura de la vista previa.
- Actualizar `README.md`, `docs/CONFIGURACION.md` y la descripción de la PR si cambia algo visible.
- Cada lector de datos de un servicio externo lleva una prueba con un JSON de ejemplo. **Nunca** desactivar ni
  saltarse una prueba para que pase la CI.

### Preguntar siempre antes
- Fusionar PRs, publicar versiones, hacer público el repositorio o contratar cualquier servicio de pago.
- Cambios grandes de rumbo (app móvil, nube, cambiar de framework).
- Usar una API no oficial: avisar de que puede dejar de funcionar.

### Coherencia de la interfaz
- Colores por categoría: juegos turquesa `#2dd4bf`, series amarillo `#facc15`, películas rosa `#f472b6`
  (variable CSS `--kind`). Dorado `#e3c25b` solo para «Completado al 100%».
- Horas siempre con un decimal («28,3 h», `formatHours`), fechas en formato español (`es-ES`) y textos cercanos,
  sin jerga.
- Propuestas de diseño: como mucho 3 opciones.

### Servicios externos
- Limitar las peticiones en paralelo (`buffer_unordered` con pocas a la vez) y no repetir las ya hechas
  (guardar resultados y fechas de lectura).
- User-Agent genérico de la app; no enviar datos del usuario más allá del título que se busca.

## Ramas, versiones y publicación

- Se trabaja en una rama por versión (`version-0.3`…) con su PR a `main`.
- La CI (`.github/workflows/windows.yml`) compila en Windows en cada push y **publica una release solo desde
  `main`**. Versión = `APP_VERSION` (`0.3.<número de ejecución>`); al empezar una versión nueva, sube también
  `tauri.conf.json`, `package.json` y `Cargo.toml`.
- El actualizador busca el `-setup.exe` de la última release.
- Commits y PR en español; describe qué cambia para el usuario.
- Cada cambio visible añade una línea sencilla en `CHANGELOG.md`, bajo la versión en curso. La app la
  muestra tal cual en el icono de Novedades (`src/components/Changelog.tsx`): solo `##` versión, `###` grupo,
  `- ` novedad y `**negrita**`.
- Las novedades se escriben siempre bajo `## Versión 0.3` (sin número de parche). Al compilar, la CI ejecuta
  `scripts/changelog-por-version.mjs`, que las reparte en `## Versión 0.3.N` según la etiqueta en que apareció
  cada línea, adjunta ese `CHANGELOG.md` a la release y usa lo nuevo como notas. No cambies el texto de una
  novedad ya publicada: contaría como nueva. Pruebas del script: `node --test scripts/*.test.mjs`.

## Documentación

- `README.md`: funcionalidades y estado de las fuentes.
- `docs/CONFIGURACION.md`: guía paso a paso de cada integración (actualizar al añadir una).
- `docs/FUTURAS_FUNCIONALIDADES.md`: ideas aprobadas para próximas versiones ("haz el punto X").
