# Firma del código (SignPath)

La política pública está en la página de descarga (`web/firma.html`). Aquí se explica qué
falta para firmar SharkPaint.

## Estado

**Preparada y desactivada.** Las versiones de SharkPaint salen sin firmar, como las del
resto de la familia: Windows puede avisar («Windows protegió tu PC») la primera vez.

## Activarla, cuando SignPath Foundation apruebe el proyecto

Se sigue el mismo esquema que en SharkCut (ver su `docs/FIRMA.md`):

1. En SignPath, crear el proyecto enlazado al repositorio de GitHub con dos
   configuraciones de artefacto:

   `ejecutable` (la carpeta que se reparte):

   ```xml
   <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
     <zip-file>
       <pe-file path="SharkPaint.exe">
         <authenticode-sign/>
       </pe-file>
     </zip-file>
   </artifact-configuration>
   ```

   `instalador`:

   ```xml
   <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
     <zip-file>
       <pe-file-set>
         <include path="SharkPaint-*-Setup.exe"/>
         <for-each>
           <authenticode-sign/>
         </for-each>
       </pe-file-set>
     </zip-file>
   </artifact-configuration>
   ```

2. En GitHub, *Settings → Secrets and variables → Actions*: las variables
   `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` y `SIGNPATH_POLICY_SLUG`, y el
   secreto `SIGNPATH_API_TOKEN`.
3. En `.github/workflows/build.yml`, añadir los pasos de firma de SharkCut: firmar
   `SharkPaint.exe` antes de crear el instalador y el `.zip`, y firmar después el
   instalador. Solo con una etiqueta `vX.Y.Z` y solo si las variables existen.
4. En `web/firma.html`, cambiar el párrafo «Pendiente» por la atribución que pide SignPath
   Foundation, en español y en inglés. En `web/index.html` y en el README, quitar o
   suavizar el aviso de «Windows protegió tu PC».

## Límites conocidos

- El desinstalador que crea Inno Setup (`unins000.exe`) no se firma.
