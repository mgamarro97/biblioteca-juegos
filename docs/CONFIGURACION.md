# Guía de configuración

Todo lo que hay que preparar para usar Media Tracker, en el orden recomendado. Ninguna de estas claves sale
de tu ordenador: se guardan en la base de datos local de la app.

| Paso | Necesario para | Obligatorio |
|---|---|---|
| [1. Instalar la app](#1-instalar-la-app) | Todo | Sí |
| [2. Conectar Steam](#2-conectar-steam) | Biblioteca, horas y deseados de Steam | No |
| [2b. Conectar Epic Games](#2b-conectar-epic-games) | Biblioteca y horas de Epic | No |
| [2c. PlayStation, Xbox y Nintendo Switch](#2c-playstation-xbox-y-nintendo-switch) | Biblioteca y horas de consola | No |
| [2d. EA App y Ubisoft Connect](#2d-ea-app-y-ubisoft-connect) | Biblioteca y horas de EA y Ubisoft | No |
| [2e. GOG y Battle.net](#2e-gog-y-battlenet) | Biblioteca de GOG (con horas) y de Battle.net | No |
| [3. Conectar IGDB](#3-conectar-igdb) | Portadas y fichas de juegos de consola | Muy recomendable |
| [3b. Conectar TMDB](#3b-conectar-tmdb) | Pósters y fichas de series y películas | Muy recomendable |
| [4. Importar tu Excel](#4-importar-tu-excel) | Historial de juegos, series y películas | No |
| [5. Buscar fichas y portadas](#5-buscar-fichas-y-portadas) | Portadas de los juegos del Excel | No |
| [6. Chat del backlog con Ollama](#6-chat-del-backlog-con-ollama) | Elegir a qué jugar, Copilot, dónde ver, tráileres | No |

## 1. Instalar la app

**Opción A: instalador ya compilado (lo más fácil)**

1. Abre las [versiones (Releases)](https://github.com/mgamarro97/biblioteca-juegos/releases) del repositorio.
2. En la última, descarga el fichero que acaba en `-setup.exe` y ejecútalo. Windows SmartScreen puede avisar
   porque el instalador no está firmado: pulsa "Más información" y "Ejecutar de todas formas".

(También está en [Actions](https://github.com/mgamarro97/biblioteca-juegos/actions), en la última ejecución en
verde, dentro de `instalador-windows`.)

**Actualizar sin reinstalar a mano**

Solo hace falta instalar a mano la primera vez. Después, al abrir la app aparece un aviso cuando hay una versión
nueva, y en **Ajustes (⚙) → Actualizaciones** está **Buscar actualización**. **Instalar y reiniciar**
descarga el instalador, cierra la app, lo instala encima y vuelve a abrirla cuando ha terminado. Tus datos están aparte (en `%APPDATA%`) y no se
tocan. Antes de instalar, **Ver qué cambia** (en el aviso) o la propia sección de Actualizaciones te enseñan las
novedades de la versión nueva que aún no tienes. Cada cambio subido a `main` o a `fase-1-steam-excel` publica una versión nueva (`0.1.N`) automáticamente.

GitHub deja **60 consultas por hora** a cada conexión a internet sin clave. Buscar una actualización gasta una e
instalarla, dos. En **Ajustes → Actualizaciones** verás cuántas llevas, cuántas quedan y a qué hora se renuevan; si
llegas al límite, el mensaje de error te dice en cuántos minutos puedes volver a intentarlo. Otros programas de tu
casa que consulten GitHub también gastan de las mismas 60.

**Opción B: compilar en tu PC**

Requisitos:
- [Node.js 22](https://nodejs.org) o superior.
- [Rust](https://rustup.rs) (instalación por defecto).
- Microsoft C++ Build Tools con la carga "Desarrollo para el escritorio con C++" y WebView2, como explica la
  [guía de requisitos de Tauri](https://tauri.app/start/prerequisites/). WebView2 ya viene con Windows 10 y 11.

```
git clone https://github.com/mgamarro97/biblioteca-juegos.git
cd biblioteca-juegos
npm install
npm run tauri dev      # abre la app en modo desarrollo
npm run tauri build    # crea el instalador en src-tauri/target/release/bundle
```

## 2. Conectar Steam

1. Pide una clave API gratuita en <https://steamcommunity.com/dev/apikey>. En "Nombre de dominio" vale `localhost`.
   Copia la clave (32 caracteres).
2. Busca tu perfil: es la dirección de tu perfil de Steam, por ejemplo `https://steamcommunity.com/id/tunombre/`
   o `https://steamcommunity.com/profiles/7656119…`. Vale pegar la URL entera.
3. En la app, ve a **Ajustes (⚙) → Steam**, pega la clave y el perfil y pulsa **Guardar**.
4. Pulsa **Sincronizar biblioteca y deseados**.

Al sincronizar también se leen los logros de los juegos que has jugado desde la última vez. Si un juego tiene
todos los logros, queda como **Completado al 100%** (con el año de la última partida si no tenía año). Solo se
marca al llegar al 100%: si después le cambias el estado a mano, se respeta.

Si Steam no devuelve juegos o deseados, revisa la privacidad de tu perfil en
<https://steamcommunity.com/my/edit/settings>: "Detalles de juegos" debe estar en Público. Con la clave de tu propia
cuenta normalmente no hace falta, pero la lista de deseados sí lo necesita a veces.

## 2b. Conectar Epic Games

Epic no da claves API, así que la app se conecta con un código de un solo uso, igual que Heroic o Legendary.

1. En la app, ve a **Ajustes (⚙) → Epic Games** y pulsa **Abre la página de Epic**.
2. Inicia sesión con tu cuenta de Epic. Al terminar verás una página con un texto parecido a
   `{"redirectUrl":"…","authorizationCode":"a1b2c3…","sid":null}`.
3. Copia ese texto entero (o solo el código), pégalo en **Código de Epic** y pulsa **Conectar**.
4. Pulsa **Sincronizar biblioteca**.

- El código caduca en unos minutos: si da error, vuelve a abrir la página y copia uno nuevo.
- La app guarda solo una sesión renovable en este ordenador, nunca tu contraseña. **Desconectar** la borra.
- Se traen tus juegos con sus horas y portadas. Los DLC, bandas sonoras y recursos de Unreal se ignoran.
- Las horas son las que registra el launcher de Epic; algunos juegos antiguos no las tienen.
- Los deseados de Epic no se pueden leer por esta vía: añádelos a mano en **Deseados**.
- Si pasa mucho tiempo sin sincronizar, la sesión caduca y la app te pide conectar de nuevo.

## 2c. PlayStation, Xbox y Nintendo Switch

Están en **Ajustes (⚙) → Integraciones**. Ninguna tiene API pública para esto: la app usa las mismas que sus
apps móviles, así que si un día cambian puede dejar de funcionar hasta que se actualice la app. Las sesiones se
guardan solo en tu ordenador.

**PlayStation**

1. Inicia sesión en [playstation.com](https://www.playstation.com/) en tu navegador.
2. En ese mismo navegador abre <https://ca.account.sony.com/api/v1/ssocookie>. Verás algo como `{"npsso":"…"}`.
3. Cópialo entero, pégalo en **Código NPSSO** y pulsa **Conectar**. Después, **Sincronizar biblioteca**.

Trae los juegos de PS4 y PS5 con horas y trofeos. Los de PS3/Vita no tienen horas. El código NPSSO no se guarda.
Los juegos con todos los trofeos quedan como **Completado al 100%**, igual que en Steam.

**Xbox**

1. Pulsa **Conectar con Microsoft**. Se abre microsoft.com/link y la app muestra un código.
2. Escribe el código e inicia sesión con tu cuenta de Microsoft. La app se conecta sola al terminar.
3. Pulsa **Sincronizar biblioteca**.

Trae juegos de Xbox y de PC con Game Pass, con horas y logros. Las horas se piden juego a juego, solo de los
que has jugado desde la última vez, así que la primera sincronización tarda más. Los juegos con todos los logros
quedan como **Completado al 100%**, igual que en Steam.

**Nintendo Switch**

1. Pulsa **Abre la página de Nintendo** e inicia sesión.
2. Haz clic derecho en el botón **Elegir a esta persona** y copia la dirección del enlace
   (empieza por `npf5c38e31cd085304b://`).
3. Pégala en **Enlace de Nintendo** y pulsa **Conectar**. Después, **Sincronizar biblioteca**.

Trae los juegos de Switch con horas del historial de juego. Nintendo no tiene logros.

**Juegos en varias tiendas**

Si un juego está en varias tiendas (por ejemplo, Steam y PlayStation), la biblioteca lo muestra una sola vez con
las horas sumadas. En la ficha aparece el desglose por tienda. Los juegos del Excel no se suman: sus datos ya se
pasan a la tienda al enlazarlos.

## 2d. EA App y Ubisoft Connect

Están en **Ajustes (⚙) → Integraciones**. Ninguna de las dos tiene API pública: la app usa los mismos servicios que
sus webs, así que si un día cambian puede dejar de funcionar hasta que se actualice la app. La sesión se guarda solo
en tu ordenador.

**EA App**

1. Pulsa **Conectar con EA**. Se abre una ventana con la página de EA.
2. Inicia sesión con tu cuenta de EA (marca **Recordarme**). La ventana se cierra sola al terminar.
3. Pulsa **Sincronizar biblioteca**.

Trae los juegos que compraste en EA (antes Origin) con sus horas y la última vez que jugaste. No trae DLC,
expansiones ni pruebas. Los juegos de EA que tienes en Steam o Epic llegan por esas tiendas.

Para hablar con EA, la app se identifica como el navegador de la ventana de inicio de sesión (y no con su
nombre, como hace con el resto de servicios): la web de EA rechaza a veces a los clientes que no lo parecen. Las
cookies de tu sesión solo se envían a direcciones de ea.com.

**Ubisoft Connect**

1. Pulsa **Conectar con Ubisoft**. Se abre una ventana con la página de Ubisoft Connect.
2. Inicia sesión (marca **Recordarme**). La ventana se cierra sola al terminar.
3. Pulsa **Sincronizar biblioteca**.

Trae tus juegos de PC de Ubisoft. Ubisoft no guarda las horas de forma general: la app las lee de las
estadísticas de cada juego, y solo algunos juegos las tienen. En el resto puedes ponerlas a mano en la ficha.
Los juegos sin estadística de tiempo se vuelven a consultar una vez por semana, por si los has jugado.

Si pasa mucho tiempo sin sincronizar, la sesión caduca y la app te pide conectar de nuevo.

## 2e. GOG y Battle.net

También están en **Ajustes (⚙) → Integraciones** y tampoco tienen API pública para esto, así que podrían dejar de
funcionar algún día.

**GOG**

1. Pulsa **Conectar con GOG**. Se abre una ventana con la página de GOG.
2. Inicia sesión. La ventana se cierra sola al terminar.
3. Pulsa **Sincronizar biblioteca**.

Trae los juegos de tu cuenta (sin DLC ni películas) con su portada, sus horas y la última partida. Las horas son las
de tu perfil de GOG: solo cuentan las partidas jugadas con GOG Galaxy abierto. Si un día GOG no las da, se quedan las
que ya tenías y el aviso te lo dice.

Para hablar con GOG, la app usa el identificador y la clave de GOG Galaxy, que son públicos e iguales para todo el
mundo. Están en el código a propósito: no son tuyos ni dan acceso a tu cuenta.

**Battle.net**

1. Pulsa **Conectar con Battle.net**. Se abre una ventana con la página de tu cuenta de Blizzard.
2. Inicia sesión y marca la casilla para **seguir conectado**. La ventana se cierra sola y tus juegos ya están en la
   biblioteca.

Trae los juegos de tu cuenta, también los clásicos (Diablo II, Warcraft III…). Blizzard no da las horas jugadas:
puedes ponerlas a mano en la ficha. La app solo lee el nombre y el identificador de cada juego, nunca tus claves de
CD ni tus datos de cuenta. Al sincronizar vuelve a abrir esa página en una ventana oculta; si Blizzard ha cerrado la
sesión, la app te pide conectar de nuevo.

**Desconectar** cierra también la sesión de esas ventanas, así que después puedes entrar con otra cuenta.

## 3. Conectar IGDB

IGDB es la base de datos de juegos de Twitch. De ahí salen las portadas, el año, los géneros y las consolas, también de
PS2, PS3, GBA, NDS, 3DS, GameCube, Wii, Switch y Android. Es gratis. También da la nota media de prensa y usuarios que sale en la ficha
de cada juego y con la que el Copilot ordena sus recomendaciones. En las fichas guardadas antes de tener la nota,
pulsa **Actualizar todo** en la ficha o **Buscar fichas** en Ajustes para traerla.

Los **deseados** también usan la ficha (con TMDB en series y películas): se busca sola al abrir uno, al pulsar
**Sincronizar deseados** (o **Actualizar dónde verlo**) y al ordenar por nota. Los que no aparecen con el mismo nombre
no se vuelven a buscar hasta pasado un mes; para esos, **Actualizar todo** en su ficha.

1. Necesitas una cuenta de Twitch con la verificación en dos pasos activada
   (<https://www.twitch.tv/settings/security>).
2. Crea una aplicación en <https://dev.twitch.tv/console/apps/create>:
   - **Nombre:** el que quieras, por ejemplo `biblioteca-juegos-mario` (tiene que ser único en Twitch).
   - **URL de redireccionamiento de OAuth:** `http://localhost`
   - **Categoría:** Application Integration
   - **Tipo de cliente:** Confidential
3. Abre la aplicación creada, copia el **Client ID** y pulsa **Nuevo secreto** para obtener el **Client Secret**.
4. En la app, ve a **Ajustes (⚙) → Fichas y portadas**, pega los dos valores y pulsa
   **Guardar y comprobar**. Si algo está mal, la app lo dice en ese momento.

El secreto solo se muestra una vez en Twitch. Si lo pierdes, genera otro y vuelve a guardarlo en la app.

## 3b. Conectar TMDB

TMDB es la base de datos de cine y series. De ahí salen el póster, el año, los géneros, la sinopsis en español,
la **nota media de los usuarios** (sobre 10; solo si la han votado al menos 5 personas) y **dónde ver** cada título en
España (suscripción, gratis, alquiler o compra; datos de JustWatch).

Dónde verlo se consulta solo al añadir una serie o película, al importar el Excel (para lo nuevo) y al buscar su ficha.
Como los catálogos cambian, en Series y Películas hay un botón **Actualizar dónde verlo** que lo refresca todo, y otro
icono de **Actualizar todo** en la esquina de la ficha de cada título. La biblioteca se puede filtrar por servicio ("En Netflix"…).
Las tarjetas muestran dónde verlo en todas las series y películas, también en las ya vistas (en esas solo si hay
datos).

Con TMDB también se sabe si una serie tiene una **temporada nueva anunciada** («✦ T4 · 5 mar 2027» en la tarjeta y en la
ficha). Se mira al pulsar Actualizar dónde verlo, al actualizar la ficha y, en segundo plano, una vez por semana en
todas las series salvo las abandonadas. Sin TMDB, lo intenta la búsqueda web al actualizar la ficha.

TMDB no siempre crea la temporada nueva en cuanto se anuncia, sobre todo en el anime (a veces junta varias en una,
como DAN DA DAN). Si TMDB no anuncia nada de una serie que sigue en emisión y está al día de lo emitido, la app mira primero las temporadas de IMDb (si ya has leído su fichero
para comparar temporadas): IMDb suele crear la temporada nueva con capítulos de relleno en cuanto se anuncia, aunque
sin fecha. Si IMDb tampoco la tiene, la busca en la web: al pulsar Actualizar todo en su ficha (como mucho dos veces
al día) y, en segundo plano, dos series en cada comprobación y cada serie como mucho cada dos semanas. En la ficha
pone «(según IMDb)» o «(según una búsqueda web)». Lo que diga TMDB, o la fecha que pongas tú, manda.

De lo que está por estrenarse, «Próximos lanzamientos» del panel de inicio dice **en qué plataforma** sale cada serie y si
cada película tiene **estreno en cines en España**. Se mira solo en segundo plano, como mucho una vez al día por título, y
al actualizar la ficha. Si nadie la ofrece todavía en España, sale quién produce la serie («Original de HBO»). Las fechas de
cine las ponen los usuarios de TMDB: hasta que alguien añade la de España, sale «sin confirmar».

1. Crea una cuenta gratuita en <https://www.themoviedb.org/signup>.
2. Ve a <https://www.themoviedb.org/settings/api> y pide una clave de tipo **Developer** (uso personal). Te pedirá una
   descripción corta y una web: vale cualquier texto y `http://localhost`.
3. Copia la **API Key** (o el **API Read Access Token**, la app acepta los dos).
4. En la app, ve a **Ajustes (⚙) → Fichas y pósters de series y películas**, pégala y pulsa
   **Guardar y comprobar**.

### Temporadas de IMDb

IMDb y TMDB no siempre reparten igual los capítulos (La casa de papel tiene 5 temporadas en IMDb y 3 en TMDB). En
**Ajustes → Temporadas de las series**, pulsa **Comparar temporadas**: salen solo las series en las que no coinciden, con
cómo quedaría lo que ya tienes apuntado. Elige IMDb o TMDB en cada una (o déjala para más tarde) y pulsa **Guardar**.

- Hasta que elijas, cada serie sigue como está. Antes de guardar se hace una copia de seguridad.
- Por dónde vas, los años de cada temporada y las fechas puestas a mano pasan a la nueva numeración. Las temporadas que
  nombra tu Excel no se mueven. Si vuelves a la fuente anterior sin haber tocado nada, queda exactamente como estaba.
- Las fechas, lo ya emitido y las temporadas anunciadas siguen saliendo de TMDB.
- La primera vez baja el fichero público de capítulos de IMDb (unos 56 MB). Solo se renueva, una vez por semana, si alguna
  serie usa IMDb. Se lee en tu PC: a IMDb no se le envía qué series tienes.

### Nota de IMDb y reseñas de Steam

No hay que configurar nada más:

- **Series y películas:** con TMDB conectado, la nota pasa a ser la de **IMDb**, que tiene más votos. Si un título no
  está en IMDb, se queda la de TMDB. La app baja una vez por semana el
  [fichero público de notas de IMDb](https://developer.imdb.com/non-commercial-datasets/) (un solo fichero para todos los
  títulos) y busca los tuyos en tu PC: a IMDb no se le envía qué tienes. IMDb solo permite usarlo de forma **personal y
  no comercial**. Information courtesy of IMDb (https://www.imdb.com). Used with permission.
- **Juegos:** la ficha enseña, junto a la nota de IGDB, el **% de reseñas positivas de Steam** y cuántas hay. Sale en los
  juegos de Steam y, con IGDB conectado, en los de otras tiendas y consolas que también estén en Steam. Se lee una vez al
  mes. El orden y el filtro por nota siguen con la de IGDB (un 95 % de positivas no es un 9,5), y para ordenar por
  Steam está **Orden → Valoración en Steam**: a igual porcentaje va antes el que tiene más reseñas, y los juegos que no
  están en Steam quedan al final.

La app lo pone al día sola en segundo plano, si tienes activada la sincronización automática, y también al pulsar
**Actualizar todo** en una ficha o al pulsar **Revisar todo** en Ajustes.

## 3c. Precios con gg.deals (opcional)

1. Entra en [gg.deals](https://gg.deals/), inicia sesión y genera tu clave de API en **Ajustes** (https://gg.deals/settings/). Es gratis.
2. En la app: ⚙ → **Precios (gg.deals)** → pega la clave → **Guardar y comprobar**.
3. En **Deseados** cada juego de PC muestra lo más barato ahora en tienda oficial y en keyshop. Al pasar el ratón ves el mínimo histórico, y al pulsar se abre la ficha de gg.deals.
4. **Sincronizar deseados** actualiza también los precios. Los juegos de PC que no están en Steam llevan un **!** en la esquina.

Solo se envían a gg.deals los juegos de PC de tu lista de deseados. Límite: 100 juegos por minuto y 1.000 por hora; si tienes más de 100, la actualización tarda un minuto más por cada 100.

## 4. Importar tu Excel

En **Ajustes (⚙) → Importar desde Excel**, pulsa **Elegir fichero .xlsx**. Antes de guardar nada verás
una vista previa con todos los juegos y los avisos.

Formato que entiende:
- Solo las hojas cuyo nombre es un año (2019, 2020…). Las demás (TIERS, LIVE…) se ignoran.
- Juegos: columna A el nombre, B las horas jugadas ese año, C las notas.
- Películas, series y animes: se localizan por la cabecera de la fila 1 (PELIS, SERIES, ANIMES / DIBUS). La columna
  de al lado se guarda como nota (plataforma, episodios…).
- Los animes entran como series con la etiqueta "anime". La temporada del final del nombre ("Community S2-S4") se
  quita para juntar todas las temporadas en una sola serie, y cada una queda con el año de su
  hoja en la línea de tiempo de la ficha (si la serie está en curso o abandonada, la última no cuenta como vista).
- Las películas sin color cuentan como vistas ese año, salvo en hojas de años futuros, que son pendientes.
- El color de fondo del nombre es el estado:

| Color | Estado |
|---|---|
| Verde | Completado (y el año de la hoja pasa a ser el año de completado) |
| Amarillo | En curso |
| Naranja | Abandonado |
| Azul claro | Marca «Sin final»; el estado se queda como estaba |
| Sin color | Pendiente |

- Si la nota dice "PLATINO" o "AL 100%", el juego queda como "Completado al 100%".
- Si un juego sale en varios años, se suman las horas y manda el estado del último año.
- Horas raras: "61,2" se lee como 61,2; "55-65" como 60; "20(?)" como 20; si Excel convirtió "5.10" en fecha, se
  recupera como 5,1.

Da igual el orden: si importas el Excel antes de conectar Steam, al sincronizar los juegos se enlazan solos. Las horas
de Steam mandan sobre las del Excel cuando la tienda tiene horas. Volver a importar sobrescribe estado, año y notas
con lo que diga el Excel; las etiquetas no se tocan, y los años (también los de cada temporada) se suman a los que ya tuvieras.

### Actualizar juegos y temporadas vistas

En la misma sección, **Actualizar juegos y temporadas vistas → Elegir Excel y revisar** pone al día de golpe lo que ya
tienes en la biblioteca. No cambia las notas ni añade títulos, y de paso actualiza los años de **Overview**. Solo
cuentan las casillas con color de fondo: las que no tienen color (o están en blanco) se ignoran. Antes de guardar ves
cómo está y cómo quedará cada título, y la app hace una copia de seguridad.

**Juegos**

- El estado es el del color del último año en que aparece, y los años de las hojas en verde se suman a los que ya tuviera en su ficha.
- Un verde sin nota no quita un «Completado al 100%» que ya tuvieras.
- Las horas son la suma de todos los años. Solo se ponen si ninguna tienda las da y son más que las que ya tenías.
- Si en la app puedes ir por delante del Excel (lo terminaste, lo dejaste o lo pausaste, o lo completaste en un año
  posterior), sale en **por revisar** sin marcar.
- Si el nombre no coincide con ningún juego tuyo, eliges a cuál corresponde o lo dejas sin actualizar.

**Series y animes**

- Se apunta el año en que viste cada temporada. El estado no cambia; si ibas por detrás de una temporada ya vista,
  adelanta por dónde vas.
- En amarillo o naranja, la última temporada de la casilla no cuenta porque no la terminaste: «House S4-S5» en amarillo
  apunta solo la S4.
- Si la casilla no dice la temporada, se deduce cuando no hay duda: «Lupin» en 2022 y «Lupin S3» en 2023 son la T1 y la
  T2 en 2022; si la serie tiene una sola temporada, es la T1. Si no, sale en **por revisar** para que la elijas.
- Si el nombre no coincide con ninguna serie tuya, eliges a cuál corresponde o la dejas sin actualizar.
- En las temporadas que dice el Excel mandan sus años. Para sumarlos a los que ya tuvieras, marca **Conservar también
  los años que ya tuvieran esas temporadas**.

### Los años en «Overview»

La pestaña **📊 Overview** enseña lo que jugaste y viste cada año. La primera vez pulsa **Leer años del Excel** y elige
tu fichero: guarda el color y las temporadas de cada casilla con color, y en la ficha de cada juego y peli apunta los años
en que los terminaste. No cambia estados, notas ni horas, y no añade títulos; si alguno del Excel no está en tu
biblioteca, te lo dice. Puedes repetirlo cuando actualices el Excel: los años que hayas quitado a mano no vuelven.
Importar el Excel entero también lo guarda, y ese sí pone de nuevo el último año terminado.

Si marcas una serie como **abandonada**, la temporada que dejaste a medias sale en su propia fila como abandonada, aparte
de las que terminaste: «T1 a T3» terminadas y «T4» abandonada. Va en el año de esa temporada si lo has apuntado en la
ficha; si no, en el de la última que viste. Si el último capítulo que viste es un final de temporada, no queda nada a
medias y esa temporada sale como terminada.

Encima de los años está **Próximamente**, con lo que aún no ha salido de tu biblioteca y tus deseados, y las temporadas
nuevas anunciadas. Se rellena sola: si falta la fecha de algo, ponla en su ficha con **Poner fecha**.

## 5. Buscar fichas y portadas

Arriba a la izquierda eliges la categoría: **Juegos**, **Series** o **Películas**. Cada una tiene su biblioteca y sus
deseados, con los mismos filtros, estados y etiquetas. Con **Añadir** puedes meter a mano lo que no esté en el
Excel ni en ninguna tienda; lo añadido a mano se puede quitar desde su ficha.


- Series y películas: con TMDB conectado, pulsa **Buscar fichas de series** o **de películas** (también lo hace
  **Actualizar todo**). Se comparan el nombre en español, en inglés y el original. Las que no coinciden con ninguno
  quedan pendientes de elegir (ver abajo) con las 3 fichas más parecidas.
- Juegos: con IGDB conectado, pulsa **Buscar fichas de juegos que faltan**. Los de Steam se buscan por su número y el
  resto por su nombre (con el buscador de IGDB y, si no sale, por su nombre exacto), también en otros idiomas y sin la edición («Deluxe Edition», «GOTY»…) ni la plataforma.
- **Todo de una vez**: **Ajustes → Revisar fichas y notas → Revisar todo** repasa juegos, series y películas, también los
  deseados. Pone las fichas y las notas que faltan y señala las fichas que parecen de otro título. En juegos agrupa las
  consultas (10 búsquedas, 100 números de Steam o 500 notas en cada una); TMDB obliga a ir de una en una. Lo ya revisado
  no se repite y lo que no se encuentra se vuelve a probar pasado un mes.
  Mientras trabaja ves la categoría, el paso y cuántos títulos lleva; al cambiar de pantalla, se sigue viendo arriba.
- **Pendientes de elegir ficha**, en esa misma sección y dentro de la ficha de cada título («¿Es alguna de estas?»):
  elige la buena con un clic, o pulsa **No es ninguna** (o **La que tiene está bien**) y no se vuelve a proponer.
- Si tampoco está ahí, abre el título en la biblioteca y pulsa **Elegir ficha a mano**: puedes cambiar el texto de
  búsqueda (en inglés suele ir mejor) y elegir el resultado correcto.
- Sin IGDB, **Buscar portadas en Steam** encuentra portadas solo de juegos que existen en PC.

## 6. Chat del backlog con Ollama

El **✨ Copilot**, el chat de la app, te ayuda a elegir a qué jugar (o qué ver). Lo responde un modelo abierto (Qwen) que corre
en tu PC con [Ollama](https://ollama.com): es gratis y no envía nada a internet. El modelo recibe tus pendientes, los 40
juegos a los que más has jugado, con sus géneros, etiquetas y notas, para conocer tus gustos, y la lista de lo que ya
tienes en curso, en pausa, completado o abandonado, que nunca te recomienda. También puede proponerte juegos que aún no tienes.

1. Descarga Ollama para Windows desde <https://ollama.com/download> e instálalo. Se queda abierto en la bandeja del
   sistema y escucha en `http://localhost:11434`.
2. En la app, ve a **Ajustes (⚙) → Inteligencia artificial** y pulsa **Descargar modelo**. Son varios GB, así que
   tarda unos minutos. También puedes hacerlo desde una terminal con `ollama pull qwen3.5:9b`.
3. Abre el **Copilot** (Ctrl+K) y pregunta, por ejemplo, "Tengo un par de horas esta tarde, ¿a qué juego?".

Las conversaciones se guardan en la base de datos de la app, en tu PC: siguen ahí al cerrar y volver a abrir, y la
respuesta no se pierde aunque cambies de pestaña mientras piensa. Hay una sola conversación para toda la app. **Empezar de cero** abre una conversación nueva y
deja la anterior en **Anteriores**, desde donde puedes volver a ella o borrarla (🗑); ahí están también las de los chats
de versiones anteriores. Al modelo solo se le mandan los últimos 8 mensajes, para no gastar de más; en pantalla ves la conversación entera.

El modelo por defecto es `qwen3.5:9b`, que va bien con una gráfica de 8 GB o con 16 GB de RAM. Si tu PC va justo,
escribe `qwen3.5:4b` en **Modelo**, guarda y descárgalo. Puedes usar cualquier otro modelo que tengas en Ollama.
La primera respuesta tarda más porque Ollama tiene que cargar el modelo en memoria.

### Dónde ver series y películas con el modelo local

El mismo modelo puede averiguar dónde ver tus películas pendientes y tus series pendientes o en curso. Hace una
búsqueda web rápida con la búsqueda de Ollama y resume los resultados en suscripción, gratis, alquiler y compra.

1. Crea una cuenta gratuita en <https://ollama.com> y genera una clave en <https://ollama.com/settings/keys>.
2. Pégala en **Ajustes → Chat del backlog → Clave de búsqueda web de Ollama** y pulsa **Guardar y comprobar**.

Se usa al añadir una serie o película, al importar el Excel y con **Actualizar dónde verlo**, siempre que no haya
TMDB o el título no tenga ficha de TMDB. Si tienes las dos cosas, TMDB manda porque sus datos son exactos. Solo se
envía a ollama.com el título que se busca. Al ser un resumen de una búsqueda, puede equivocarse: la ficha enlaza
al resultado para comprobarlo.

### Tráileres y fechas de salida

Con la misma clave de búsqueda web, el modelo local busca el tráiler en YouTube y la fecha de salida (o de estreno)
de juegos, series y películas. El tráiler se elige en este orden:

1. El que hayas pegado tú con **Editar** o con el asistente: **Actualizar todo** ya no lo cambia. Si lo borras, se
   vuelve a buscar.
2. El oficial de la ficha: el tráiler de lanzamiento de IGDB en juegos (nunca uno de un DLC o una actualización) y el
   de TMDB en series y películas (en español si lo hay, si no en inglés). Este paso no necesita el modelo de IA.
3. El que encuentre la búsqueda web, con el nombre oficial de la ficha. Solo vale un vídeo cuyo título en YouTube sea
   de ese juego, serie o película: se descartan secuelas («Hades II» para «Hades»), versiones de otra época («Dune»
   de 1984 para la de 2021), reacciones, reseñas y vídeos de otros títulos. Si ninguno vale, se queda el que hubiera.

- En la ficha de cualquier juego, serie o película, **Actualizar todo** (el icono con dos flechas de la esquina) busca de una vez la ficha y la portada
  (si no las tiene), dónde verlo (series y películas), el tráiler y la fecha de salida. Cada parte va por su lado:
  si una falla, las demás se guardan, y en la ficha se ve qué se ha conseguido y qué no.
- Para varias a la vez: en la biblioteca, **Seleccionar**, marca las tarjetas y pulsa **Actualizar** en la barra de
  abajo. Hace lo mismo con cada una (de 3 en 3) y al final avisa de las que no encontraron ficha clara. La app no
  pasa de 4 peticiones por segundo a IGDB (unos 100 juegos en un minuto o dos) ni de 20 a TMDB. En masa no se busca
  el tráiler en la web, que gastaría la cuota diaria de Gemini: se usa el oficial de la ficha. Por lo mismo, en
  series y películas sin ficha de TMDB no se buscan dónde verlo ni los capítulos (búscalos desde su ficha). **Parar** deja
  guardado lo que ya se haya actualizado.
- La miniatura del tráiler abre el visor (Esc para cerrar); **Abrir en YouTube** lo abre en el navegador.
- En los juegos con ficha de IGDB salen también los vídeos de esa ficha (tráileres primero, luego gameplays y
  demás). Si hay más de uno se ven en carrusel: flechas a los lados, puntos debajo, y en el visor ← y → pasan de
  vídeo. No hace falta el modelo de IA. Para fichas elegidas antes de esta versión, pulsa **Actualizar todo**.
- La fecha de salida sale en todas las tarjetas y fichas. Si la ficha de IGDB o TMDB tiene la fecha exacta, manda
  sobre la de la búsqueda; si solo tiene el año, se usa el año.
- ¿Falta la fecha o está mal? En la ficha, **Poner fecha** (o ✎ junto a la que haya) deja escribir día, mes y año; si
  no sabes el día o el mes, déjalos en «No se sabe». En las series puedes poner también la de la **próxima temporada**,
  en «Tu progreso». La fecha que pones tú manda siempre y **Actualizar todo** no la cambia: si la app encuentra otra, la
  verás debajo con **Usar esa**. Solo si la suya dice lo mismo con más detalle (pusiste «2027» y ya se sabe el día) se
  usa sola.
- Las fechas futuras se resaltan ("Sale en marzo de 2027", "Se estrena el …").

### Qué puede hacer el Copilot

El **Copilot** es una ventana que flota abajo a la derecha, sobre cualquier pantalla; **Ctrl+K** la abre y la cierra y
**Esc** la minimiza. Arriba, el reloj abre las conversaciones anteriores y el **+** empieza de cero.
Con la **flecha arriba** recuperas tus mensajes de esa conversación para repetirlos o cambiarlos, y con la **flecha abajo**
vuelves a lo que estabas escribiendo.
Al pulsar en el resto de la app se encoge a una **tira** con la última respuesta y el campo para seguir escribiendo, al
lado de la ficha que tengas abierta. Pulsa la respuesta para volver a la conversación, o la **✕** para dejar solo el botón.
Para mover el chat, arrástralo por arriba; para cambiar su tamaño, tira del borde de arriba o del izquierdo. Recuerda cómo
lo dejaste, y con **doble clic** en su cabecera vuelve a su sitio.
Minimizado es un botón redondo en la misma esquina: su aro gira mientras piensa y al lado sale la respuesta. Es el
mismo en toda la app: puedes hablarle de una serie mientras miras juegos, o de varias cosas a la vez («he visto Dune y me
he pasado Celeste»). La categoría la saca de lo que escribes; si no queda claro (un título que es juego y serie), se fija
en la pantalla en la que estás. Cada cambio sale en una tarjeta con su portada y su categoría. Guarda la conversación, así que
puedes seguir el hilo: «recomiéndame algo como Hades» y luego «apunta el segundo». Escribe lo que quieras y él lo convierte en
acciones o te contesta:

- **Añadir:** "añade Celeste, terminado en 2024 al 100% en Switch, 30 h". Crea el título con esos datos y busca
  solo la ficha, la portada, dónde verlo, el tráiler y la fecha de salida. Si no dices el estado, lo saca de lo que
  cuentas: con año de terminado o «me lo pasé», completado; con capítulo u horas, en curso; sin nada, pendiente.
  En Juegos es la forma de añadir a mano. Si la IA no contesta, "añade Celeste" o "apunta la serie Dark" funcionan
  igual, sin más detalles, y te lo confirma antes.
- **Deseados:** "añade Metroid Prime 4 a deseados en Switch" o "quita Elden Ring de deseados" (te lo confirma antes).
  Para guardar también la tienda o el enlace, usa **Añadir a deseados**. Pregúntale "¿cuál me pillo?" o "tengo 20 €" y
  mira precios, rebajas y si ya ha salido.
- **Lo que has visto:** "he visto Dune", "anoche vi Akira", "terminé Andor el año pasado". La marca como vista o
  terminada y pone el año en que la viste, estuviera pendiente, en curso o sin apuntar. Si no dices cuándo, pone el año
  actual, salvo que ya tuviera uno guardado; si dices que fue hace mucho, deja el año vacío. Con los juegos, igual, y
  guarda también la consola: "he jugado a Okami en la PS2 en 2008".
- **Temporadas sueltas:** "vi la segunda de The Bear el año pasado", "vi de la 1 a la 3 de Lost en 2015". Apunta esas
  temporadas en su año y adelanta tu progreso si ibas por detrás, sin reabrir una serie ya terminada.
- **Cambiar:** "pon Hades II en pausa", "voy por el capítulo 5 de Severance", "añade la etiqueta roguelike a Balatro".
- **Borrar y fusionar**, solo si lo pides expresamente: "borra Tetris", "fusiona Silksong con Hollow Knight:
  Silksong". Antes de hacerlo enseña qué va a pasar y espera a que pulses **Borrar** o **Fusionar** (**Sí, hazlo** si son varios cambios). Solo se borran títulos
  añadidos a mano o del Excel; los de una tienda volverían al sincronizar. Al fusionar se queda el de la tienda y
  recibe estado, año, notas, horas y etiquetas del otro.

- **Preguntar:** "tengo un par de horas, ¿a qué juego?", "¿qué tengo en pausa?". Contesta con tus pendientes y, si
  encaja mejor, con títulos que aún no tienes; nunca con lo que ya está en curso, en pausa, completado o abandonado.
- **Recomendar:** "recomiéndame algo como Fargo". Siempre son 5: dos con más de 85 de nota media entre prensa y
  usuarios, dos con más de 78 y, al final, una 💎 menos conocida con más de 68 (en juegos, con la nota real de IGDB).
  Lo que pides manda: "no, quiero rol en primera persona" cambia la búsqueda entera, y como mucho una es de tus
  pendientes. Mezcla épocas: como mucho dos de antes de 2010, dos de 2010 a 2018 o dos de 2019 en adelante. De lo que aún no tienes te dice siempre dónde verlo o jugarlo, si está en curso o terminado y si está en
  tu idioma o con subtítulos; el idioma se elige en **Ajustes → Recomendaciones**. Cada una lleva su portada y, si lo
  tiene, un enlace **▶ Ver tráiler** (hace falta IGDB para los juegos y TMDB para series y películas). Con **＋ Apuntar**
  lo añades como pendiente, también desde las respuestas del chat; es un elemento tuyo y sincronizar las tiendas no lo
  borra (si luego lo compras, se junta con el de la tienda conservando tu estado).

Añadir y cambiar se aplican directamente y se ve el resultado de cada acción.

### Usar Google Gemini en vez de Ollama

Si no quieres instalar Ollama, la app puede usar Gemini, el modelo de Google en la nube, con su plan gratuito.

1. Crea una clave gratis en <https://aistudio.google.com/apikey> con tu cuenta de Google.
2. En **Ajustes (⚙) → Inteligencia artificial**, elige **Google Gemini (nube, gratis)**.
3. Pega la clave y pulsa **Guardar y comprobar**. Se carga la lista de modelos de tu clave.
4. En **Versión del modelo** elige cuál usar. Los **Flash-Lite** son los recomendados: tienen más peticiones gratis al día.

- Gemini busca en Google por su cuenta: dónde ver, tráileres y early access funcionan sin la clave de búsqueda de Ollama.
- Se envían a Google tus mensajes y, para el Copilot, la lista de títulos de tu biblioteca y tus deseados
  (al preguntarle, también estados, horas, etiquetas y notas). La base de datos
  sigue solo en tu PC. En la UE, Google no usa estos datos para entrenar.
- Si un día se agota el cupo gratuito, la app lo dice: prueba otro modelo o vuelve a Ollama con el mismo selector.

#### Ver cuánto cupo gratuito llevas

Debajo de la clave, **Tu uso del plan gratuito hoy** muestra las peticiones del modelo elegido, las del último minuto,
las búsquedas en Google y el texto procesado, y a qué hora se renueva el cupo (medianoche en California: las 9:00 en
España casi todo el año).

- Google no da por su API cuánto cupo queda, así que la app cuenta lo que pide ella misma. Cuando Google rechaza una
  petición por cuota, dice el límite (por ejemplo, 20 peticiones al día) y la app lo apunta: desde entonces verás
  «312 de 1000» con una barra.
- A veces Google rechaza una petición **sin decir qué límite** aunque te quede cupo: pasa cuando sus servidores
  gratuitos están saturados o con las **búsquedas en Google** (dónde ver, tráileres, capítulos), que tienen su propio
  cupo aparte. La app espera y la repite; para capítulos, tráileres y recomendaciones, si la búsqueda sigue fallando,
  pregunta sin buscar. Estas rechazadas salen en Ajustes y no gastan cupo.
- Si usas la misma clave en otro programa, la cifra exacta está en **Ver mi cuota en Google AI Studio**
  (<https://aistudio.google.com/rate-limit>).

### Early access y filtros

Al pulsar **Actualizar todo** en un juego, la app comprueba si sigue en early access (acceso anticipado). Para los de
Steam lo mira en la tienda; para el resto, lo busca el modelo. Un juego en early access cuenta como **no salido**
hasta su versión 1.0. En las tarjetas, los juegos que ya salieron no muestran la fecha, y los que siguen en early
access llevan la etiqueta **Early access** sobre la portada (con la fecha de la 1.0 debajo, si se sabe).
También la llevan los deseados en oferta del panel de Inicio,
y los que aún no han salido llevan ahí la misma franja con su fecha de lanzamiento que en Deseados.

Los juegos de tu **biblioteca de Steam** se miran solos al sincronizar Steam, como mucho 120 cada vez y primero los
que nunca se han mirado. Los que siguen en early access se vuelven a mirar una vez al día (por si ya salió la 1.0), los
que la tienda no tiene, una vez a la semana, y los que ya tienen versión completa, nunca. Si un juego está en varias
tiendas, vale lo que diga Steam.

En **Deseados** no hace falta ir uno a uno: al pulsar **Sincronizar deseados** (o al sincronizar Steam), los juegos
sin fecha, con la salida pendiente o en early access se completan solos:

- Los de Steam toman de la tienda la fecha de salida («Sale el 17 de marzo de 2027», «en marzo de 2027» o «en 2027»)
  y si siguen en early access.
- Para la **fecha de la 1.0** de un early access, y para los deseados que no son de Steam, la busca el modelo en la web.
  Hace falta la búsqueda configurada (Gemini, o Ollama con su clave de búsqueda); se buscan hasta 10 por sincronización.
- Cada deseado se vuelve a mirar como mucho una vez al día.

Los filtros de plataforma, consola, servicio y estado (y el de fuentes en deseados) son listas de
casillas que empiezan con todo marcado: desmarca lo que no quieras ver. **Marcar todo** vuelve a marcarlo todo (y
si ya lo está, lo desmarca), y el enlace **solo** que aparece al pasar el ratón deja marcada una única opción. El
botón muestra cuántas siguen marcadas («3/7») cuando falta alguna.

El desplegable **Más filtros** de juegos y deseados tiene **Ya a la venta**, **Early access** y **Aún no disponible**.
En juegos tiene además **Instalados**.

### Favoritos de Pendientes

En **Juegos → Pendientes**, pasa el ratón por una tarjeta y pulsa el **marcador** de la esquina de la portada para
añadirla a Favoritos (otra vez para quitarla). El botón **Favoritos**, junto a la búsqueda, enseña solo los marcados
y se combina con el resto de filtros. También se añaden desde la ficha, o varios a la vez con **Seleccionar**. Un juego
que deja de estar pendiente sale de esa lista; si vuelve a Pendientes, sigue marcado.

### Jugar a los juegos instalados

La app mira qué juegos de **Steam** y **Epic** tienen instalados sus launchers en este equipo, sin conexión a internet:
las bibliotecas de Steam (`steamapps`, en todos los discos que tengas añadidos) y la lista de instalados de Epic
(`C:\ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat`). Se vuelve a mirar cada vez que vuelves a la app.

- En los instalados aparece **▶ Jugar** al pasar el ratón por la tarjeta (en la Biblioteca y en «Jugando ahora» del
  inicio) y en la ficha. Abre el juego con su launcher, que se encarga de actualizarlo y de la nube de partidas.
- Los juegos con la marca **Sin final** (casilla al lado del estado, en la ficha) salen en «Jugando ahora» mientras
  estén instalados, salvo que los tengas pendientes, en pausa o abandonados.
- Si un juego de Steam no está instalado, la ficha muestra **Instalar con Steam**, que abre el diálogo de instalación.
- Hace falta tener el juego sincronizado desde esa tienda (un juego solo del Excel no sabe qué id tiene en Steam).

### Horas al día sin pulsar Sincronizar

En **Ajustes → La app → Horas al día** hay dos casillas, encendidas por defecto:

- **Cada 6 horas**: cada tienda conectada (Steam, Epic, PlayStation, Xbox, Nintendo, EA, Ubisoft, GOG y Battle.net) se sincroniza sola si han pasado
  6 horas desde la última vez. Se mira al abrir la app y cada 15 minutos, también con la app minimizada o en segundo
  plano junto al reloj. Si una tienda falla (sin red, sesión caducada), se vuelve a probar a las 6 horas; el error se
  ve al pulsar Sincronizar a mano.
- **Al cerrar un juego del PC**: la app mira cada 15 segundos qué juegos de Steam o Epic instalados están abiertos
  (algún programa en marcha dentro de su carpeta). Al cerrarlo, pide a la tienda solo las horas de ese juego (y en
  Steam, sus logros). La tienda tarda un poco en apuntar la partida, así que pregunta al minuto, a los 5 y a los 15
  minutos, y avisa con un mensaje: «Hades: +1,2 h jugadas (28,3 h en total)».

Las consolas no tienen forma de avisar de que se ha cerrado un juego: sus horas llegan con la sincronización de cada
6 horas.

### Avisos (campana 🔔)

La campana de arriba a la derecha junta lo que conviene saber. Se comprueba al abrir la app (a los pocos segundos) y
cada 6 horas, también con la app minimizada o en segundo plano, o al pulsar **Comprobar ahora** en la campana. Si la
app no está delante, sale además una notificación de Windows (si son varios, una sola con el resumen).

Al cerrar con la X la app **sigue en segundo plano** con su icono junto al reloj: clic para abrirla, clic derecho →
**Salir** para cerrarla del todo. Consume muy poco: no hace nada entre comprobación y comprobación.

Si vuelves **antes de 5 minutos**, la ventana está tal como la dejaste. Pasado ese tiempo se descarga de la memoria y,
al abrirla otra vez, tarda un poco más y empieza en Inicio, con el mismo tamaño y en el mismo sitio. Los avisos y la
sincronización siguen igual mientras tanto. Si el Copilot o una revisión están trabajando, o has dejado algo a medio
escribir, espera a que termines. Al minimizarla también gasta menos, sin descargarse.
Con la app delante, al cambiar de categoría o de pestaña suelta de la memoria las portadas que ya no se ven.

- **Estrenos**: el día que sale un deseado (juego, serie o película) o algo que tienes sin empezar. Hace falta la fecha
  completa (día, mes y año); las fechas de los deseados de juegos se rellenan solas una vez al día. Las que pones a
  mano también avisan, incluidas las de temporadas nuevas.
- **Capítulos nuevos** de las series que estás viendo, en pausa o al día. Necesita **TMDB** y que la serie tenga su
  ficha; la guía de capítulos se lee como mucho una vez al día por serie (antes si ya tocaba un capítulo anunciado).
- **Temporadas nuevas** de todas tus series salvo las abandonadas: cuando se anuncia una y cuando empieza (aunque se
  estrene con varios capítulos de golpe, sale como temporada nueva, no como capítulo nuevo). Va con el mismo interruptor
  que los capítulos.
- **Ofertas** de los juegos deseados de PC: cuando el mejor precio de gg.deals está al menos un **75 %** por debajo del
  precio normal (el porcentaje se cambia en Ajustes → Avisos). El precio normal es el de Steam sin rebaja en los
  deseados de Steam y, en el resto, el más alto que se ha visto en tiendas oficiales. Cada precio avisa una sola vez y
  no avisa si ha subido. Necesita la clave de **gg.deals**; los precios se leen como mucho cada 12 horas.

Con los capítulos, la primera vez solo se apunta por dónde va cada serie, para no llenar la campana: avisa de lo que
salga a partir de ahí. Cada aviso sale una vez; **Borrar todos** los quita sin que vuelvan. En **Ajustes → Avisos**
se apaga cada tipo, la notificación de Windows y el segundo plano (entonces la X cierra la app).

### Corregir datos con el asistente

En el Copilot puedes decir qué está mal y lo corrige: «El nombre bueno es Hades II», «Silksong
salió el 4 de septiembre de 2025», «Hollow Knight Silksong ya no está en early access», «El tráiler de Hades es
https://youtu.be/…» o «La portada de Control es de otro juego». Si a un título le falta la ficha, basta con «Frieren no
muestra datos». En esos casos busca en IGDB (juegos) o TMDB (series y películas) fichas con un nombre igual o parecido
(también acortándolo, por si es un nombre de fan o con subtítulo) y te enseña hasta 6 con portada y año: eliges la buena
y actualiza portada, datos, tráiler y fecha; con **Ninguna es la buena** no toca nada. Sin IGDB o TMDB conectados, la
busca como antes con su nombre oficial y te dice cuál ha puesto. Si el nombre que tienes
no es el bueno, añade «busca el nombre correcto» («Atelier of Witch Craft» pasa a «Witch Hat Atelier»).

### Quitar elementos

En la ficha de cualquier título, **Quitar de la biblioteca**. En deseados, **Quitar** en la tarjeta.

- Los añadidos a mano se borran.
- Los de una tienda o del Excel se ocultan y no vuelven al sincronizar ni al reimportar.
- Se recuperan en **Ajustes → Elementos quitados**.

### Ordenar por última vez jugado

En la biblioteca de juegos, **Orden: última vez jugado**:

- Steam da la fecha exacta de la última partida.
- Epic no la da: la app apunta la fecha de la sincronización en la que suben las horas de un juego.
- Los juegos del Excel usan el año de la última hoja en la que aparecen, o el de completado si no hay otro. Para que
  todos tengan ese año, vuelve a importar el Excel una vez.

## Dónde se guardan tus datos

Todo está en `%APPDATA%\com.mgamarro.bibliotecajuegos\biblioteca.sqlite3`, con tus claves de Steam e IGDB. Para
empezar de cero, cierra la app y bórralo.

### Copias de seguridad

La app guarda copias sola en la carpeta `copias`, junto a la base:

- **Antes de cada actualización**, la primera vez que se abre la versión nueva y antes de que toque tus datos.
- **Una vez por semana**, mientras la app está abierta.

De cada tipo (actualización, semanal, a mano) se quedan las 5 más recientes. En **Ajustes → Copias de seguridad**
puedes hacer una copia al momento, abrir la carpeta o **Restaurar** cualquiera. Antes de restaurar, la app guarda
otra copia de cómo está todo ahora, por si te equivocas de copia. Las copias llevan tus claves, igual que la base:
no las compartas.

## Problemas frecuentes

| Problema | Solución |
|---|---|
| "Steam rechazó la clave API" | Revisa la clave en <https://steamcommunity.com/dev/apikey> y vuelve a guardarla. |
| "Steam no devolvió juegos" | Pon "Detalles de juegos" en Público en la privacidad de tu perfil. |
| La lista de deseados de Steam sale vacía | Revisa que tu lista de deseados no sea privada en la misma página de privacidad. |
| "IGDB rechazó el Client ID o el Client Secret" | Genera un secreto nuevo en Twitch y guárdalo otra vez. |
| "TMDB rechazó la clave" | Copia otra vez la API Key desde <https://www.themoviedb.org/settings/api>. |
| Un juego del Excel no se enlaza con Steam | Los nombres no coinciden. Cambia el nombre en el Excel y reimporta, o pon el estado en el juego de Steam. |
| Un juego no tiene portada | Ábrelo y usa "Buscar ficha y portada" con otro nombre. |
| "No encuentro Ollama" en el chat | Abre Ollama (icono de la llama en la bandeja) o reinstálalo; revisa la dirección en Ajustes. |
| El chat tarda mucho o va muy lento | Prueba un modelo más pequeño, como `qwen3.5:4b`. |
| El tráiler no se reproduce en el visor | Algunos vídeos no permiten verse insertados: usa "Abrir en YouTube". |
| "Ollama rechazó la clave de búsqueda" | Crea otra clave en <https://ollama.com/settings/keys> y guárdala de nuevo. |
