# SharkPaint

Aplicación de dibujo y pintura digital de la familia de apps Shark de KyoSumiVT para
Windows: capas, pinceles sensibles a la presión del lápiz, máscaras y mezcla de color.
Gratuita y libre (GPL 3.0).

Las reglas comunes de la familia están en las skills **sharktools-familia** y
**sharktools-diseno**: mandan sobre este archivo. Si algo de aquí las contradice, se
corrige aquí.

## Stack
- Rust (edición 2021), interfaz con egui/eframe (wgpu). Un único `SharkPaint.exe`, sin
  navegador embebido.
- Solo se conecta a internet para buscar versiones nuevas de SharkPaint (ver
  «Actualización»). Sin cuentas ni telemetría.
- Pruebas: `cargo test`. El motor se prueba sin ventana (`tests/engine.rs`) y la
  actualización contra un servidor local (`tests/update.rs`).

## Arquitectura (src/)
- `engine/`: el motor de pintura, sin nada de interfaz (se usa como biblioteca en las
  pruebas y en `examples/`).
  - `layer.rs`: capas en mosaicos de 64 × 64, RGBA premultiplicado de 15 bits
    (`ONE = 1 << 15`), con copia al escribir; grupos y propiedades.
  - `document.rs`: el documento, el historial de deshacer y el compositor (`composite`).
    El fondo no es una capa: es un color (`paper`) que se puede ocultar (`paper_visible`);
    oculto, `render_picture_rgba8` da el dibujo con transparencia (lo que se exporta) y
    `render_view_rgba8` lo muestra sobre cuadros. En la lista de capas sale como la fila
    «Fondo».
  - `stroke.rs`, `brush.rs`: el trazo (suavizado, presión, mezcla de color) y los ajustes
    del pincel. `tips.rs` y `papers.rs`: puntas y papeles incluidos, hechos por código.
  - `groups.rs`: grupos de capas, también anidados, y las operaciones sobre varias capas
    (agrupar, mover, duplicar, combinar, eliminar). La regla que lo sostiene todo: las
    capas de un grupo están juntas en la pila.
  - `tools.rs` (relleno, difuminar, mover, transformar y voltear; estos tres, también
    sobre varias capas a la vez: `begin_move_of`, `begin_transform_of`, `flip_of`),
    `selection.rs`, `shapes.rs`, `text.rs`, `canvas.rs` (tamaño del lienzo).
  - `project.rs`: el formato `.spaint` («SHARKPNT» v1, con bloques opcionales al final que
    las versiones anteriores ignoran). `psd.rs` y `abr.rs`: documentos `.psd` y pinceles
    `.abr`, con código propio.
- La ventana:
  - `main.rs`: abre la ventana. `app.rs`: toda la interfaz. `view.rs`: zoom, giro y
    desplazamiento del lienzo.
  - `theme.rs`: tema «Marea Profunda» (los valores salen del `Theme.qml` de SharkCut):
    colores, tipografía y medidas. `widgets.rs`: los controles de la familia (copiados
    de SharkTools) y los propios. `icons.rs`: iconos de trazo; los de la familia llevan
    el mismo nombre que en el `Trazos.qml` de SharkCut.
  - `brushes.rs`: la biblioteca de pinceles. `settings.rs`: ajustes y carpeta de datos.
  - `i18n.rs` (en la biblioteca, porque el motor también pone nombres): los idiomas,
    copiado de SharkTools. Ver «Idiomas».
  - `update.rs`, `net.rs`, `version.rs` (en la biblioteca, para probarlos sin ventana):
    la actualización, como en SharkDown. Ver «Actualización».
  - `dpi_fix.rs`: lo propio de Windows al mover la ventana entre pantallas.

## Datos
- Ajustes (`ajustes.txt`, clave=valor), biblioteca de pinceles (`pinceles.txt`), puntas
  importadas (`puntas/`), copia de recuperación (`recuperacion.spaint`) y el instalador
  de una actualización en curso (`actualizacion/`, se borra al abrir), en
  `%APPDATA%\KyoSumiVT\SharkPaint`. Hasta la 0.2.0 era `%APPDATA%\SharkPaint`:
  `settings::settle` la lleva entera al abrir, sin perder nada (si no puede moverla, la
  copia; si tampoco, sigue usando la antigua).
- El identificador de la aplicación en Windows (AppUserModelID) es
  `KyoSumiVT.SharkPaint`: lo llevan los accesos directos del instalador y se lo pone el
  proceso en `main.rs`.
- Los proyectos son archivos `.spaint`, donde elija quien dibuja. Un cambio de formato no
  debe impedir abrir los proyectos ya guardados.

