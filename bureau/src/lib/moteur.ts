// Le seul chemin vers le moteur (D-059). Dans Tauri, la coquille Rust garde la clé du poste et
// le jeton ; dans un navigateur (essais, captures), un relais Vite mène au même serveur.
// Aucune règle ici : on envoie, on montre la réponse ou le refus.

import type { EcoleCreee, Installation, NouvelleEcole, RemiseDirecteur } from "./types";

export interface Refus {
  code: string;
  message: string;
  /** 0 : refus du poste lui-même (pas de réseau, adresse vide…). */
  statut: number;
}

export interface PosteVu {
  adresse: string;
}

interface Transport {
  poste(): Promise<PosteVu | null>;
  configurerPoste(adresse: string, code: string): Promise<void>;
  /** Où en est l'école sur cet ordinateur (D-117) ; rien si le serveur est ailleurs, ou pas encore prêt. */
  installation(): Promise<Installation | null>;
  /** Crée l'école et relie ce poste. */
  creerEcole(demande: NouvelleEcole): Promise<EcoleCreee>;
  /** Relie ce poste, qui est le serveur. */
  relierIci(identifiant: string, motDePasse: string): Promise<void>;
  nouveauCode(): Promise<RemiseDirecteur>;
  connecter(identifiant: string, motDePasse: string): Promise<void>;
  appeler<T>(chemin: string, corps: object): Promise<T>;
  /** Enregistre un fichier là où la personne le choisit ; son nom, ou rien si elle renonce. */
  enregistrer(nom: string, contenu: string): Promise<string | null>;
  deconnecter(): Promise<void>;
}

function estRefus(e: unknown): e is Refus {
  return typeof e === "object" && e !== null && "message" in e && "code" in e;
}

/** Tout refus devient une phrase à montrer, jamais un code. */
export function phrase(e: unknown): string {
  return estRefus(e) ? e.message : "Une erreur inattendue est survenue.";
}

/** Le code du refus : pour proposer de confirmer, jamais pour l'afficher. */
export function codeRefus(e: unknown): string {
  return estRefus(e) ? e.code : "";
}

export function sessionFinie(e: unknown): boolean {
  return estRefus(e) && e.statut === 401;
}

// --- Dans Tauri ------------------------------------------------------------------------------

const dansTauri = "__TAURI_INTERNALS__" in window;

async function invoquer<T>(commande: string, args: Record<string, unknown> = {}): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(commande, args);
}

const tauri: Transport = {
  poste: () => invoquer("poste"),
  configurerPoste: (adresse, code) => invoquer("configurer_poste", { adresse, code }),
  installation: () => invoquer("installation"),
  creerEcole: (demande) => invoquer("creer_ecole", { demande }),
  relierIci: (identifiant, motDePasse) => invoquer("relier_ici", { identifiant, motDePasse }),
  nouveauCode: () => invoquer("nouveau_code"),
  connecter: (identifiant, motDePasse) =>
    invoquer("connecter", { identifiant, motDePasse }),
  appeler: (chemin, corps) => invoquer("appeler", { chemin, corps }),
  enregistrer: (nom, contenu) => invoquer("enregistrer_fichier", { nom, contenu }),
  deconnecter: () => invoquer("deconnecter"),
};

// --- Dans un navigateur (essais) --------------------------------------------------------------

const CLE = "pigment.poste";
let jeton: string | null = null;

async function envoyer<T>(methode: string, chemin: string, corps?: object): Promise<T> {
  const entetes: Record<string, string> = {
    "Content-Type": "application/json",
    "X-Heure-Appareil": new Date().toISOString(),
  };
  if (jeton) entetes["Authorization"] = `Bearer ${jeton}`;
  let r: Response;
  try {
    r = await fetch(chemin, {
      method: methode,
      headers: entetes,
      body: corps ? JSON.stringify(corps) : undefined,
    });
  } catch {
    throw {
      code: "SERVEUR_INJOIGNABLE",
      message:
        "Le serveur de l'école ne répond pas. Vérifier qu'il est allumé et que ce poste est sur le réseau de l'école.",
      statut: 0,
    } satisfies Refus;
  }
  const json = await r.json().catch(() => null);
  if (!r.ok) {
    if (r.status === 401) jeton = null;
    throw {
      code: json?.code ?? "REFUS",
      message: json?.message ?? "Le serveur a refusé la demande.",
      statut: r.status,
    } satisfies Refus;
  }
  return json as T;
}

const navigateur: Transport = {
  async poste() {
    const p = localStorage.getItem(CLE);
    return p ? { adresse: JSON.parse(p).adresse } : null;
  },
  async configurerPoste(adresse, code) {
    let cle = code.trim().toLowerCase();
    if (!cle) {
      throw { code: "CODE_VIDE", message: "Donner le code du poste (écran « Postes et téléphones »).", statut: 0 } satisfies Refus;
    }
    // Un code court s'échange contre la clé ; la clé de l'installation se garde telle quelle.
    if (!/^[0-9a-f]{64}$/.test(cle)) {
      cle = (await envoyer<{ cle: string }>("POST", "/appareil/relier", { code })).cle;
    }
    localStorage.setItem(CLE, JSON.stringify({ adresse: adresse.trim(), cle }));
  },
  installation: () => envoyer<Installation>("POST", "/bureau/installation", {}).catch(() => null),
  async creerEcole(demande) {
    const { cle, ...r } = await envoyer<EcoleCreee & { cle: string }>("POST", "/bureau/installation/creer", demande);
    localStorage.setItem(CLE, JSON.stringify({ adresse: "127.0.0.1:8080", cle }));
    return r;
  },
  async relierIci(identifiant, motDePasse) {
    const { cle } = await envoyer<{ cle: string }>("POST", "/bureau/installation/relier", {
      identifiant: identifiant.trim(),
      mot_de_passe: motDePasse,
    });
    localStorage.setItem(CLE, JSON.stringify({ adresse: "127.0.0.1:8080", cle }));
  },
  nouveauCode: () => envoyer("POST", "/bureau/installation/nouveau_code", {}),
  async connecter(identifiant, motDePasse) {
    const p = JSON.parse(localStorage.getItem(CLE) ?? "{}");
    const s = await envoyer<{ jeton: string }>("POST", "/appareil/session", {
      cle: p.cle,
      identifiant: identifiant.trim(),
      mot_de_passe: motDePasse,
    });
    jeton = s.jeton;
  },
  appeler: (chemin, corps) => envoyer("POST", chemin, corps),
  async enregistrer(nom, contenu) {
    const lien = document.createElement("a");
    lien.href = URL.createObjectURL(new Blob([contenu], { type: "application/json" }));
    lien.download = nom;
    lien.click();
    // Le navigateur lit l'adresse après le clic : la retirer aussitôt perdrait le nom.
    setTimeout(() => URL.revokeObjectURL(lien.href), 10_000);
    return nom;
  },
  async deconnecter() {
    if (jeton) await envoyer("DELETE", "/appareil/session").catch(() => undefined);
    jeton = null;
  },
};

export const moteur: Transport = dansTauri ? tauri : navigateur;
