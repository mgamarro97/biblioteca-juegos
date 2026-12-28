# Media Tracker

App de escritorio para Windows que junta en un solo sitio tus juegos (de tus tiendas, con sus horas), tus series y
tus películas. Encima de lo que traen las tiendas puedes poner tu propio estado, año de completado y
etiquetas, y llevar una lista de deseados por categoría.
No lanza ni instala juegos. Todo se guarda en local, en una base SQLite dentro de `%APPDATA%\com.mgamarro.bibliotecajuegos`.

## Funcionalidades principales

**Inicio**
- Panel que se abre al arrancar (🏠 Inicio o **Ctrl+0**) con lo que tienes a medias: juegos **en curso** y los marcados **«Sin final»** que tengas **instalados** de Steam o Epic, aunque estén completados (horas y última partida), series con **capítulos ya emitidos por ver** (con su **+1**) y, con el mismo aspecto y la etiqueta «Al día», las que llevas al día con su próximo capítulo; y deseados en **mínimo histórico** o cerca según gg.deals. Al pulsar uno se abre su ficha; las ofertas abren su página de gg.deals. Al pasar el ratón por una fila puedes **sumar horas** de juego (escribes las horas, por ejemplo «1,5»; solo en juegos cuyas horas no vienen de una tienda) y **quitarla del panel**: ponerla en pausa, darla por abandonada o terminada, o solo ocultarla ahí («Volver a mostrar» la recupera). Las bajadas de precio de la campana 🔔 también abren gg.deals. Las cajas van en una cuadrícula de 2×2 (cada una ocupa un cuarto de la ventana, con sus filas en dos columnas y su propio desplazamiento); la cuarta es, **Próximos lanzamientos**: deseados, títulos de tu biblioteca y temporadas nuevas anunciadas de tus series que salen en los próximos 7, 14, 30, 60, 90 o 180 días (lo eliges en la propia caja), ordenados por fecha; los que solo tienen mes o año cuentan como el último día de ese mes o año (marzo de 2027 va detrás del 15 de marzo, y «2027» detrás de todo 2027), y solo salen si ese día cae dentro del rango elegido («2027» no aparece en los próximos 30 días aunque enero esté dentro). Se pueden **filtrar por tipo** (todo, juegos, series o películas, con cuántos hay de cada uno) y cada tarjeta lleva su tipo en una etiqueta y una franja del color de su categoría. Con TMDB, las series dicen además **en qué plataforma** se ven en España (o quién las produce, si aún no consta: «Original de HBO») y las películas si tienen **estreno en cines en España**, con su fecha si no es la misma, si van directas a una plataforma o si está sin confirmar. En las ofertas de juegos, aquí y en Deseados, sale tachado el precio normal de Steam para compararlo.

**Overview**
- Todos los años en una pantalla (📊 Overview), con la misma idea que las hojas del Excel. A la izquierda, cada año con cuántos juegos, pelis, series y animes tiene y un cuadrito de color por título; a la derecha, los títulos del año elegido en cuatro columnas, con el color de su estado y sus temporadas. Al pulsar un título se abre su ficha a la derecha, sin salir de Overview, para editarlo ahí mismo; en ventanas de menos de 1500 px ocupa el sitio de la lista de años hasta que la cierras. Una serie abandonada enseña aparte, como abandonada, la temporada que dejaste a medias («T1 a T3» terminadas y «T4» abandonada); si la dejaste justo en un final de temporada, sale como terminada.
- Encima de los años, **Próximamente**: lo que está por salir de tu biblioteca y tus deseados, y las temporadas nuevas anunciadas, en las mismas cuatro columnas, sin color y con su fecha. Lo anunciado sin fecha va al final, y cada título desaparece de ahí cuando sale.
- **Leer años del Excel** guarda el estado de cada año y apunta en la ficha de juegos y pelis los años en que los terminaste, sin tocar nada más. Lo posterior sale de la app: los años de la ficha, las temporadas vistas y, en lo que está en curso, la última partida. Las series con la etiqueta «anime» o de animación van en «Anime y dibujos». No salen años futuros, temporadas ni pelis sin estrenar, ni las temporadas que en el Excel están sin color. Lo que está en pausa sale como en curso. Lo pendiente no sale, salvo en los años en que el Excel dice que lo jugaste.

