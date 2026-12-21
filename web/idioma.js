// Language: the one the address asks for (?lang=en), else the browser's. Nothing is saved.
(() => {
  const titulos = { es: document.body.dataset.tituloEs, en: document.body.dataset.tituloEn };
  let idioma = new URLSearchParams(location.search).get("lang") ||
    ((navigator.language || "es").toLowerCase().startsWith("es") ? "es" : "en");
  function ponerIdioma(nuevo) {
    idioma = nuevo === "en" ? "en" : "es";
    document.documentElement.lang = idioma;
    if (titulos[idioma]) document.title = titulos[idioma];
    document.querySelectorAll("[data-idioma]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.idioma === idioma)));
    // Links to the other pages keep the language.
    document.querySelectorAll("a.enlace-idioma").forEach((a) => {
      a.href = a.getAttribute("href").split("?")[0] + (idioma === "en" ? "?lang=en" : "");
    });
  }
  document.querySelectorAll("[data-idioma]").forEach((b) => b.addEventListener("click", () => ponerIdioma(b.dataset.idioma)));
  ponerIdioma(idioma);
})();
