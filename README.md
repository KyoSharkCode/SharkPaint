# SharkPaint

Aplicación de dibujo y pintura digital para Windows, gratuita y de código abierto: capas,
pinceles sensibles a la presión del lápiz, máscaras y mezcla de color. Es nativa, sin
navegador embebido.

**[Descargar](https://kyosharkcode.github.io/SharkPaint/)** ·
[Todas las versiones](https://github.com/KyoSharkCode/SharkPaint/releases) ·
[Reportar un error o proponer una idea](https://github.com/KyoSharkCode/SharkPaint/issues)

Forma parte de la familia de apps Shark: se descarga por separado o junto a las demás desde
[SharkTools](https://kyosharkcode.github.io/SharkTools/), que las instala y las mantiene al
día. Lo que viene en las próximas versiones está en la [hoja de ruta](docs/ROADMAP.md).

## Qué hace

- **Pinceles con presión:** el lápiz de tu tableta controla el tamaño y el flujo. Diecinueve
  pinceles para empezar, de punta redonda (Lápiz, Tinta, Pluma, Marcador, Aerógrafo,
  Caligrafía, Pastel, Crayón), con forma (Carboncillo, Cabello, Pincel seco, Tiza,
  Salpicadura, Hojas, Estrellas) y de mezcla (Óleo, Acuarela, Difuminador, Dedo).
- **Editor y biblioteca de pinceles:** tamaño, opacidad, flujo, dureza, espaciado, suavizado
  del trazo, forma de la punta, ángulo, redondez, dispersión, variación al azar y modo de
  fusión, con una muestra del trazo. Tus pinceles se guardan en una biblioteca con
  categorías y buscador.
- **Mezcla de color y textura de papel:** el pincel puede recoger el color del lienzo y
  arrastrarlo, y cuatro papeles (fino, rugoso, de acuarela y lienzo) dejan ver su grano
  según la presión.
- **Puntas y pinceles de fuera:** cualquier imagen sirve como punta, y se importan pinceles
  `.abr`, tanto los que llevan imagen como los redondos (nombre, tamaño, dureza, espaciado,
  ángulo, redondez y si la presión controla el tamaño o el flujo).
- **Suavizado del trazo:** la línea sigue al lápiz con un poco de retraso para estabilizar
  el pulso, igual a cualquier zoom y con cualquier tableta.
- **Capas:** crear, duplicar, reordenar arrastrando, combinar y eliminar; opacidad,
  visibilidad, bloqueo de transparencia y modos de fusión (Normal, Multiplicar, Trama,
  Superponer, Oscurecer, Aclarar y Sumar). Cada capa muestra una miniatura.
- **Fondo:** la última fila de la lista de capas. Se oculta para dejar el dibujo
  transparente, en el lienzo y al exportarlo, o se le pone otro color.
- **Grupos de capas:** carpetas que se ocultan, se atenúan, se pliegan y se mueven juntas,
  con modo de fusión propio y con otros grupos dentro, en varios niveles.
- **Varias capas a la vez:** `Ctrl` + clic añade o quita una capa o un grupo y `Mayús` + clic
  toma un tramo. Lo seleccionado se arrastra junto y, con clic derecho, se agrupa en una
  carpeta, se duplica, se combina en una sola capa o se elimina. Un grupo entero, o
  varias capas seleccionadas, también se mueven, se transforman y se voltean a la vez.
- **Máscaras:** de capa (ocultan partes sin borrarlas; el borrador oculta y el pincel
  vuelve a mostrar) y de recorte (una capa se ve solo donde la de debajo tiene dibujo).
- **Capas de referencia:** el relleno y la varita mágica pueden guiarse solo por las capas
  que marques como referencia (el lineart), por la capa actual o por todas.
- **Herramientas:** borrador, difuminar, relleno con tolerancia, cuentagotas, mover capa y
  transformar (escalar y rotar con una caja sobre el lienzo), cada una con su cursor.
- **Selección:** rectangular, elíptica, de forma libre o por color (varita mágica), que se
  suma, se resta, se interseca y se invierte. Pintar, borrar, rellenar, transformar y
  voltear afectan solo a lo seleccionado.
- **Formas y texto:** líneas, rectángulos, elipses, estrellas, corazones, flechas y X,
  rellenas o de contorno; y texto con la fuente incluida o las instaladas en tu equipo, en
  capas que se pueden reescribir hasta que las conviertes en imagen.
- **Lienzo:** zoom, desplazamiento, rotación y volteo de la vista, también con dos dedos;
  cambiar su tamaño, redimensionar la imagen, recortar a la selección y voltear todas las
  capas. Simetría en espejo con un eje vertical, uno horizontal o los dos, donde los pongas.
- **Navegador y referencias:** una miniatura del lienzo completo para moverte de un toque
  (`F7`) y una ventana aparte para tus imágenes de consulta, con zoom y cuentagotas (`F6`).
- **Color:** selector, paleta de colores guardados e historial de colores recientes.
- **Archivos:** proyectos `.spaint` que conservan toda la precisión del dibujo, exportación
  a PNG (con transparencia si ocultas el fondo), y documentos `.psd` que se abren y se exportan con capas, grupos, modos de fusión,
  opacidad, visibilidad y recorte (sin máscaras, capas de ajuste ni efectos). Se insertan
  imágenes PNG, JPEG, WebP, BMP y GIF como capa nueva, también pegando o arrastrando.
- **Sin sustos:** deshacer y rehacer (200 pasos), autoguardado del proyecto en su archivo,
  copia de recuperación tras un cierre inesperado y aviso antes de descartar cambios.
- **A tu medida:** atajos de herramientas configurables, paneles que se pliegan y una
  interfaz que se adapta a pantallas pequeñas, como la de una tableta con pantalla.
- **En español y en inglés:** la aplicación, el instalador y la página de descarga. Se abre
  en el idioma de Windows y se cambia en Editar → Preferencias.

### Atajos

| Atajo | Acción |
|---|---|
| `B` / `E` / `D` | Pincel / Borrador / Difuminar (configurables) |
| `G` / `I` / `V` | Relleno / Cuentagotas / Mover capa |
| `T` | Transformar la capa o la selección (`Intro` aplica, `Esc` cancela) |
| `S` | Selección (`Mayús`: cuadrado o círculo; un clic la quita) |
| `U` | Formas (`Mayús`: proporciones iguales; líneas y flechas a 45°) |
| `A` | Texto (`Ctrl+Intro` lo coloca, `Esc` cancela); con una capa de texto activa, la reescribe |
| `Ctrl+A` / `Ctrl+D` | Seleccionar todo / Deseleccionar |
| `Ctrl+Mayús+I` | Invertir la selección |
| `Supr` | Borrar lo seleccionado |
| `[` / `]` | Reducir / aumentar el tamaño del pincel |
| `Alt` + clic | Tomar color del lienzo |
| `F5`, o clic en la herramienta activa | Mostrar u ocultar los ajustes del pincel |
| `Ctrl+Z` / `Ctrl+Mayús+Z` | Deshacer / Rehacer |
| `M` + arrastrar, `Espacio` + arrastrar, botón central | Mover el lienzo |
| Rueda del ratón, `Ctrl` + `+` / `-` | Zoom del lienzo |
| `R` + arrastrar, `4` / `6` | Rotar el lienzo |
| Dos dedos (pantalla táctil) | Mover, rotar y hacer zoom |
| `Ctrl+Mayús+N` / `Ctrl+J` | Nueva capa / Duplicar capa |
| `5` | Restablecer la rotación |
| `F` | Voltear horizontalmente |
| `F6` | Mostrar u ocultar las referencias |
| `F7` | Cambiar entre el color y el navegador |
| `F11` | Pantalla completa |
| `Ctrl+0` / `Ctrl+1` | Ajustar a la ventana / 100 % |
| `Ctrl+O` | Abrir proyecto |
| `Ctrl+S` / `Ctrl+Mayús+S` | Guardar / Guardar como |
| `Ctrl+E` | Exportar PNG |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copiar / Cortar / Pegar (también imágenes de otras aplicaciones) |
| `Ctrl+N` | Nuevo lienzo |

## Requisitos e instalación

Windows 10 u 11 de 64 bits. Descarga `SharkPaint-X.Y.Z-Setup.exe` y ejecútalo; no pide
permisos de administrador. Si Windows avisa («Windows protegió tu PC»), pulsa
**Más información → Ejecutar de todas formas**: aún no tiene firma digital.

SharkPaint aparece en la carpeta **SharkApps** del menú Inicio, junto a las demás apps Shark.
Se actualiza sola: al abrirse mira si hay una versión nueva y, si la quieres, la descarga,
la comprueba y la instala (Ayuda → «Buscar actualizaciones»; se desactiva en Editar →
Preferencias).
También hay una versión portable (`SharkPaint-X.Y.Z-Windows.zip`) que no necesita
instalación; esa avisa de las versiones nuevas y te lleva a la página de descarga.

Para dibujar con presión, activa **Windows Ink** en el panel del controlador de tu tableta.
La barra de estado muestra la presión en cuanto SharkPaint detecta el lápiz. Con ratón
también funciona.

## ¿Quién es KyoSumi?

Soy Kyo Sumi, una tiburoncita VTuber 🦈 que hace directos en Twitch y Kick como KyoSumiVT,
además de videos para YouTube y TikTok. En mis streams hay de todo: League of Legends,
Zenless Zone Zero, partidas multijugador con la comunidad y los lanzamientos del momento.

Fuera de cámara creo videojuegos y herramientas. Casi todas mis apps nacieron de algo que yo
misma necesitaba como creadora de contenido y que no encontraba como quería, así que me puse
a hacerlas. No soy desarrolladora: las ideo, las diseño y las pruebo, y están hechas con
inteligencia artificial, con la ayuda de Zoe (Claude, de Anthropic). Así nació SharkTools,
una familia de apps creadas con cariño para que crear sea más fácil, más rápido y más
divertido.

Cada app se puede descargar por separado o todas juntas en la suite SharkTools. El código es
abierto: puedes revisarlo y, si algo falla, contármelo en un *issue*. Si quieres saludarme,
me encuentras en directo como KyoSumiVT. ¡Bienvenid@ a la manada! 💙

## Privacidad

No recoge datos: no hay cuentas, publicidad ni telemetría, y SharkPaint solo se conecta a
internet para buscar versiones nuevas. Tus dibujos se guardan donde tú elijas; tus ajustes, tus pinceles y la copia de
recuperación, en `%APPDATA%\KyoSumiVT\SharkPaint`. Todos los detalles, en la
[política de privacidad](PRIVACIDAD.md).

¿Has encontrado un error o tienes una idea? Mira cómo contarlo en
[CONTRIBUTING.md](CONTRIBUTING.md).

## Desarrollo

Requiere [Rust](https://rustup.rs).

```bash
cargo run --release
```

```bash
cargo test
```

El ejecutable queda en `target/release/SharkPaint.exe`. Cada push también genera en
GitHub Actions el ejecutable (artefacto `SharkPaint-windows-x64`) y el instalador
(artefacto `SharkPaint-instalador`). El contexto técnico y las reglas del proyecto están
en [CLAUDE.md](CLAUDE.md).

### Estructura

- `src/engine/`: motor de pintura (capas en mosaicos, pincel, historial), sin
  dependencias de interfaz.
- `src/app.rs`, `src/view.rs`: interfaz de escritorio y navegación del lienzo.
- `src/brushes.rs`: biblioteca de pinceles, su guardado e importación de puntas.
- `src/engine/tips.rs`, `src/engine/papers.rs`: puntas y papeles incluidos, generados
  por código.
- `src/settings.rs`: preferencias guardadas entre sesiones, carpeta de datos y archivo
  de recuperación.
- `src/icons.rs`: iconos de la interfaz: los de la familia, con los mismos nombres que
  en SharkCut, y los propios de SharkPaint.
- `src/theme.rs`: tema «Marea Profunda», el de toda la familia: colores, tipografía y
  medidas.
- `src/widgets.rs`: los controles de la familia (botones, pestañas, interruptores,
  diálogos) y los propios de SharkPaint (deslizador, botones de icono).
- `src/update.rs`, `src/net.rs`, `src/version.rs`: buscar la última versión en GitHub
  Releases y descargar su instalador comprobando su huella SHA-256. Es lo único que se
  conecta a internet; `tests/update.rs` lo prueba contra un servidor local.
- `src/i18n.rs`: los idiomas (español e inglés). Cada texto se escribe en los dos con
  `tr("…", "…")`, o con `trfmt!` cuando lleva valores dentro.
- `src/engine/tools.rs`: relleno, difuminar, mover y transformar capa, insertar imágenes.
- `src/engine/shapes.rs`, `src/engine/text.rs`: formas básicas y texto.
- `src/engine/psd.rs`, `src/engine/abr.rs`: documentos `.psd` y pinceles `.abr`.
- `src/engine/selection.rs`: máscara de selección.
- `src/engine/project.rs`: formato de archivo de proyecto (documentado en el propio archivo).
- `examples/muestra.rs`, `examples/puntas.rs`, `examples/papeles.rs`, `examples/mezcla.rs`:
  generan hojas de muestra de los pinceles, las puntas, los papeles y la mezcla de
  color sin abrir ventana. `examples/abr.rs` lista y dibuja las puntas de un `.abr`.
  `examples/psd.rs` lista las capas de un `.psd` y lo vuelve a escribir.
- `tools/icono/generar_icono.py`: genera el icono (`assets/icons/`).
- `licenses/`, `about.toml`, `tools/licencias/`: licencias de los componentes; la lista de
  las bibliotecas de Rust se genera al compilar cada versión.

### Publicar una versión

1. Actualizar `version` en `Cargo.toml` y escribir `docs/novedades/X.Y.Z.md`.
2. Crear y subir la etiqueta `vX.Y.Z` sobre `main`.

La integración continua compila el instalador (`installer/SharkPaint.iss`, que asocia
los `.spaint`) y el `.zip` portable, y los publica en GitHub Releases. La página de
descarga (`web/`, publicada en GitHub Pages) muestra siempre la última versión, en español
o en inglés (`web/idioma.js`).

## Licencia

SharkPaint es software libre bajo la licencia [GPL 3.0](LICENSE). Las licencias de sus
componentes están en [licenses/](licenses/LEEME.md).

El nombre «SharkPaint», el logotipo y el icono no están cubiertos por la GPL: tienen su
propia política en [MARCA.md](MARCA.md). No se aceptan *pull requests*; los reportes de
errores y las ideas son bienvenidos como *issues*.

© 2026 KyoSumiVT
