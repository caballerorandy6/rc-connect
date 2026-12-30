/* RC Connect: enseña a cada visitante de la web de la clínica el teléfono que corresponde a cómo llegó.
   No guarda ni envía nada que identifique a la persona: solo las etiquetas de la dirección.
   Uso: <script async src="https://…/numero.js" data-site="clave-de-la-clínica"></script>
   y, donde va el teléfono: <a data-rc-numero href="tel:+17135550142">(713) 555-0142</a> */
(function () {
  var script = document.currentScript;
  var site = script && script.getAttribute("data-site");
  if (!site) return;
  var MINUTES = 30;
  var query = new URLSearchParams(location.search);
  var visit = { site: site };
  var tagged = false;
  ["gclid", "utm_source", "utm_medium", "utm_campaign"].forEach(function (name) {
    var value = query.get(name);
    if (!value) return;
    visit[name] = value.slice(0, 200);
    tagged = true;
  });
  var arrival = JSON.stringify(visit);
  var key = "rc-numero:" + site;

  function show(number) {
    var digits = number.slice(2);
    var text = "(" + digits.slice(0, 3) + ") " + digits.slice(3, 6) + "-" + digits.slice(6);
    document.querySelectorAll("[data-rc-numero]").forEach(function (element) {
      if (element.tagName === "A") element.setAttribute("href", "tel:" + number);
      element.textContent = text;
      element.setAttribute("data-rc-numero", number);
    });
  }
  function whenReady(number) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", function () { show(number); });
    else show(number);
  }
  function remembered() {
    try {
      var saved = JSON.parse(sessionStorage.getItem(key) || "null");
      // Quien llegó por un anuncio sigue viendo ese número al pasear por la web.
      if (saved && saved.until > Date.now() && (!tagged || saved.arrival === arrival)) return saved.number;
    } catch (error) {}
    return null;
  }

  var known = remembered();
  if (known) return whenReady(known);
  // Como texto: así el navegador no pregunta antes de enviarlo desde otra página.
  fetch(new URL("/api/public/visits", script.src).href, { method: "POST", body: arrival, credentials: "omit" })
    .then(function (response) { return response.ok ? response.json() : null; })
    .then(function (assigned) {
      if (!assigned || !/^\+1\d{10}$/.test(assigned.number)) return;
      try {
        sessionStorage.setItem(key, JSON.stringify({ number: assigned.number, arrival: arrival, until: Date.now() + MINUTES * 60000 }));
      } catch (error) {}
      whenReady(assigned.number);
    })
    // Si algo falla, la web sigue enseñando su número de siempre.
    .catch(function () {});
})();