## Actualización
- Al abrirse (si `actualizaciones=true` en los ajustes, que es lo normal) y desde Ayuda →
  «Buscar actualizaciones», pregunta por `releases/latest` a la API de GitHub. Si la
  consulta de arranque falla, no dice nada.
- Una versión nueva se anuncia al final de la barra de menús; no se descarga nada sin
  clic. «Actualizar» baja `SharkPaint-X.Y.Z-Setup.exe` a `actualizacion/` en la carpeta
  de datos, solo desde `github.com/KyoSharkCode/SharkPaint/releases/download/`, y exige
  el tamaño y la huella SHA-256 que da GitHub (`digest`); sin huella no se instala.
- Antes de cerrar para instalar pasa por la misma pregunta de cambios sin guardar que
  al salir (`Discarding::Update`). El instalador se lanza con
  `/SP- /SILENT /NOCANCEL /NORESTART` y vuelve a abrir SharkPaint (`[Run]` sin
  `skipifsilent`).
- Solo se actualiza sola la copia instalada (la que tiene `unins000.exe` al lado); la
  portable avisa y lleva a la web.
- `SHARKPAINT_SERVIDOR` apunta a otro servidor que responda como GitHub (pruebas).
- Todo cambio en cuándo o a dónde se conecta va también a `PRIVACIDAD.md` y a
  `web/privacidad.html`.

## Idiomas
- Español (el principal) e inglés. Los demás idiomas de la familia no se añaden hasta que
  Kyo lo diga; entonces `tr` pasa a tablas por idioma, igual en todas las apps.
- Todo texto que se ve se escribe en los dos idiomas: `tr("Capas", "Layers")` y, si lleva
  valores, `trfmt!("Capa {}", "Layer {}", n)` (la macro es de SharkPaint; elige el texto
  y hace el `format!`). Las tablas con nombres guardan el par y lo traducen al mostrarlo.
- Idioma por defecto, el de Windows (inglés si no es español). Se cambia en Editar →
  Preferencias y se guarda como `idioma=auto|es|en`; `main.rs` lo fija antes de abrir la
  ventana y `App::set_language` lo cambia al momento.
- Los nombres que ya tiene un documento o una biblioteca guardada no se traducen: solo
  salen en el idioma elegido los que se crean a partir de entonces (capas, grupos) y los
  de los pinceles, puntas y papeles incluidos. Los identificadores guardados (atajos,
  puntas, papeles, la capa «Papel» de los `.psd`) no cambian con el idioma.
- El instalador lleva español e inglés (`[Languages]` y `{cm:…}`).
- La web sigue el modelo de SharkDown: cada texto en un elemento `.es` y otro `.en`,
  botones ES/EN, `?lang=en`, por defecto el idioma del navegador y nada guardado.
  `web/idioma.js` lo hace en las páginas hermanas; `index.html` lleva su propio guion
  porque también traduce los textos de la versión.

## Reparto y web
- `installer/SharkPaint.iss` (Inno Setup, por usuario; el `AppId` no cambia nunca). Asocia
  los `.spaint` y deja el acceso directo en la carpeta «SharkApps» del menú Inicio.
- `.github/workflows/build.yml`: pruebas en Linux y Windows; con una etiqueta `vX.Y.Z`
  igual a la de `Cargo.toml`, publica la versión con su instalador y su `.zip`, y las
  novedades de `docs/novedades/X.Y.Z.md`. `cargo about` genera
  `licenses/crates-rust.html` (`about.toml`, `tools/licencias/crates.hbs`).
- `web/` (marca Marea Nocturna) se publica con `.github/workflows/pages.yml`.
  `web/privacidad.html` repite `PRIVACIDAD.md` (sus dos idiomas) y `web/roadmap.html`
  repite `docs/ROADMAP.md` y añade su traducción al inglés: cambiar los dos a la vez.
- La ficha de SharkPaint en SharkTools vive en el `catalogo.json` de ese repositorio; no
  se toca desde aquí.

## Reglas
- Los comentarios del código, en inglés. Los textos de la interfaz, en español claro y en
  segunda persona, y con su inglés al lado (`tr`).
- Ko-fi solo en la web de descarga; nunca en la aplicación ni en el README.
- No se nombran programas de terceros en textos públicos: se describe el formato o el
  comportamiento («documentos .psd», «pinceles .abr»).
- Todo color de la interfaz sale de `theme.rs`. Ningún símbolo escrito como texto hace
  de icono: los iconos salen de `icons.rs`.
- Lo que no se puede probar aquí (el lápiz, Windows, el instalador) se dice al entregar.

## Comandos
- cargo test
- cargo clippy --all-targets
- cargo run
