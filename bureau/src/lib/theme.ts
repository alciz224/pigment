// Clair ou sombre (D-104) : un réglage de ce poste, rien que d'apparence ; le moteur ne le
// connaît pas. Sans choix, on suit l'ordinateur ; revenir à ce que montre l'ordinateur
// efface le choix.
const CLE = "pigment.theme";
const ordinateur = window.matchMedia("(prefers-color-scheme: dark)");

function choisi(): string | null {
  try {
    return localStorage.getItem(CLE);
  } catch {
    return null; // Stockage refusé : on suit l'ordinateur.
  }
}

export function sombre(): boolean {
  const c = choisi();
  return c === null ? ordinateur.matches : c === "sombre";
}

export function appliquer(): boolean {
  const s = sombre();
  document.documentElement.classList.toggle("sombre", s);
  return s;
}

export function changer(): boolean {
  const voulu = !sombre();
  try {
    if (voulu === ordinateur.matches) localStorage.removeItem(CLE);
    else localStorage.setItem(CLE, voulu ? "sombre" : "clair");
  } catch {
    document.documentElement.classList.toggle("sombre", voulu);
    return voulu;
  }
  return appliquer();
}

/// L'ordinateur passe au sombre le soir : le bureau le suit, s'il n'y a pas de choix.
export function suivre(dire: (sombre: boolean) => void): () => void {
  const entendre = () => dire(appliquer());
  ordinateur.addEventListener("change", entendre);
  return () => ordinateur.removeEventListener("change", entendre);
}
