# Futuras funcionalidades

Ideas apuntadas para próximas versiones de Media Tracker. Nada de esto está empezado; cada punto recoge lo que
se sabe hasta ahora para decidir cuando toque.

## 1. Versión para el móvil

Poder usar la app desde el móvil: +1 capítulo, cambiar estados, apuntar horas, añadir deseados, ver precios y
usar el chat del backlog. Las sincronizaciones y la importación del Excel seguirían en el PC.

Opciones estudiadas (diciembre de 2026):

| Opción | Coste | Trabajo | Notas |
|---|---|---|---|
| **Servidor en la app del PC** + web para el móvil (PWA) emparejada con un QR | 0 € | Medio | Reutiliza la interfaz (como la vista previa, pero hablando con la app real). El PC tiene que estar encendido. Fuera de casa, con Tailscale (plan personal gratuito) sin abrir puertos. **Recomendada.** |
| VPS propio (p. ej. Hetzner CX23, 5,49 €/mes + IVA desde junio de 2026) | ~7 €/mes | Medio | El motor en Rust sirve casi tal cual como servidor. Funciona con el PC apagado. Necesita inicio de sesión; Ollama no, habría que usar Gemini. |
| Cloudflare Workers + D1 | 0 € (plan gratuito: 5 GB, 100.000 escrituras/día) | Alto | Hay que reescribir el motor para Workers. La app de escritorio y la web quedarían separadas. |
| Supabase | 0 € con pausas | Medio | El plan gratuito pausa el proyecto tras 7 días con poco uso. Descartada. |
| App nativa Android/iOS (Tauri móvil) | 0 € (+ cuentas de tienda si se publica) | Muy alto | Dos bases de datos que sincronizar, con conflictos. Descartada por ahora. |

Decisión de momento: **aparcada**.

## 2. Pestaña de libros

Un cuarto tipo junto a juegos, series y películas, con las mismas piezas: biblioteca, pendientes («Mi lista»),
deseados, estados, año de terminado, etiquetas, notas y «Última modificación».

Por definir / investigar:

- **Fichas y portadas**: Open Library (gratis, sin clave) o Google Books API (clave gratuita). Buscar por ISBN o
  por título y autor.
- **Progreso**: página actual / total de páginas (equivalente al +1 capítulo), o porcentaje para ebooks.
- **Estados**: pendiente, leyendo, terminado, abandonado; quizá «releyendo».
- **Importar**: hoja de libros en el Excel (mismo formato por años) y, si aplica, exportación CSV de Goodreads
  o StoryGraph (Goodreads ya no da API nueva).
- **Deseados**: precio en tiendas de libros, si hay alguna fuente fiable (por investigar).
- **Formato**: papel, ebook, audiolibro (como la «consola» en juegos).

## 3. Sincronizar series y películas con plataformas de streaming

Conectar Netflix, Prime Video, Disney+, Apple TV y Crunchyroll para traer lo visto y el progreso de cada serie.

Ninguna de estas plataformas tiene una API pública para leer el historial. Vías a investigar en cada una:

| Plataforma | Posible vía | Notas |
|---|---|---|
| Netflix | Descarga del historial («Actividad de visionado» → descargar todo, CSV) | Importación manual de un fichero; fiable y sin riesgo para la cuenta. |
| Prime Video | Historial de visionado en la web de la cuenta | Sin exportación conocida; habría que leer la página o usar una API interna. Por investigar. |
| Disney+ | «Seguir viendo» de la app | Sin exportación conocida. Por investigar. |
| Apple TV | Ninguna conocida | Probablemente solo a mano. |
| Crunchyroll | API interna de la web (historial con fecha, punto donde lo dejaste y si está terminado), conectando con la cookie `etp_rt` pegada en Ajustes | No oficial: cambió en 2022 y puede bloquear clientes que no sean navegador. Plan: probar primero la vía directa; si falla, Simkl (su extensión importa y mantiene el historial de Crunchyroll). |
| Alternativa común | Trakt o Simkl como intermediario | Tienen API pública y extensiones de navegador que registran lo que ves en varias plataformas. La app solo tendría que conectarse a Trakt/Simkl. |

Al sincronizar habría que: casar cada título con su ficha de TMDB, actualizar temporada y capítulo con la guía de
capítulos ya existente, marcar como vista la película y apuntar la fecha (para «Última modificación» y el año).

Riesgos: las vías no oficiales pueden dejar de funcionar o ir contra las condiciones de uso de la plataforma;
priorizar exportaciones oficiales y Trakt/Simkl.

## 4. Recomendaciones para todas las categorías, con notas de prensa y usuarios

Hoy solo hay chat de recomendaciones para juegos (Backlog y Deseados). La idea es extenderlo a series y
películas («¿Qué veo?») y que todas las recomendaciones se basen en:

- **Géneros y etiquetas extraídos al sincronizar**: géneros y temas de IGDB y TMDB, etiquetas de usuario de
  Steam, y las etiquetas propias.
