// L'écran montré, et le bouton retour du téléphone : il revient à l'écran d'avant, il ne sort pas
// du portail. L'adresse ne change pas : rien d'une famille ne s'écrit dans l'historique.
export type Ecran = "connexion" | "compte" | "code" | "oubli" | "accueil" | "relier";

const DEDANS: Ecran[] = ["accueil", "relier"];
export const vue = $state<{ ecran: Ecran }>({ ecran: "connexion" });

/** Un nouvel écran ; le bouton retour ramène à celui-ci. */
export function aller(ecran: Ecran) {
  history.pushState({ ecran }, "");
  montrer(ecran);
}

/** Un écran qui prend la place de celui-ci (entrer, sortir). */
export function remplacer(ecran: Ecran) {
  history.replaceState({ ecran }, "");
  montrer(ecran);
}

export const retour = () => history.back();

function montrer(ecran: Ecran) {
  vue.ecran = ecran;
  scrollTo(0, 0);
}

/** Le bouton retour : jamais un écran de connexion quand on est entré, ni l'inverse. */
export function suivre(ouverte: () => boolean) {
  addEventListener("popstate", (e) => {
    const voulu: Ecran = e.state?.ecran ?? "connexion";
    if (DEDANS.includes(voulu) === ouverte()) montrer(voulu);
    else remplacer(ouverte() ? "accueil" : "connexion");
  });
}
