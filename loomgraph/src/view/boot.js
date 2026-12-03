// js: inlined into the one HTML file loomgraph writes; the Rust crate has no JavaScript build.
(function () {
  var stored = null;
  try {
    stored = localStorage.getItem("loomgraph-theme");
  } catch (e) {
    stored = null;
  }
  // The narrow layout too, so the page does not paint the wide one first.
  document.documentElement.toggleAttribute("data-narrow", matchMedia("(max-width: 767px)").matches);
  var dark = stored === "dark" || (stored !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
})();
