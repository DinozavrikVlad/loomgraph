export function Card({ wide }: { wide: boolean }) {
  return <div className="card shared flex p-4">{wide ? "wide" : ""}</div>;
}

export function dismiss(el: HTMLElement) {
  el.classList.add("hint-dismissed");
  const card = document.querySelector("main > .card.wide");
  return card;
}