**Biblioteca**
- Juegos, series y películas en una sola app, con un selector para cambiar de categoría.
- Juegos de **Steam**, **Epic Games**, **PlayStation**, **Xbox**, **Nintendo Switch**, **EA App**, **Ubisoft Connect**, **GOG** y **Battle.net** con sus horas (Battle.net no las da) (un decimal). Si un juego está en varias tiendas sale una vez, con las horas sumadas y el desglose en la ficha, más los de tu **Excel** de seguimiento y los que añadas a mano con el botón **+**.
- Estado, consola y horas manuales en cada ficha, con
  la nota junto al título: la media de IGDB y el **% de reseñas positivas de Steam** en juegos; la de **IMDb** en series
  y películas (la de TMDB si IMDb no la tiene), con cuánta gente ha votado.
- Series con temporada y capítulo (selectores con solo los valores válidos) y un botón **+1** en la tarjeta que salta de temporada, avisa cuando vas al día y da la serie por terminada en el último capítulo. Los capítulos de cada temporada salen de TMDB o de una búsqueda web. Si hay una **temporada nueva anunciada**, la tarjeta lo dice en una franja sobre la portada («Nueva temporada · ✦ T4 · 5 mar 2027»), también en series terminadas o pendientes (no en las abandonadas); con TMDB se revisa una vez por semana y, si TMDB aún no la tiene (pasa en el anime), se busca en la web. Las que llevas al día o terminaste con un **capítulo nuevo anunciado** usan la misma franja («Nuevo capítulo · ✦ T2 E11 · 15 ene 2027»), igual que el panel de inicio y la campana. La fecha de estreno de las series ya estrenadas solo sale en la ficha.
- **Año de cada temporada** en la ficha de las series: una línea de tiempo con lo que viste cada año, también si la has
  vuelto a ver. Al acabar una temporada con el +1 se apunta sola, y los años del Excel ("S2-S4") se aprovechan.
- **Temporadas de IMDb o de TMDB**: en Ajustes → Temporadas de las series se comparan las dos y eliges cuál usar en cada serie
  en la que no coinciden, viendo antes cómo queda lo que ya tienes apuntado.
- **Años de juegos y películas**: la misma línea de tiempo en su ficha, con todos los años en que lo has terminado o la has visto.
  Si vuelves a poner en curso algo terminado y lo acabas, el año nuevo se suma; el título sale en Overview en todos.
- Nombre editable a mano desde la ficha (✎).
- Estado **Al día** en series: vista entera hasta lo emitido y a la espera de capítulos nuevos (siguen los avisos y el
  +1 la devuelve a Viendo).
- Series y Pelis empiezan por la pestaña **Watchlist**: arriba, en «Próximamente» y por fecha, lo que aún no se ha
  estrenado y las series con temporada nueva o capítulo nuevo anunciados (salvo las que estás viendo con capítulos por
  ver); luego, en series, las que estás **Viendo**; y debajo, en «Pendientes», lo marcado como Pendiente, también las
  series sin empezar que tienen temporada nueva anunciada. Las abandonadas no salen.
- **Mi lista** (en series antes «En curso») tiene todo lo demás: series agrupadas por estado (Al día,
  Terminada, En pausa, Abandonada) y películas por año, todo plegable. Lo de «Próximamente», lo que estás viendo
  y lo pendiente no salen aquí, sino en la Watchlist.
  Las series no tienen estado «En emisión» (lo antiguo cuenta como Viendo).
- Portadas y fichas de IGDB (juegos) y TMDB (series y películas), con dónde verlas en streaming. Los títulos
  cuya ficha no está clara se proponen con las 3 más parecidas para elegir con un clic.
- **Revisar fichas y notas** (en Ajustes) repasa de una vez la biblioteca y los deseados: pone las notas y fichas que
  faltan y señala las que parecen de otro título, con las mínimas consultas a IGDB y TMDB.
