# Guía de configuración

Todo lo que hay que preparar para usar la Biblioteca de juegos, en el orden recomendado. Ninguna de estas claves sale
de tu ordenador: se guardan en la base de datos local de la app.

| Paso | Necesario para | Obligatorio |
|---|---|---|
| [1. Instalar la app](#1-instalar-la-app) | Todo | Sí |
| [2. Conectar Steam](#2-conectar-steam) | Biblioteca, horas y deseados de Steam | No |
| [3. Conectar IGDB](#3-conectar-igdb) | Portadas y fichas de juegos de consola | Muy recomendable |
| [3b. Conectar TMDB](#3b-conectar-tmdb) | Pósters y fichas de series y películas | Muy recomendable |
| [4. Importar tu Excel](#4-importar-tu-excel) | Historial de juegos, series y películas | No |
| [5. Buscar fichas y portadas](#5-buscar-fichas-y-portadas) | Portadas de los juegos del Excel | No |
| [6. Chat del backlog con Ollama](#6-chat-del-backlog-con-ollama) | Elegir a qué jugar, dónde ver series y películas, tráileres | No |

## 1. Instalar la app

**Opción A: instalador ya compilado (lo más fácil)**

1. Abre la pestaña [Actions](https://github.com/mgamarro97/biblioteca-juegos/actions) del repositorio.
2. Entra en la última ejecución en verde de "Compilar para Windows".
3. Abajo, en "Artifacts", descarga `instalador-windows` (un .zip).
4. Descomprímelo y ejecuta el `.exe` (o el `.msi`). Windows SmartScreen puede avisar porque el instalador no está
   firmado: pulsa "Más información" y "Ejecutar de todas formas".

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
3. En la app, ve a **Ajustes e importación → Steam**, pega la clave y el perfil y pulsa **Guardar**.
4. Pulsa **Sincronizar biblioteca y deseados**.

Si Steam no devuelve juegos o deseados, revisa la privacidad de tu perfil en
<https://steamcommunity.com/my/edit/settings>: "Detalles de juegos" debe estar en Público. Con la clave de tu propia
cuenta normalmente no hace falta, pero la lista de deseados sí lo necesita a veces.

## 3. Conectar IGDB

IGDB es la base de datos de juegos de Twitch. De ahí salen las portadas, el año, los géneros y las consolas, también de
PS2, PS3, GBA, NDS, 3DS y Switch. Es gratis.

1. Necesitas una cuenta de Twitch con la verificación en dos pasos activada
   (<https://www.twitch.tv/settings/security>).
2. Crea una aplicación en <https://dev.twitch.tv/console/apps/create>:
   - **Nombre:** el que quieras, por ejemplo `biblioteca-juegos-mario` (tiene que ser único en Twitch).
   - **URL de redireccionamiento de OAuth:** `http://localhost`
   - **Categoría:** Application Integration
   - **Tipo de cliente:** Confidential
3. Abre la aplicación creada, copia el **Client ID** y pulsa **Nuevo secreto** para obtener el **Client Secret**.
4. En la app, ve a **Ajustes e importación → Fichas y portadas**, pega los dos valores y pulsa
   **Guardar y comprobar**. Si algo está mal, la app lo dice en ese momento.

El secreto solo se muestra una vez en Twitch. Si lo pierdes, genera otro y vuelve a guardarlo en la app.

## 3b. Conectar TMDB

TMDB es la base de datos de cine y series. De ahí salen el póster, el año, los géneros, la sinopsis en español y
**dónde ver** cada título en España (suscripción, gratis, alquiler o compra; datos de JustWatch).

Dónde verlo se consulta solo al añadir una serie o película, al importar el Excel (para lo nuevo) y al buscar su ficha.
Como los catálogos cambian, en Series y Películas hay un botón **Actualizar dónde verlo** que lo refresca todo, y otro
**Actualizar** en la ficha de cada título. La biblioteca se puede filtrar por servicio ("En Netflix"…).

1. Crea una cuenta gratuita en <https://www.themoviedb.org/signup>.
2. Ve a <https://www.themoviedb.org/settings/api> y pide una clave de tipo **Developer** (uso personal). Te pedirá una
   descripción corta y una web: vale cualquier texto y `http://localhost`.
3. Copia la **API Key** (o el **API Read Access Token**, la app acepta los dos).
4. En la app, ve a **Ajustes e importación → Fichas y pósters de series y películas**, pégala y pulsa
   **Guardar y comprobar**.

## 4. Importar tu Excel

En **Ajustes e importación → Importar desde Excel**, pulsa **Elegir fichero .xlsx**. Antes de guardar nada verás
una vista previa con todos los juegos y los avisos.

Formato que entiende:
- Solo las hojas cuyo nombre es un año (2019, 2020…). Las demás (TIERS, LIVE…) se ignoran.
- Juegos: columna A el nombre, B las horas jugadas ese año, C las notas.
- Películas, series y animes: se localizan por la cabecera de la fila 1 (PELIS, SERIES, ANIMES / DIBUS). La columna
  de al lado se guarda como nota (plataforma, episodios…).
- Los animes entran como series con la etiqueta "anime". La temporada del final del nombre ("Community S2-S4") se
  quita para juntar todas las temporadas en una sola serie, y se guarda en las notas de ese año.
- Las películas sin color cuentan como vistas ese año, salvo en hojas de años futuros, que son pendientes.
- El color de fondo del nombre es el estado:

| Color | Estado |
|---|---|
| Verde | Completado (y el año de la hoja pasa a ser el año de completado) |
| Amarillo | En curso |
| Naranja | Abandonado |
| Azul claro | Juego como servicio |
| Sin color | Pendiente |

- Si la nota dice "PLATINO" o "AL 100%", el juego queda como "Completado al 100%".
- Si un juego sale en varios años, se suman las horas y manda el estado del último año.
- Horas raras: "61,2" se lee como 61,2; "55-65" como 60; "20(?)" como 20; si Excel convirtió "5.10" en fecha, se
  recupera como 5,1.

Da igual el orden: si importas el Excel antes de conectar Steam, al sincronizar los juegos se enlazan solos. Las horas
de Steam mandan sobre las del Excel cuando la tienda tiene horas. Volver a importar sobrescribe estado, año y notas
con lo que diga el Excel; las etiquetas no se tocan.

### Sincronizar el Excel desde Google Drive al abrir la app

En **Ajustes → Importar desde Excel → Sincronizar al abrir** puedes vincular tu Excel. Cada vez que abras la app,
lo lee y, si ha cambiado desde la última vez, lo vuelve a importar y busca fichas y dónde ver lo nuevo.

- **Con Google Drive para escritorio (recomendado, privado):** instala
  [Google Drive para escritorio](https://www.google.com/drive/download/), pulsa **Elegir fichero local** y elige el
  Excel dentro de tu unidad (por ejemplo `G:\Mi unidad\CSIS.xlsx`). Google Drive lo mantiene al día y la app lo lee
  como un fichero normal.
- **Con un enlace:** en drive.google.com, botón derecho sobre el fichero → **Compartir** → Acceso general:
  "Cualquier persona con el enlace" (Lector) → **Copiar enlace**, y pégalo en la app. Sirve para un .xlsx subido a
  Drive y para una hoja de cálculo de Google (se descarga como .xlsx, con sus colores). Ojo: quien tenga el enlace
  puede ver el fichero.

Pulsa **Vincular e importar**. **Sincronizar ahora** fuerza una importación y **Desvincular** la quita. Lo que diga
el Excel manda: si cambias el estado de un juego en la app y luego cambias el Excel, al abrir gana el Excel.

## 5. Buscar fichas y portadas

Arriba a la izquierda eliges la categoría: **Juegos**, **Series** o **Películas**. Cada una tiene su biblioteca y sus
deseados, con los mismos filtros, estados, notas y etiquetas. Con **Añadir** puedes meter a mano lo que no esté en el
Excel ni en ninguna tienda; lo añadido a mano se puede quitar desde su ficha.


- Series y películas: con TMDB conectado, pulsa **Buscar fichas de series** o **de películas**.
- Juegos: con IGDB conectado, pulsa **Buscar fichas de juegos que faltan**. Tarda unos minutos con 300 juegos (IGDB permite 4
  consultas por segundo). Solo guarda coincidencias exactas de nombre, también con nombres en otros idiomas.
- Para los que no encuentre, abre el juego en la biblioteca y pulsa **Buscar ficha y portada**: puedes cambiar el
  texto de búsqueda (en inglés suele ir mejor) y elegir el resultado correcto.
- Sin IGDB, **Buscar portadas en Steam** encuentra portadas solo de juegos que existen en PC.

## 6. Chat del backlog con Ollama

En **Juegos → Backlog** hay un chat que te ayuda a elegir a qué jugar. Lo responde un modelo abierto (Qwen) que corre
en tu PC con [Ollama](https://ollama.com): es gratis y no envía nada a internet. El modelo recibe la lista de tu
backlog y los 40 juegos a los que más has jugado, con sus géneros, etiquetas y notas, para conocer tus gustos.

1. Descarga Ollama para Windows desde <https://ollama.com/download> e instálalo. Se queda abierto en la bandeja del
   sistema y escucha en `http://localhost:11434`.
2. En la app, ve a **Ajustes e importación → Chat del backlog** y pulsa **Descargar modelo**. Son varios GB, así que
   tarda unos minutos. También puedes hacerlo desde una terminal con `ollama pull qwen3.5:9b`.
3. Abre **Backlog** y pregunta, por ejemplo, "Tengo un par de horas esta tarde, ¿a qué juego?".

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
de juegos, series y películas. El modelo solo elige entre los vídeos de YouTube que devuelve la búsqueda, así que no
se inventa enlaces, pero puede escoger uno que no sea el oficial: en la ficha puedes buscar otra vez o pegar tú el
enlace con **Editar**.

- En la ficha de cualquier juego, serie o película, **Actualizar todo** busca de una vez la ficha y la portada
  (si no las tiene), dónde verlo (series y películas), el tráiler y la fecha de salida. Cada parte va por su lado:
  si una falla, las demás se guardan, y debajo del botón se ve qué se ha conseguido y qué no. En Deseados, cada
  tarjeta tiene su botón **Actualizar**.
- La miniatura del tráiler abre el visor (Esc para cerrar); **Abrir en YouTube** lo abre en el navegador.
- La fecha de salida sale en todas las tarjetas y fichas. Si la ficha de IGDB o TMDB tiene la fecha exacta, manda
  sobre la de la búsqueda; si solo tiene el año, se usa el año.
- **Buscar tráileres** en Backlog (juegos), en la biblioteca de series y películas (lo pendiente) y en Deseados busca
  de una vez los que aún no se han buscado.
- Las fechas futuras se resaltan ("Sale en marzo de 2027", "Se estrena el …").

## Dónde se guardan tus datos

Todo está en `%APPDATA%\com.mgamarro.bibliotecajuegos\biblioteca.sqlite3`, con tus claves de Steam e IGDB. Para
hacer una copia de seguridad, cierra la app y copia ese fichero. Para empezar de cero, cierra la app y bórralo.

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
| "Lo descargado no es un Excel" | El enlace de Drive no es público: compártelo como "Cualquier persona con el enlace" o usa Google Drive para escritorio. |
| El tráiler no se reproduce en el visor | Algunos vídeos no permiten verse insertados: usa "Abrir en YouTube". |
| "Ollama rechazó la clave de búsqueda" | Crea otra clave en <https://ollama.com/settings/keys> y guárdala de nuevo. |
