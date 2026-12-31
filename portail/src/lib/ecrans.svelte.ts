// L'écran montré, et le bouton retour du téléphone : il revient à l'écran d'avant, là où l'on en
// était, il ne sort pas du portail. L'adresse ne change pas et l'historique du téléphone ne reçoit
// qu'un numéro : ce qui était ouvert (quel enfant, quelle page) ne vit qu'en mémoire.
import { tick } from "svelte";

export type Ecran = "connexion" | "compte" | "code" | "oubli" | "accueil" | "relier" | "dossier" | "page" | "ecrire";

export interface Ou {
  ecran: Ecran;
  inscription?: string;
  page?: string;
  choix?: string;
}

const DEDANS: Ecran[] = ["accueil", "relier", "dossier", "page", "ecrire"];
type Etape = Ou & { haut: number };
let pile: (Etape | undefined)[] = [];
let ici: number = history.state?.n ?? 0;
/** Ce qu'on vient de faire, dit par la page suivante. */
let annonce = "";
history.scrollRestoration = "manual";

/** `n` : chaque écran ouvert est neuf, même s'il est du même genre que celui d'avant. */
export const vue = $state<{ ou: Ou; n: number }>({ ou: { ecran: "connexion" }, n: 0 });

/** Un nouvel écran ; le bouton retour ramène à celui-ci. */
export function aller(ou: Ecran | Ou) {
  annonce = "";
  retenirLeHaut();
  ici += 1;
  pile.length = ici;
  history.pushState({ n: ici }, "");
  montrer(typeof ou === "string" ? { ecran: ou } : ou);
}

/** Un écran qui prend la place de celui-ci (entrer, sortir). */
export function remplacer(ou: Ecran | Ou) {
  history.replaceState({ n: ici }, "");
  montrer(typeof ou === "string" ? { ecran: ou } : ou);
}

/** Ce qu'on vient de faire : rendu une seule fois. */
export function annoncee(): string {
  const dite = annonce;
  annonce = "";
  return dite;
}

let ensuite: Ou | null = null;
/** Le formulaire est parti : ses étapes s'effacent, « Retour » ramène d'où l'on venait. Sans
    `ou`, c'est la page d'avant qui se montre. */
export function conclure(dit: string, ou?: Ou) {
  annonce = dit;
  if (!ou) return history.back();
  let pas = 0;
  while (pile[ici - pas - 1]?.ecran === "ecrire") pas += 1;
  if (!pas) return remplacer(ou);
  ensuite = ou;
  history.go(-pas);
}

/** Une autre période de la même page : le bouton retour ne repasse pas par chacune. */
export function choisir(choix: string) {
  vue.ou.choix = choix;
  const etape = pile[ici];
  if (etape) etape.choix = choix;
}

export const retour = () => history.back();

function retenirLeHaut() {
  const etape = pile[ici];
  if (etape) etape.haut = scrollY;
}

function montrer(ou: Ou, haut = 0) {
  pile[ici] = { ...ou, haut };
  vue.ou = { ...ou };
  vue.n += 1;
  // La page d'avant est encore en mémoire : une fois redessinée, on retrouve sa ligne.
  void tick().then(() => scrollTo(0, haut));
}

/** La personne est sortie : plus rien ne dit ce qu'elle regardait. */
export function oublierLesEcrans() {
  pile = [];
  annonce = "";
  ensuite = null;
}
export const estDedans = () => DEDANS.includes(vue.ou.ecran);

/** Le bouton retour : jamais un écran de connexion quand on est entré, ni l'inverse. */
export function suivre(ouverte: () => boolean) {
  addEventListener("popstate", (e) => {
    retenirLeHaut();
    ici = e.state?.n ?? 0;
    if (ensuite && ouverte()) {
      const ou = ensuite;
      ensuite = null;
      pile.length = ici;
      return remplacer(ou);
    }
    ensuite = null;
    const voulu = pile[ici];
    if (voulu && DEDANS.includes(voulu.ecran) === ouverte()) montrer(voulu, voulu.haut);
    else remplacer(ouverte() ? "accueil" : "connexion");
  });
}