- Tráileres de YouTube (primero el oficial de IGDB o TMDB; si se busca en la web, se comprueba que el vídeo sea de ese
  título) y fecha de salida; los early access cuentan como no salidos hasta la 1.0. En deseados, la fecha
  de salida y la de la 1.0 de los early access se rellenan solas al sincronizar; los juegos de tu biblioteca de Steam
  se marcan como early access también al sincronizar. En los juegos con ficha de IGDB,
  sus tráileres y vídeos se abren con el botón ▶ Tráiler de la ficha y se pasa de uno a otro con las flechas.
- **Fecha de estreno a mano** desde la ficha (también en deseados) cuando la app no la encuentra o está mal: completa, o
  solo mes o año. En las series, además, la de la próxima temporada. Actualizar no la cambia.
- Filtros con casillas por plataforma, consola, servicio y estado: empiezan con todo marcado, se
  desmarca lo que no quieres ver, **Marcar todo** lo recupera y **solo** (al pasar el ratón) deja una única opción.
  Además, "Más filtros" (ya a la venta, early access, aún no disponible, **instalados**).
- Filtro por **nota** (9, 8, 7, 6 o 5 o más; la de IGDB en juegos y la de IMDb o TMDB en series y películas): lo que no
  tiene nota no pasa el filtro. La nota se ve siempre sobre la portada de cada tarjeta (también en Deseados y en
  el inicio); mientras filtras u ordenas por nota, las que no tienen enseñan «—».
- **▶ Jugar** en los juegos de Steam y Epic instalados en el equipo (al pasar el ratón por la tarjeta, en la ficha y
  en «Jugando ahora» del inicio): los abre su launcher. Los de Steam sin instalar tienen **Instalar con Steam** en la ficha.
- **Horas al día solas**: las tiendas conectadas se sincronizan al abrir la app y cada 6 horas (también en segundo
  plano), y al cerrar un juego de Steam o Epic en el PC se actualizan las horas de ese juego en unos minutos.
  Se puede apagar en Ajustes → Horas al día.
- Orden por título, horas, **nota**, **valoración en Steam** (juegos, también en Deseados), año, **última vez jugado** (por defecto en juegos) o **última modificación**, que la app guarda sola.
  Cada orden va **en los dos sentidos**: volver a pulsar el elegido (o la flecha de al lado) le da la vuelta. Lo que
  no tiene dato (nota, año…) va siempre al final.
- **Actualizar todo** (el icono de la esquina) en cada ficha: busca de nuevo portada, tráiler, fecha y early access, y propone el nombre oficial si el tuyo no coincide con ninguno de la ficha (el nombre en inglés u otro idioma de la ficha también vale).
- Quitar elementos de las vistas sin que vuelvan al sincronizar (se recuperan en Ajustes).
- **Quitar varios de golpe**: en la biblioteca y el backlog, «Seleccionar» (o Ctrl+clic en una tarjeta) marca tarjetas; Mayús+clic marca un tramo y «Marcar todo lo que se ve» toma lo filtrado. Una barra abajo permite **cambiarles el estado** a la vez (al darlos por completados se pone el año actual a los que no tenían) o quitarlos tras confirmar, con las mismas reglas que de uno en uno. **Actualizar** pone al día todas las fichas marcadas como «Actualizar todo» de cada ficha, con barra de progreso, sin pasar de los límites de IGDB (4 peticiones por segundo) y TMDB; en masa el tráiler es solo el oficial de la ficha, y dónde verlo y los capítulos solo salen de TMDB, para no gastar la cuota diaria de la búsqueda web.

