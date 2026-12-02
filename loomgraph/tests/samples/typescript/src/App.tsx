import { open as openStore } from "./index";

export function App() {
  openStore("x");
  return <Panel />;
}

function Panel() {
  return <div />;
}
