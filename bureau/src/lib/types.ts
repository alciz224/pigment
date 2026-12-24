// Ce que le moteur rend (crates/coeur/src/accueil.rs, crates/synchro/src/ecrans.rs,
// acces::lecture::moi). Les champs gardent les noms du moteur.

export interface Moi {
  nom: string;
  prenom: string;
  identifiant: string;
  ecole: string;
  permissions: string[];
}

export interface EcranVisible {
  code: string;
  titre: string;
  but: string;
}

export interface EspaceVisible {
  code: string;
  titre: string;
  ecrans: EcranVisible[];
}

export interface Carte {
  code: string;
  titre: string;
  nombre: number;
  phrase: string;
  ecran: string;
  importance: "importante" | "normale";
  montant: number | null;
}

export interface Aujourdhui {
  salutation: string;
  /** « 2026-12-24 » */
  date: string;
  annee: string | null;
  cartes: Carte[];
  rien: string;
}

// --- Faire l'appel (crates/coeur/src/vues.rs, B2 D-060) -------------------------------------
export type DemiJournee = "matin" | "apres_midi" | "journee";
export type EtatLigne = "present" | "absent" | "retard" | "depart" | "exclu";

export interface ClasseAAppeler {
  classe: string;
  classe_nom: string;
  attribution: string | null;
  matiere: string | null;
  a_faire: boolean;
  phrase: string;
}

export interface AppelsDuJour {
  date: string;
  lignes: ClasseAAppeler[];
  resume: string;
}

export interface LigneDAppel {
  inscription: string;
  nom_affiche: string;
  etat: EtatLigne;
  minutes_retard: number | null;
  heure_depart: string | null;
  commentaire: string | null;
  absence: string | null;
  version: number | null;
  justifiee: boolean;
}

export interface MomentDAppel {
  demi_journee: DemiJournee;
  ferme: string | null;
  fait: string | null;
}

export interface EnvoiAppel {
  classe: string;
  demi_journee: DemiJournee;
  attribution: string | null;
  moment: "debut" | "fin" | null;
}

export interface FeuilleDAppel {
  classe: string;
  date: string;
  mode: "demi_journee" | "cours" | "journee";
  moments: MomentDAppel[];
  demi_journee: DemiJournee | null;
  attribution: string | null;
  lignes: LigneDAppel[];
  resume: string;
  ouvert: boolean;
  envoi: EnvoiAppel | null;
}

/** Une ligne envoyée à `faire_l_appel` (coeur::assiduite::appel::LigneAppel). */
export interface Manquant {
  inscription: string;
  type: "absence" | "retard" | "depart_anticipe";
  minutes_retard?: number | null;
  heure_depart?: string | null;
  commentaire?: string | null;
}

export interface BilanAppel {
  signales: number;
  retires: number;
  refus: { inscription: string; code: string; message: string }[];
}