**Pendientes y deseados**
- Pestaña **Pendientes** en Juegos, junto a la Biblioteca: los juegos pendientes o en pausa y los de tienda sin estado ni horas. Salen de la Biblioteca y vuelven a ella al cambiarles el estado o jugarlos.
- **Favoritos**, dentro de Pendientes: marca los juegos que quieras con el marcador de su portada (o desde la ficha, o varios de golpe con «Seleccionar») y el botón **Favoritos** enseña solo esos. La marca no se pierde al sincronizar ni cambia la «Última modificación».
- **Sin final** (antes el estado «Pozo de horas»): una casilla al lado del estado, en la ficha, para los juegos que no se acaban nunca. Es aparte del estado y nunca lo cambia: un juego puede estar completado y sin final. Los marcados llevan un ∞ junto al nombre, se filtran en «Más filtros» y se marcan varios a la vez con «Seleccionar». El Copilot también la pone y la quita («marca Balatro como sin final»).
- En las tarjetas de juegos ya no sale la medalla del estado: se ve en la ficha.
- **Deseados** de Steam y propios, con los precios más bajos de **gg.deals** en tienda oficial y en keyshop, el mínimo histórico, y un **!** en los juegos de PC que no están en Steam. La portada avisa de los que siguen en early access y de los que aún no han salido (con su fecha), aquí y en las ofertas de Inicio.
- Cada deseado tiene su **ficha** (tráileres, nota, descripción, tienda y precio, fecha de salida y
  duración de HowLongToBeat) y la lista se ordena por nota, precio, fecha de lanzamiento, nombre, última
  modificación o como la tienes en Steam, en los dos sentidos.
- El Copilot te ayuda a decidir qué comprar ("¿Cuál me pillo?") y apunta o quita deseados.

**Copilot**
- Un único Copilot (Ctrl+K) en una ventana flotante abajo a la derecha, sobre cualquier pantalla: Inicio, Overview, Juegos, Series, Pelis y Ajustes. Trabaja con todo estés donde estés ("he visto Severance" vale aunque mires juegos) y puede mezclar categorías en el mismo mensaje.
- Al pulsar fuera se encoge a una tira, con la última respuesta y el campo para escribir, que se aparta de la ficha abierta. La ventana se mueve arrastrándola por arriba y cambia de tamaño por los bordes, y recuerda cómo la dejaste.
- La conversación se guarda en la base local: no se pierde al cerrar la app y puedes volver a las anteriores. Con la flecha arriba recuperas los mensajes que ya has escrito en ella.
- Los juegos se añaden desde aquí ("añade Celeste"); si la IA no contesta, los añade igual por su nombre, confirmándolo antes.
- En él escribes en lenguaje normal para crear, actualizar, corregir, borrar o fusionar elementos ("Me pasé Celeste al 100 %", "La portada de Hades es de otro juego", "Frieren no muestra datos"). Si le cuentas que has visto o terminado algo ("anoche vi Akira", "terminé Andor el año pasado"), pone el estado y el año; en series, también de temporadas sueltas ("vi la T2 de The Bear en 2024"). Recuerda lo hablado ("apúntalo", "el segundo"), y borrar o fusionar siempre te lo confirma antes. Las recomendaciones van de mayor a menor nota media de prensa y usuarios (en juegos, la de IGDB si está configurado) y siempre incluyen una opción menos conocida. De lo que aún no tienes dice dónde verlo o jugarlo, si está en curso o terminado y si está en tu idioma (el idioma se elige en Ajustes → Recomendaciones). Siempre son 5: dos de más de 85, dos de más de 78 y una menos conocida de más de 68, con portada y tráiler; se apuntan con un clic, también desde las respuestas del chat. Lo que tengas abierto en una categoría sigue ahí al volver de otra.
- Contesta preguntas como "Tengo un par de horas, ¿a qué juego?": tira de tus pendientes y de juegos que aún no tienes, nunca de lo que ya está en curso, en pausa, completado o abandonado.
- También recomienda: "Quiero ver algo como Backrooms" o "Recomiéndame un juego parecido a Hades" te da unos cuantos títulos parecidos con el porqué. Compara con lo que ya has terminado (y evita lo que se parece a lo que dejaste), te dice a cuál de los tuyos se parece cada uno, no repite lo que ya has visto y cada uno se apunta como pendiente con un clic. Con Google Gemini (o Ollama con búsqueda web) busca antes en internet, así acierta también con estrenos recientes.
- Funciona con **Ollama** en tu PC (Qwen) o con **Google Gemini** en la nube (plan gratuito), a elegir en Ajustes. Con
  Gemini, Ajustes muestra cuánto cupo gratuito llevas hoy y cuándo se renueva.

