// Le seul chemin vers le cloud, et ce que le navigateur garde de la session (D-114, point 3).
//
// Par défaut le jeton ne vit qu'en mémoire (T20) : fermer l'onglet, recharger ou quitter la
// page déconnecte, et la personne suivante ne trouve rien. Si la personne dit que l'appareil est
// à elle, il est gardé dans ce navigateur, 30 jours au plus. Les durées viennent du moteur.
import type { Session } from "./types";

export interface Refus {
  code: string;
  message: string;
  /** 0 : le cloud n'a pas répondu (réseau). */
  statut: number;
}

export const phrase = (e: unknown): string =>
  typeof e === "object" && e !== null && "message" in e && "code" in e
    ? (e as Refus).message
    : "Une erreur inattendue est survenue.";

export const sansReseau = (e: unknown): boolean =>
  typeof e === "object" && e !== null && "statut" in e && (e as Refus).statut === 0;

const CLE = "portail.session";
const PATIENCE = 30_000;

let jeton: string | null = null;
let gardee = false;
let repos: number | null = null;
let minuterie: ReturnType<typeof setTimeout> | undefined;

/** Ce que les écrans regardent. */
export const session = $state({ ouverte: false, message: "" });

const poser = (s: Session | null) => {
  try {
    if (s) localStorage.setItem(CLE, JSON.stringify({ jeton: s.jeton, expire_le: s.expire_le }));
    else localStorage.removeItem(CLE);
  } catch {
    // Stockage refusé par le navigateur : la session reste en mémoire, comme sur un poste partagé.
  }
};

/** Oublie tout, sans rien demander au cloud. */
function oublier(message = "") {
  clearTimeout(minuterie);
  if (gardee) poser(null);
  jeton = null;
  gardee = false;
  repos = null;
  session.message = message;
  session.ouverte = false;
}

function compter() {
  clearTimeout(minuterie);
  if (repos === null || jeton === null) return;
  minuterie = setTimeout(
    () => void fermer("Le portail s'est fermé : personne ne s'en servait depuis un moment."),
    repos * 60_000,
  );
}

export function ouvrir(s: Session) {
  jeton = s.jeton;
  gardee = s.gardee;
  repos = s.repos_minutes;
  // Pas gardée : on efface aussi celle qu'une autre personne aurait laissée ici.
  poser(gardee ? s : null);
  session.message = "";
  session.ouverte = true;
  compter();
}

/** La personne sort : le jeton ne vaut plus, même si le réseau est coupé à cet instant ici. */
export async function fermer(message = "") {
  const j = jeton;
  oublier(message);
  if (j) await envoyer("DELETE", "/portail/session", undefined, j).catch(() => undefined);
}

/** Au démarrage : la session gardée sur cet appareil, s'il y en a une. */
export function reprendre(): boolean {
  try {
    const garde = JSON.parse(localStorage.getItem(CLE) ?? "null");
    if (!garde?.jeton || Date.parse(garde.expire_le) <= Date.now()) {
      localStorage.removeItem(CLE);
      return false;
    }
    jeton = garde.jeton;
    gardee = true;
    session.ouverte = true;
    return true;
  } catch {
    return false;
  }
}

async function envoyer<T>(methode: string, chemin: string, corps?: object, j = jeton): Promise<T> {
  const entetes: Record<string, string> = {};
  if (corps) entetes["Content-Type"] = "application/json";
  if (j) entetes["Authorization"] = `Bearer ${j}`;
  const arret = new AbortController();
  const patience = setTimeout(() => arret.abort(), PATIENCE);
  let r: Response;
  let json: { code?: string; message?: string } | null;
  try {
    r = await fetch(chemin, {
      method: methode,
      headers: entetes,
      body: corps ? JSON.stringify(corps) : undefined,
      signal: arret.signal,
      cache: "no-store",
      credentials: "omit",
      // Sortir en fermant la page : la demande part quand même.
      keepalive: methode === "DELETE",
    });
    json = await r.json().catch(() => {
      if (r.ok) throw new Error("réponse coupée");
      return null;
    });
  } catch {
    throw {
      code: "SANS_RESEAU",
      message: "Pas de connexion Internet. Vérifier le réseau, puis réessayer.",
      statut: 0,
    } satisfies Refus;
  } finally {
    clearTimeout(patience);
  }
  if (!r.ok) {
    throw {
      code: json?.code ?? "REFUS",
      message: json?.message ?? "Le portail ne répond pas pour le moment. Réessayer dans quelques minutes.",
      statut: r.status,
    } satisfies Refus;
  }
  return json as T;
}

/** Sans session : créer son compte, se connecter, demander un code. */
export const demander = <T,>(chemin: string, corps: object): Promise<T> => envoyer("POST", chemin, corps, null);

/** Ce que ce cloud sait faire : sans fournisseur de SMS et d'e-mails, aucun code ne partirait. */
export const cloud = $state({ codes: false });
export const regarder = () =>
  envoyer<{ codes: boolean }>("GET", "/portail/ouverture", undefined, null).then(
    (r) => (cloud.codes = r.codes),
    () => undefined, // Pas de réseau : l'écran le dira au premier geste.
  );

/** Avec la session. Fermée par le cloud : retour à la connexion, avec une phrase. */
async function avecSession<T>(methode: string, chemin: string, corps?: object): Promise<T> {
  const j = jeton;
  try {
    return await envoyer<T>(methode, chemin, corps);
  } catch (e) {
    // Une réponse en retard d'une ancienne session ne ferme pas la nouvelle.
    if ((e as Refus).statut === 401 && j === jeton) {
      oublier("Votre session a pris fin. Reconnectez-vous.");
    }
    throw e;
  }
}
export const lire = <T,>(chemin: string) => avecSession<T>("GET", chemin);
export const poster = <T,>(chemin: string, corps: object = {}) => avecSession<T>("POST", chemin, corps);
export const effacer = <T,>(chemin: string) => avecSession<T>("DELETE", chemin);

// --- Le navigateur, autour de la page ----------------------------------------------------------

// Sans rien faire pendant trop longtemps, une session de passage se ferme aussi à l'écran.
for (const geste of ["pointerdown", "keydown", "scroll"] as const) {
  addEventListener(geste, compter, { passive: true, capture: true });
}

// La page est quittée (autre site, onglet fermé, rechargée) : une session de passage finit là.
addEventListener("pagehide", () => {
  if (jeton && !gardee) void fermer();
});

// Fermée dans un autre onglet du même appareil : fermée ici aussi.
addEventListener("storage", (e) => {
  if (e.key === CLE && e.newValue === null && gardee) oublier();
});
