// js: inlined into the one HTML file loomgraph writes; the Rust crate has no JavaScript build.
(function () {
  var stored = null;
  var layout = null;
  try {
    stored = localStorage.getItem("loomgraph-theme");
    layout = localStorage.getItem("loomgraph-layout");
  } catch (e) {
    stored = null;
  }
  // The layout too, so the page does not paint one and switch to another.
  document.documentElement.dataset.layout = matchMedia("(max-width: 767px)").matches ? "m" : layout || "a";
  var dark = stored === "dark" || (stored !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
})();
