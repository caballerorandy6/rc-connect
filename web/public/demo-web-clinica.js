/* Solo para la página de ejemplo: marca cómo llegó la visita y simula la llamada. */
(function () {
  document.querySelectorAll(".way").forEach(function (link) {
    if (link.getAttribute("href") === location.search) link.setAttribute("aria-current", "page");
  });
  var button = document.getElementById("simular");
  var status = document.getElementById("estado");
  button.addEventListener("click", function () {
    var number = document.querySelector("a[data-rc-numero]").getAttribute("href").slice(4);
    button.disabled = true;
    status.textContent = "";
    fetch("/api/demo/calls", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ scenario: "answered", number: number }),
    })
      .then(function (response) {
        status.textContent = response.ok
          ? "Llamada simulada. En RC Connect, la sección «Números» ya la cuenta en este número."
          : "Ese número no es de los que reparte RC Connect: elige antes cómo ha llegado la visita.";
      })
      .catch(function () {
        status.textContent = "No se pudo simular la llamada.";
      })
      .finally(function () {
        button.disabled = false;
      });
  });
})();
