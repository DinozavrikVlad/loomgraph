import { format } from "./format"; // jsx: a component, the one it renders and a call

export function Header() {
  return <h1>{format("report")}</h1>;
}

export function Page() {
  return <Header />;
}