- **Nota media de la prensa y de los usuarios**, por separado.
- Lo que más has jugado o visto y tus estados (por ejemplo, «abandonado» como señal de que no gustó).
- **Rachas**: lo último que has terminado y en qué géneros llevas tiempo, para variar o seguir según lo que pidas.
- **Parecidos**: los «similares» de IGDB (`similar_games`), las recomendaciones de TMDB y el «más como esto» de Steam.
- **Modo de juego**: solo, cooperativo o multijugador (IGDB `game_modes`), y si es portátil (Switch, verificado
  para Steam Deck).
- **Duración**: horas de HowLongToBeat (historia, con extras, 100%) para juegos —ya se ven en la ficha desde
  la 0.3—, y duración de capítulos, temporadas y películas de TMDB.

**Notas visibles en la app**: en la ficha (y opcionalmente en la tarjeta) se verá la nota media desglosada en
**Prensa** y **Usuarios**, y se podrá ordenar y filtrar por ellas.

Fuentes posibles:

| Tipo | Prensa | Usuarios |
|---|---|---|
| Juegos | IGDB `aggregated_rating` (media de medios) | IGDB `rating`; reseñas de Steam en los de Steam |
| Series y películas | OMDb (Metascore y Rotten Tomatoes; clave gratuita) | TMDB `vote_average`; IMDb vía OMDb |

Por decidir: escala común (0 a 100 o 0 a 10), cada cuánto refrescar las notas y si se suman a «Actualizar todo».

## 5. Quitar la plataforma «Excel»

Hoy lo importado del Excel aparece como una plataforma más («Excel»). La idea es que deje de existir como
plataforma: al cargar el Excel, cada juego se intentará **enlazar con su versión en una tienda o consola
oficial** (Steam, PlayStation, Xbox, Nintendo, Epic…), y se mostrará en esa plataforma.

Por definir / investigar:

- Qué hacer con los juegos que no encuentren pareja (¿plataforma según la columna de consola del Excel, o
  «añadido a mano»?).
- Cómo migrar los elementos que ya son «Excel» sin perder estados, notas ni horas (migración solo aditiva).
- Si aplica igual a series y películas (hoy `manual_serie` y `manual_pelicula`).
- Mantener que el Excel no cuente como modificación ni sume horas con las tiendas.

## 6. Filtrar por nota

Añadir a los filtros de la Biblioteca un filtro **por nota** (por ejemplo, «7 o más»). Mientras ese filtro esté
activo, cada tarjeta de la vista general mostrará **su nota**, para ver de un vistazo por qué aparece.

Nota que se usa: la de la **ficha de IGDB** en juegos y la de **TMDB** en series y películas, la que la app ya
guarda y muestra sobre 10 con un decimal («8,6», `formatRating`). Los elementos sin nota no pasan el filtro.

## 7. Próximos lanzamientos: estrenos sin fecha completa

En «Próximos lanzamientos» del panel de inicio, un estreno que solo tiene mes o año aparece hoy si **ese mes o
año se cruza** con el rango elegido (7, 14, 30… días). Así, algo de «2027» sale en «próximos 30 días» aunque lo
más probable es que no salga tan pronto.

La idea es aplicar el mismo criterio que ya se usa para ordenar: una fecha de solo mes cuenta como el **último
día de ese mes** y una de solo año como el **31 de diciembre**. Si esa fecha queda fuera del rango, el estreno no
aparece (`releasesWithin` en `src/components/Dashboard.tsx`).

## 8. «Mi plan»: organizar en Overview lo que toca ver o jugar

Elegir a mano los juegos, series y pelis que quieres empezar pronto y organizarlos visualmente dentro de
Overview. Se llama «Mi plan» para no confundirlo con «Próximamente», que trata de estrenos.

**En pausa**: por ahora se queda en Overview la casilla «Próximamente», con lo que está por salir, sin elegir a mano.

Diseño estudiado (diciembre de 2026): **tablero por momentos**. Maqueta en los archivos del proyecto:
`media-tracker/mi-plan-tablero-por-momentos.png`.

- Una tarjeta «📌 Mi plan» encima del año más reciente, en la lista de la izquierda, con cuántos títulos hay de
  cada categoría.
- Al pulsarla, a la derecha salen tres columnas: **Lo siguiente** (lo próximo que vas a empezar), **Después**
  (cuando acabes lo anterior) y **Más adelante** (para no olvidarte).
- Todas las categorías van mezcladas: cada título es una portada con el color de su categoría y su duración
  (horas en juegos y pelis; temporada y capítulos en series).
- Se arrastra para ordenar y para pasar de una columna a otra, y hay un botón «Añadir» en cada una.
- Lo planificado no cuenta en ningún año hasta que se empieza: Overview solo muestra en los años lo ya empezado.

Por definir:

- Qué se puede añadir: solo lo de la biblioteca o también los deseados.
- Si al empezar un título sale solo del plan.
- Si se puede añadir también desde la ficha y desde el Copilot.
- Cómo se relaciona con los juegos marcados en «Pendientes» y con la Watchlist, para no tener dos listas de lo mismo.

Técnica: el plan es dato del usuario, así que va en una tabla propia (columna y posición por título; migración
solo aditiva), nunca en `games`.

Descartadas: columnas por categoría (no dice qué va antes) y una tira de portadas siempre visible (quita sitio a
los títulos del año).
