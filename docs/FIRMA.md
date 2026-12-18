# Firmar el instalador con SignPath Foundation

Para que Windows no diga «editor desconocido», el instalador de cada versión publicada se firma con el certificado
gratuito de [SignPath Foundation](https://signpath.org) para proyectos de código abierto. La CI ya está preparada: en
cuanto existan los datos de SignPath en GitHub, cada versión de `main` se manda a firmar. Mientras no estén, todo
sigue como antes (instalador sin firmar).

## Requisitos de SignPath Foundation

Resumen de sus [condiciones](https://signpath.org/terms):

- Repositorio **público** con una **licencia de código abierto aprobada por la OSI** (MIT, Apache 2.0, GPL…) para todo
  el código, y sin partes propietarias.
- Proyecto mantenido y ya publicado en la forma que se firma (las Releases con el `-setup.exe`).
- Una sección «Code signing policy» en la página del proyecto y en la de descarga (ya está en el `README.md` y en las
  notas de cada versión firmada), con los papeles del equipo y la política de privacidad.
- Verificación en dos pasos (MFA) en GitHub y en SignPath para todo el equipo.
- Cada firma la aprueba una persona a mano.
- Nada de herramientas de *hacking* ni de software que recoja datos sin avisar.

## Lo que tienes que hacer tú

1. **Licencia**: añadir un fichero `LICENSE` con una licencia de código abierto (SignPath no acepta el proyecto sin
   ella).
2. **MFA**: activar la verificación en dos pasos en tu cuenta de GitHub si no la tienes.
3. **Solicitud**: rellenar el formulario de [signpath.org/apply](https://signpath.org/apply) con el repositorio
   `https://github.com/mgamarro97/biblioteca-juegos`. Revisan la solicitud a mano y puede tardar unos días.
4. **Instalar la app de GitHub de SignPath** en el repositorio (te lo indican al aprobar la solicitud; la necesita para
   comprobar que el instalador sale de esta CI).
5. En SignPath, cuando te den acceso:
   - Comprueba que el proyecto tiene enlazado el *trusted build system* «GitHub.com».
   - En la configuración de artefactos (*artifact configuration*) pon esta, que firma el `-setup.exe` que llega dentro
     del zip de GitHub:

     ```xml
     <?xml version="1.0" encoding="utf-8"?>
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file path="*-setup.exe" product-name="Media Tracker" max-matches="1">
           <authenticode-sign />
         </pe-file>
       </zip-file>
     </artifact-configuration>
     ```

   - Crea un token de API (usuario de CI con permiso de enviar solicitudes en la política `release-signing`).
6. En GitHub, en **Settings → Secrets and variables → Actions** del repositorio:
   - Secreto `SIGNPATH_API_TOKEN`: el token del paso anterior.
   - Variable `SIGNPATH_ORGANIZATION_ID`: el identificador de tu organización en SignPath.
   - Solo si en SignPath tienen otro nombre: variables `SIGNPATH_PROJECT_SLUG` (por defecto `biblioteca-juegos`),
     `SIGNPATH_POLICY_SLUG` (por defecto `release-signing`) y `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`.

## Cómo funciona cada versión

1. Al fusionar en `main`, la CI compila el instalador y lo manda a SignPath.
2. Te llega un aviso de SignPath: entra y **aprueba** la firma.
3. La CI espera hasta una hora. Si la apruebas a tiempo, publica el instalador firmado y lo dice en las notas de la
   versión. Si no, publica el instalador sin firmar (con un aviso en la ejecución) para que el botón de actualizar
   siga funcionando.

Al principio SmartScreen puede seguir avisando hasta que el certificado gane reputación con las descargas. El
`.exe` de la app que va dentro del instalador no se firma por separado: Windows comprueba el instalador al descargarlo.