**App**
- Campana 🔔 arriba a la derecha con los **estrenos** de tus deseados (y de lo que tienes sin empezar), los
  **capítulos nuevos** de las series que sigues, las **temporadas nuevas** (anunciadas o que empiezan) y las **ofertas** de tus deseados (por defecto, al menos un 75 % por debajo
  del precio normal; se cambia en Ajustes). Se mira al abrir la app y cada 6 horas, y si no la tienes delante sale una notificación de Windows.
- Al cerrar con la X sigue en segundo plano con un icono junto al reloj (clic derecho → Salir para cerrarla).
  A los 5 minutos descarga la ventana para gastar mucha menos memoria; al volver a abrirla empieza en Inicio.
  Con la app delante, al cambiar de pantalla suelta las portadas que ya no se ven.
  Todo se puede apagar en Ajustes → Avisos.
- Solo puede haber una app abierta: si la vuelves a abrir, se muestra la que ya estaba (también desde el icono junto al reloj), y mientras se instala una actualización no se abre la versión vieja.
- Mensajes que se cierran solos a los 5 segundos o con la X, también al terminar una sincronización.
- **Copias de seguridad** de la biblioteca antes de cada actualización y cada semana (se guardan las 5 últimas de
  cada tipo), con «Hacer una copia ahora» y «Restaurar» en Ajustes → Copias de seguridad.
- Se actualiza sola desde las versiones de GitHub (se cierra y vuelve a abrirse al terminar la instalación), te enseña qué cambia en la versión nueva antes de instalarla, y en Ajustes muestra cuántas consultas a GitHub quedan esta hora.
- Icono de **Novedades** junto a Ajustes con la lista de cambios de cada versión (un punto avisa de que hay
  cambios que no has visto). Es el mismo texto que [`CHANGELOG.md`](CHANGELOG.md).

## Estado de las fuentes

| Fuente | Biblioteca | Horas | Deseados |
|---|---|---|---|
| Steam | ✅ | ✅ (+ logros) | ✅ (con precio y descuento) |
| Epic Games | ✅ | ✅ | — |
| PlayStation (PS4/PS5) | ✅ | ✅ (+ trofeos) | — |
| Xbox | ✅ | ✅ (+ logros) | — |
| Nintendo Switch | ✅ | ✅ | — |
| EA App | ✅ | ✅ | — |
| Ubisoft Connect | ✅ (juegos de PC) | solo en los juegos que las guardan | — |
| GOG | ✅ | ✅ (las que apunta GOG Galaxy) | — |
| Battle.net | ✅ | — (Blizzard no las da) | — |
| Excel de seguimiento | ✅ | ✅ | — |
| Deseados propios | — | — | ✅ (cualquier consola) |
| Series y películas | ✅ (Excel o a mano) | — | ✅ (a mano) |
| Precios de gg.deals | — | — | ✅ (juegos de PC) |

## Configuración

La guía paso a paso (instalación, Steam, Epic, IGDB, TMDB, gg.deals, Excel, modelo de IA y problemas frecuentes) está en
[docs/CONFIGURACION.md](docs/CONFIGURACION.md).

Ideas para próximas versiones (móvil, libros, plataformas de streaming): [docs/FUTURAS_FUNCIONALIDADES.md](docs/FUTURAS_FUNCIONALIDADES.md).

## Instalar

