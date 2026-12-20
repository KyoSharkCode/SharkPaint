# Licencias de los componentes de SharkPaint

SharkPaint es software libre y gratuito bajo la licencia GPL 3.0 (`GPL-3.0.txt`; el archivo
`LICENSE` del repositorio). Su código está en <https://github.com/KyoSharkCode/SharkPaint>.
© 2026 KyoSumiVT.

**Marca:** el nombre «SharkPaint», el logotipo y el icono (`assets/icons/`) no están
cubiertos por la GPL. Una versión modificada que se reparta debe llevar otro nombre y otro
icono. Ver `MARCA.md` en el repositorio.

## Bibliotecas dentro de `SharkPaint.exe`

Las bibliotecas de Rust con las que está hecho SharkPaint (egui y eframe para la ventana,
image y png para leer y escribir imágenes, flate2 para comprimir los proyectos, ab_glyph y
ttf-parser para el texto, rfd para los diálogos de abrir y guardar, arboard para el
portapapeles y ureq para buscar versiones nuevas, entre otras) tienen licencias MIT, Apache 2.0 y otras compatibles con la
GPL 3.0. La lista completa, con el texto de cada licencia, se genera al compilar cada
versión: `crates-rust.html`.

## Tipografía incluida

La herramienta de texto trae una fuente propia, **Ubuntu Light**, para que un texto se
dibuje igual en cualquier equipo. Se reparte bajo la Ubuntu Font Licence 1.0; su texto
está en `crates-rust.html`, junto a la biblioteca que la contiene. La interfaz usa la
fuente del sistema y no incluye ninguna.

## Notas

- SharkPaint no lleva programas de otros autores. Los documentos `.psd` y los pinceles
  `.abr` los lee y escribe con código propio.
- Los pinceles, las puntas y los papeles que vienen con SharkPaint se generan con su propio
  código y forman parte de él.