Descarga el instalador (`…-setup.exe`) de la última versión en
[Releases](https://github.com/mgamarro97/biblioteca-juegos/releases). Después, la app avisa sola cuando hay una versión
nueva. Cada push también compila un instalador en GitHub Actions (artefacto `instalador-windows`).

Para compilar en tu PC necesitas [Node.js 22](https://nodejs.org), [Rust](https://rustup.rs) y los
[requisitos de Tauri para Windows](https://tauri.app/start/prerequisites/). Luego:

```
npm install
npm run tauri dev      # abrir en modo desarrollo
npm run tauri build    # crear el instalador
```

## Steam

1. Pide una clave API en <https://steamcommunity.com/dev/apikey> (en dominio vale `localhost`).
2. En **Ajustes** (icono ⚙ arriba a la derecha), pega la clave y tu perfil (SteamID64, URL del perfil o tu nombre de URL personalizada).
3. Pulsa **Sincronizar biblioteca y deseados**.

La clave se guarda solo en la base local. Las horas de Steam son el total de la cuenta. Al sincronizar se leen
los logros: los juegos con todos pasan solos a **Completado al 100%**.

## Epic Games

1. En **Ajustes → Epic Games**, pulsa **Abre la página de Epic** e inicia sesión.
2. Copia el texto que muestra la página (lleva `authorizationCode`), pégalo en la app y pulsa **Conectar**.
3. Pulsa **Sincronizar biblioteca**.

Epic no tiene API pública: se usan los mismos servicios que el launcher (como Legendary o Heroic). Se traen
juegos, horas y portadas, sin DLC ni recursos de Unreal. Los deseados de Epic no están disponibles.

## PlayStation, Xbox y Nintendo Switch

Ninguna de las tres tiene API pública para esto: se usan las mismas que sus apps móviles, así que podrían dejar
de funcionar algún día. Los pasos están en **Ajustes → Integraciones** y en la
[guía de configuración](docs/CONFIGURACION.md#2c-playstation-xbox-y-nintendo-switch).

- **PlayStation**: inicia sesión en playstation.com, abre la página del código NPSSO y pégalo. Trae juegos de
  PS4/PS5, horas y trofeos (con todos, el juego pasa a **Completado al 100%**).
- **Xbox**: pulsa **Conectar con Microsoft**, escribe el código en microsoft.com/link y listo. Trae juegos,
  horas y logros (con todos, el juego pasa a **Completado al 100%**).
- **Nintendo Switch**: inicia sesión en la página de Nintendo, copia el enlace de **Elegir a esta persona** y
  pégalo. Trae juegos y horas del historial de juego.

## EA App y Ubisoft Connect

Tampoco tienen API pública: se usan los servicios de sus webs, así que podrían dejar de funcionar algún día. En
**Ajustes → Integraciones** pulsa **Conectar con EA** o **Conectar con Ubisoft**: se abre una ventana con su
página, inicias sesión y se cierra sola. Pasos en la
[guía de configuración](docs/CONFIGURACION.md#2d-ea-app-y-ubisoft-connect).

- **EA App**: juegos comprados en EA (antes Origin) con sus horas. Los de Steam o Epic llegan por sus tiendas.
- **Ubisoft Connect**: juegos de PC de la cuenta. Las horas solo llegan en los juegos que las guardan en sus
  estadísticas; en el resto se pueden poner a mano.

## GOG y Battle.net

Se conectan igual, en **Ajustes → Integraciones** con **Conectar con GOG** o **Conectar con Battle.net**, y tampoco
usan una API pública. Pasos en la [guía de configuración](docs/CONFIGURACION.md#2e-gog-y-battlenet).

- **GOG**: juegos de la cuenta, portadas y las horas que apunta GOG Galaxy.
- **Battle.net**: juegos de la cuenta de Blizzard, también los clásicos. Blizzard no da las horas: se ponen a mano.

Cuando el mismo juego está en varias tiendas (sin contar el Excel), la biblioteca lo muestra una sola vez con la
suma de horas, la última vez jugado más reciente y el desglose por tienda en la ficha.

## Fichas y portadas (IGDB)

Las portadas, el año, los géneros y las consolas salen de [IGDB](https://www.igdb.com), que cubre PC y consolas
(PS2, PS3, GBA, NDS, 3DS, GameCube, Wii, Switch, Android…). Hace falta una aplicación de desarrollador de Twitch, gratuita:

1. Entra en <https://dev.twitch.tv/console/apps/create> (necesita una cuenta de Twitch con verificación en dos pasos).
2. Nombre cualquiera, URL de redirección `http://localhost`, categoría "Application Integration", tipo "Confidential".
3. Copia el Client ID, genera un Client Secret y pégalos en **Ajustes** (icono ⚙ arriba a la derecha).

"Buscar fichas de juegos que faltan" busca los de Steam por su número y el resto por su nombre (también con nombres
alternativos, como los títulos en español, y sin «Deluxe Edition» y similares). Si no está claro, propone las 3 fichas
más parecidas en **Ajustes → Revisar fichas y notas** y en la ficha del juego. Cada juego
puede llevar su consola; si la ficha es de una sola consola se pone sola. Los juegos de Steam, Epic, GOG,
Battle.net, EA y Ubisoft cuentan como **PC** mientras no elijas otra.

## Importar el Excel

- Solo se leen las hojas cuyo nombre es un año (2019, 2020…).
- Columna A: juego. Columna B: horas de ese año. Columna C: notas.
- El color de fondo del juego es el estado: verde completado, amarillo en curso, naranja abandonado,
  sin color pendiente. El azul claro marca «Sin final» sin cambiar el estado.
- Un juego en verde toma como año de completado el nombre de la hoja. Si la nota dice "PLATINO" o "AL 100%",
  queda como "Completado al 100%".
- Si un juego aparece en varios años, se suman las horas y manda el estado del último año.
- Si un juego está en una tienda sincronizada, se enlaza por título; si la tienda ya tiene horas, se respetan las
  de la tienda. El resto se añade como juego "Excel".
- Horas raras: "61,2" se lee como 61,2; "55-65" como 60; "20(?)" como 20; si Excel convirtió "5.10" en una fecha,
  se recupera como 5,1. La vista previa avisa de cada caso antes de importar.

Si importas el Excel antes de conectar una tienda, no pasa nada: cada sincronización enlaza los juegos del Excel que
aparezcan en esa tienda (también hay un botón **Enlazar Excel con tiendas**). El juego de la tienda recibe estado, año,
notas y etiquetas sin pisar lo que ya tuviera, y las horas del Excel solo si la tienda no tiene. El duplicado del Excel
desaparece.

Volver a importar sobrescribe estado, año y notas con lo que diga el Excel; las etiquetas no se tocan, y los años de
cada temporada se suman a los que ya tuvieras.

**Actualizar juegos y temporadas vistas** (en la misma sección de Ajustes) pone al día lo que ya está en la biblioteca:
estado, año de completado y horas de los juegos (las de una tienda no se tocan) y el año en que viste cada temporada.
Solo cuentan las casillas con color de fondo, no añade títulos ni cambia las notas, y se revisa todo antes de guardar.

## Estructura

```
src/                 interfaz (React + TypeScript)
src-tauri/src/
  db.rs              SQLite: lo sincronizado aparte de tus datos (estado, año, notas, etiquetas, última modificación)
  steam.rs           conector de Steam (Steam Web API)
  epic.rs            conector de Epic Games (servicios del launcher)
  psn.rs, xbox.rs,   conectores de PlayStation, Xbox y Nintendo Switch
  nintendo.rs
  ea.rs, ubisoft.rs  conectores de EA App y Ubisoft Connect
  gog.rs, battlenet.rs  conectores de GOG y Battle.net
  login_window.rs    ventana de inicio de sesión de EA, Ubisoft, GOG y Battle.net
  seasons.rs         en qué año se vio cada temporada de una serie
  sources.rs         junta un juego que está en varias tiendas y suma sus horas
  imdb_seasons.rs    temporadas según IMDb y paso de lo apuntado de una numeración a otra
  igdb.rs, tmdb.rs   fichas y portadas de juegos, series y películas
  ggdeals.rs         precios de gg.deals y comprobación de si un juego está en Steam
  ai.rs              elige el modelo: Ollama (ollama.rs) o Google Gemini (gemini.rs)
  gemini_quota.rs    cuenta el uso de Gemini y lee los límites de los avisos de cuota de Google
  assistant.rs       el Copilot: interpreta lo que escribes y lo aplica o contesta
  update.rs          actualizaciones desde GitHub Releases
  xlsx.rs            lector de .xlsx que también lee el color de las celdas
  import_excel.rs    traducción del Excel a estados, años y horas
  game_import.rs     juegos de golpe desde el Excel
  season_import.rs   temporadas vistas de golpe desde el Excel
  covers.rs          búsqueda de portadas para juegos del Excel
  lib.rs             comandos que usa la interfaz
```

Pruebas: `cargo test --manifest-path src-tauri/Cargo.toml`.
