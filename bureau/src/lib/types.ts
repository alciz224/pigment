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
  /** « Parti à 10:30 », « Arrivé après le premier appel ». */
  detail: string | null;
  /** Une ligne qui ne se touche pas mais que l'appel redit telle quelle. */
  a_renvoyer: Manquant | null;
  absence: string | null;
  version: number | null;
  justifiee: boolean;
}

export type MomentAppel = "debut" | "fin";

export interface MomentDAppel {
  demi_journee: DemiJournee;
  moment: MomentAppel | null;
  /** « Matin », « Après-midi », « Premier appel », « Fin de journée ». */
  nom: string;
  des: string;
  facultatif: boolean;
  ferme: string | null;
  fait: string | null;
}

export interface EnvoiAppel {
  classe: string;
  demi_journee: DemiJournee;
  attribution: string | null;
  moment: MomentAppel | null;
}

export interface FeuilleDAppel {
  classe: string;
  date: string;
  mode: "demi_journee" | "cours" | "journee";
  moments: MomentDAppel[];
  demi_journee: DemiJournee | null;
  moment: MomentAppel | null;
  /** Les états proposés : en mode journée, présent ou absent seulement. */
  choix: ("present" | "absent" | "retard")[];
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

// --- Saisir des notes (crates/coeur/src/vues.rs, B3 D-061) ----------------------------------
export type StatutNote = "non_saisie" | "notee" | "absent" | "absent_justifie" | "dispense";

export interface CoursANoter {
  attribution: string;
  classe: string;
  classe_nom: string;
  matiere: string;
  notes_a_saisir: number;
  phrase: string;
}

/** Une épreuve d'examen blanc confiée à la personne (D110). */
export interface FeuilleACorriger {
  evaluation: string;
  titre: string;
  detail: string;
  compte: string;
  complete: boolean;
}

export interface CoursDuJour {
  lignes: CoursANoter[];
  examens: FeuilleACorriger[];
  resume: string;
}

export interface EvaluationDuCours {
  evaluation: string;
  titre: string;
  detail: string;
  compte: string;
  complete: boolean;
  ouverte: boolean;
  /** « période clôturée », « résultats publiés » ; vide : elle se remplit. */
  fermee: string | null;
  type_evaluation: string;
  periode: string;
  date: string;
  libelle: string | null;
  note_sur: string;
  compte_dans_moyenne: boolean;
}

export interface PeriodeDuCours {
  libelle: string;
  du: string;
  au: string;
  dates: string;
  ouverte: boolean;
  en_cours: boolean;
  date_proposee: string;
}

export interface NotesDuCours {
  attribution: string;
  titre: string;
  evaluations: EvaluationDuCours[];
  types: { code: string; libelle: string }[];
  periodes: PeriodeDuCours[];
  periode_proposee: string | null;
  date_proposee: string;
  note_sur_proposee: string;
  creation_impossible: string | null;
}

export interface LigneDeNotes {
  inscription: string;
  nom_affiche: string;
  statut: StatutNote;
  valeur: string | null;
  version: number | null;
  peut_justifier: boolean;
  peut_dispenser: boolean;
}

export interface FeuilleDeNotes {
  evaluation: string;
  attribution: string;
  titre: string;
  sous_titre: string;
  note_sur: string;
  type_evaluation: string;
  periode: string;
  date: string;
  libelle: string | null;
  compte_dans_moyenne: boolean;
  lignes: LigneDeNotes[];
  compte: string;
  ouverte: boolean;
  fermee: string | null;
}

export interface BilanSaisie {
  enregistrees: { inscription: string; version: number | null }[];
  refus: { inscription: string; code: string; message: string }[];
}

// --- Encaisser (crates/coeur/src/vues/caisse.rs, B4 D-062) -----------------------------------
export interface EleveACaisse {
  inscription: string;
  nom_affiche: string;
  detail: string;
  matricule: string | null;
}

export interface FraisACaisse {
  frais: string;
  choisi: boolean;
  libelle: string;
  du: string;
  verse: string;
  reste: string;
  etat: string;
  en_retard: boolean;
  regle: boolean;
}

export interface EleveEncaisse {
  inscription: string;
  nom_affiche: string;
  classe: string | null;
  frais: FraisACaisse[];
  reste: string;
  reste_gnf: number;
  retard: string | null;
  autres_annees: { inscription: string; phrase: string; bouton: string }[];
}

export interface EnvoiPaiement {
  annee: string;
  montant: number;
  lignes: { frais: string; montant: number }[];
}

export interface Encaissement {
  titre: string;
  eleves: EleveEncaisse[];
  reste_total: string;
  reste_total_gnf: number;
  reste_choisi: string;
  reste_choisi_gnf: number;
  modes: { code: string; libelle: string; reference_obligatoire: boolean }[];
  payeur_propose: string;
  tuteur: string | null;
  repartition: { eleve: string; libelle: string; montant: string }[];
  depassement: string | null;
  envoi: EnvoiPaiement | null;
  bouton: string | null;
}

export interface RecuAEcran {
  ecole: string;
  numero: string;
  date: string;
  montant: string;
  en_lettres: string;
  mode: string;
  payeur: string;
  encaisse_par: string;
  lignes: { eleve: string; libelle: string; montant: string }[];
  duplicata: boolean;
  annule: string | null;
}

// --- Fiche de l'élève (B5, D-063) ---------------------------------------------------------
export interface EleveATrouver {
  eleve: string;
  inscription: string;
  nom_affiche: string;
  detail: string;
  matricule: string | null;
}
export interface PastilleFiche {
  code: string;
  phrase: string;
  nombre: number;
  montant: number | null;
  ecran: string;
}
export interface ContactPrincipal {
  nom_affiche: string;
  lien_texte: string;
  telephone_affiche: string | null;
}
export interface TuteurDeFiche {
  nom_affiche: string;
  lien: string;
  telephone: string | null;
  principal: boolean;
  portail: boolean;
  compte: string | null;
}
export interface AnneeDeParcours {
  annee: string;
  classe: string | null;
  situation: string;
  examen: string | null;
}
export interface FicheEleve {
  eleve: string;
  inscription: string;
  nom_affiche: string;
  identite: string;
  matricule: string | null;
  annee: string;
  classe: string | null;
  situation: string | null;
  pastilles: PastilleFiche[];
  contact: ContactPrincipal | null;
  naissance: string | null;
  parents: string | null;
  tuteurs: TuteurDeFiche[];
  parcours: AnneeDeParcours[];
  peut_modifier: boolean;
  // Les liens d'un contact à ajouter ; vide si la personne ne peut pas.
  liens: { code: string; libelle: string }[];
}

/** Une part remplie (0 à 100) et sa phrase, écrites par le moteur (D-104). */
export interface Jauge {
  part: number;
  libelle: string;
  ton: "bon" | "attention" | "neutre";
}

// --- Liste des élèves (B6, D-064) ---------------------------------------------------------
export type Groupe = "inscrits" | "filles" | "garcons" | "sans_classe" | "en_retard" | "partis";
export interface CarteFiltre {
  groupe: Groupe;
  titre: string;
  nombre: string;
  detail: string | null;
  ton: "bon" | "attention" | "alerte" | "neutre";
  actif: boolean;
}
export interface ClasseFiltre {
  classe: string;
  libelle: string;
}
export interface LigneEleve {
  eleve: string;
  inscription: string;
  nom_affiche: string;
  matricule: string | null;
  sexe: string;
  age: string | null;
  classe: string | null;
  contact: string | null;
  etat: { texte: string; ton: "bon" | "attention" | "alerte" | "neutre" } | null;
}
export interface ListeEleves {
  titre: string;
  resume: string;
  cartes: CarteFiltre[];
  classes: ClasseFiltre[];
  lignes: LigneEleve[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
}

// --- Inscrire un élève (B7, D-065) ------------------------------------------------------
export interface Choix {
  code: string;
  libelle: string;
}
export interface NiveauAChoisir {
  code: string;
  libelle: string;
  cycle: string;
  series: Choix[];
  effectif: string;
}
export interface FormulaireInscription {
  titre: string;
  niveaux: NiveauAChoisir[];
  liens: Choix[];
  date_entree: string;
  debut: string;
  fin: string;
  bloque: string | null;
}
export interface EleveSemblable {
  eleve: string;
  nom_affiche: string;
  detail: string;
  deja_inscrit: boolean;
  deja: string | null;
}
export interface InscriptionFaite {
  eleve: string;
  inscription: string;
  titre: string;
  details: string[];
  avertissements: string[];
}

// « Répartir dans les classes » (B8, D-066)
export interface ClasseDuNiveau { classe: string; nom: string; detail: string; places: Jauge | null }
export interface NiveauARepartir {
  niveau: string;
  serie: string | null;
  libelle: string;
  attente: number;
  detail: string;
  sans_contact: string | null;
  classes: ClasseDuNiveau[];
}
export interface CritereAChoisir { code: string; libelle: string; aide: string; contraire: string | null; propose: boolean }
export interface TableauRepartition {
  titre: string;
  resume: string;
  niveaux: NiveauARepartir[];
  criteres: CritereAChoisir[];
  regle: string;
  bloque: string | null;
}
export interface LigneProposee { inscription: string; nom_affiche: string; detail: string; classe: string | null; raison: string | null }
export interface ClasseApercu { classe: string; nom: string; avant: string; apres: string; ajout: string; depasse: string | null; places: Jauge | null }
export interface Apercu { resume: string; lignes: LigneProposee[]; classes: ClasseApercu[]; a_part: string[]; a_placer: number }
export interface RepartitionFaite { titre: string; details: string[]; refus: string[]; avertissements: string[] }

// « Ma caisse » (B9, D-067)
export interface RecuDuJour {
  paiement: string;
  version: number;
  numero: string;
  quand: string;
  payeur: string;
  eleves: string;
  montant: string;
  mode: string;
  annule: string | null;
  peut_annuler: boolean;
}
export interface CarteCaisse { titre: string; valeur: string; detail: string; ton: "neutre" | "bon" | "attention" }
export interface ArreteDuJour {
  etat: "a_faire" | "remis" | "valide";
  consigne: string;
  message: string | null;
  ton: "neutre" | "bon" | "attention";
  especes_comptees: number | null;
  commentaire: string | null;
  modifiable: boolean;
  a_refaire: boolean;
}
export interface MaCaisse {
  titre: string;
  resume: string;
  cartes: CarteCaisse[];
  recus: RecuDuJour[];
  vide: string | null;
  arrete: ArreteDuJour | null;
  bloque: string | null;
}

// « Arrêtés à valider » (B10, D-068)
export interface ArreteAValider {
  arrete: string;
  version: number;
  caissier: string;
  jour: string;
  attendues: string;
  comptees: string;
  autres: string | null;
  recus: string;
  ecart: string;
  ton: "bon" | "attention";
  commentaire: string | null;
  a_refaire: string | null;
  valide: boolean;
  validation: string | null;
}
export interface CarteArretes { titre: string; valeur: string; detail: string; ton: "neutre" | "bon" | "attention" }
export interface ArretesAValider {
  titre: string;
  resume: string;
  cartes: CarteArretes[];
  a_valider: ArreteAValider[];
  valides: ArreteAValider[];
  vide: string | null;
  fait: string | null;
  bloque: string | null;
}

// « Impayés » (B11, D-069)
export type GroupeImpaye = "tous" | "poursuivis" | "bulletin" | "reinscription" | "derogation";
export type Consequence = "alerte" | "bloquer_delivrance_bulletin" | "bloquer_reinscription" | "signaler_exclusion";
export interface AnneeChoix { annee: string; libelle: string; choisie: boolean }
export interface CarteImpaye { groupe: GroupeImpaye; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface PastilleImpaye { texte: string; ton: string }
export interface DerogationLigne { derogation: string; version: number; texte: string }
export interface ChoixDerogation { consequence: Consequence; libelle: string }
export interface LigneImpaye {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  matricule: string | null;
  classe: string;
  contact: string | null;
  impaye: string;
  restant: string;
  depuis: string | null;
  consequences: PastilleImpaye[];
  derogations: DerogationLigne[];
  a_deroger: ChoixDerogation[];
  ecrire_a: string | null;
  message: string | null;
}
export interface EcranImpayes {
  titre: string;
  resume: string;
  annees: AnneeChoix[];
  annee: string | null;
  sans_regle: string | null;
  arrieres: string | null;
  cartes: CarteImpaye[];
  classes: { classe: string; libelle: string }[];
  lignes: LigneImpaye[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  peut_encaisser: boolean;
  peut_deroger: boolean;
  peut_ecrire: boolean;
  fait: string | null;
  bloque: string | null;
}

// « Frais d'un élève » (B12, D-070)
export interface EleveAFrais { inscription: string; nom_affiche: string; detail: string }
export interface CarteFrais { titre: string; valeur: string; detail: string; ton: string }
export interface ReductionLigne { reduction: string; version: number; texte: string; annulee: string | null }
export interface EcheanceLigne { libelle: string; date: string; date_limite: string; montant: string; valeur: number; etat: string; ton: string }
export interface FraisLigne {
  frais: string;
  version: number;
  libelle: string;
  categorie: string;
  montant: string;
  resume: string;
  paye: Jauge | null;
  reductions: ReductionLigne[];
  echeances: EcheanceLigne[];
  sans_echeancier: string | null;
  cible: string;
  annule: string | null;
  peut_annuler: boolean;
  annulation_impossible: string | null;
  peut_reduire: boolean;
  peut_echeancier: boolean;
}
export interface FraisAAjouter { code: string; libelle: string }
export interface TypeReductionChoix { code: string; libelle: string; unite: string; valeur_defaut: number | null }
export interface FraisEleve {
  titre: string;
  manquants: string | null;
  inscription: string | null;
  eleve: string | null;
  detail: string | null;
  cartes: CarteFrais[];
  frais: FraisLigne[];
  a_ajouter: FraisAAjouter[];
  types_reduction: TypeReductionChoix[];
  fratrie: string | null;
  peut_gerer: boolean;
  peut_reduire: boolean;
  peut_encaisser: boolean;
  vide: string | null;
  fait: string | null;
  bloque: string | null;
}

// --- « Absences à suivre » (B13, D-071) ---
export type GroupeSuivi = "a_traiter" | "deposes" | "seuil" | "decidees";
export type StatutAbsence = "non_justifiee" | "en_attente" | "justifiee" | "refusee";
export interface CarteSuivi { groupe: GroupeSuivi; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface ChoixSuivi { code: string; libelle: string }
export interface LigneSuivi {
  absence: string;
  version: number;
  inscription: string;
  eleve: string;
  nom_affiche: string;
  matricule: string | null;
  classe: string;
  quand: string;
  quoi: string;
  statut: StatutAbsence;
  etat: string;
  ton: string;
  motif: string | null;
  motif_code: string | null;
  justificatif: string | null;
  delai: string | null;
  delai_depasse: boolean;
  peut_justifier: boolean;
  peut_deposer: boolean;
  peut_refuser: boolean;
  pourquoi_pas: string | null;
  au_dessus_du_seuil: boolean;
  demande_parent: string | null;
  contact: string | null;
  ecrire_a: string | null;
  message: string | null;
}
export interface EcranSuivi {
  titre: string;
  resume: string;
  sans_appel: string | null;
  seuil: string | null;
  cartes: CarteSuivi[];
  classes: ClasseFiltre[];
  motifs: ChoixSuivi[];
  justificatifs: ChoixSuivi[];
  lignes: LigneSuivi[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  peut_justifier: boolean;
  peut_ecrire: boolean;
  fait: string | null;
  bloque: string | null;
}

// --- « Écrire aux parents » (B14, D-072) ---
export type PublicMessage = "tuteurs_eleve" | "classe" | "niveau" | "cycle" | "ecole" | "enseignants" | "personnel";
export type CanalExterne = "sms" | "whatsapp" | "email";
export interface ChampChoix { code: string; libelle: string }
export interface PublicChoix { public: PublicMessage; libelle: string; aide: string; champs: ChampChoix[] }
export interface ModeleChoix { nom: string; objet: string | null; contenu: string }
export interface CanalChoix { canal: CanalExterne; libelle: string }
export interface CibleChoix { id: string; libelle: string }
export interface EleveTrouveMessage { inscription: string; libelle: string }
export interface MessageLigne { message: string; version: number; titre: string; detail: string; annule: boolean }
export interface ApercuMessage { objet: string | null; contenu: string; lignes: string[] }
export interface EcranEcrire {
  titre: string;
  aide: string;
  publics: PublicChoix[];
  classes: ClasseFiltre[];
  niveaux: CibleChoix[];
  cycles: CibleChoix[];
  modeles: ModeleChoix[];
  canaux: CanalChoix[];
  sans_canal: string | null;
  derniers: MessageLigne[];
  fait: string | null;
  bloque: string | null;
}

// --- « Incidents » (B15, D-073) ---
export type GroupeIncident = "a_traiter" | "traites" | "sans_suite" | "tous";
export type RoleImplication = "auteur" | "victime" | "temoin";
export type StatutIncident = "signale" | "traite" | "classe_sans_suite";
export interface CarteIncident { groupe: GroupeIncident; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface ChoixIncident { code: string; libelle: string }
export interface ImpliqueLigne {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  classe: string;
  role: RoleImplication;
  role_libelle: string;
  commentaire: string | null;
  sanctions: string[];
  peut_retirer: boolean;
  ecrire_a: string | null;
  message: string | null;
}
export interface LigneIncident {
  incident: string;
  version: number;
  titre: string;
  gravite: string;
  ton_gravite: string;
  quand: string;
  description: string;
  signale: string;
  etat: string;
  ton: string;
  impliques: ImpliqueLigne[];
  sans_eleve: string | null;
  peut_classer: boolean;
  peut_completer: boolean;
}
export interface EcranIncidents {
  titre: string;
  resume: string;
  alertes: AlerteLigne[];
  alertes_suite: SuiteAlertes | null;
  cartes: CarteIncident[];
  classes: ClasseFiltre[];
  types: ChoixIncident[];
  roles: ChoixIncident[];
  sans_type: string | null;
  peut_adopter: boolean;
  peut_signaler: boolean;
  aujourd_hui: string;
  lignes: LigneIncident[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}
export interface EleveTrouveIncident { inscription: string; libelle: string }

// --- « Sanctions » (B16, D-074) ---
export type GroupeSanction = "a_suivre" | "en_cours" | "executees" | "annulees" | "toutes";
export type MoyenInformation = "convocation" | "appel" | "courrier" | "portail" | "autre";
export interface CarteSanction { groupe: GroupeSanction; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface TypeChoixSanction { code: string; libelle: string; dates: boolean; definitive: boolean; tuteur: boolean; aide: string }
export interface ChoixSanction { code: string; libelle: string }
export interface SuiteAlertes { visibles: number; libelle: string }
export interface AlerteLigne { inscription: string; texte: string; libelle: string }
export interface RecoursLigne { demande: string; texte: string; peut_trancher: boolean }
export interface LigneSanction {
  sanction: string;
  version: number;
  eleve: string;
  nom_affiche: string;
  classe: string;
  titre: string;
  niveau: string;
  ton_niveau: string;
  quand: string | null;
  motif: string;
  decidee: string;
  etat: string;
  ton: string;
  tuteur: string | null;
  tuteur_a_informer: boolean;
  visible: string;
  annulation: string | null;
  recours: RecoursLigne | null;
  peut_informer: boolean;
  peut_annuler: boolean;
}
export interface EcranSanctions {
  titre: string;
  resume: string;
  alertes: AlerteLigne[];
  alertes_suite: SuiteAlertes | null;
  cartes: CarteSanction[];
  classes: ClasseFiltre[];
  types: TypeChoixSanction[];
  moyens: ChoixSanction[];
  sans_type: string | null;
  peut_adopter: boolean;
  peut_prononcer: boolean;
  aujourd_hui: string;
  lignes: LigneSanction[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}
export interface EleveTrouveSanction { inscription: string; libelle: string; incidents: ChoixSanction[]; conseils: ChoixSanction[] }

// --- « Conseils de discipline » (B17, D-075) ---
export type GroupeConseil = "a_prononcer" | "suivis" | "tous";
export interface CarteConseil { groupe: GroupeConseil; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface ChoixConseil { code: string; libelle: string }
export interface LigneConseil {
  conseil: string;
  inscription: string;
  eleve: string;
  nom_affiche: string;
  classe: string;
  titre: string;
  membres: string;
  tuteur: string;
  tuteur_present: boolean;
  eleve_entendu: string;
  entendu: boolean;
  avis: string;
  proposition: string;
  suite: string;
  ton: string;
  peut_prononcer: boolean;
}
export interface EcranConseils {
  titre: string;
  resume: string;
  cartes: CarteConseil[];
  classes: ClasseFiltre[];
  types: ChoixConseil[];
  peut_tenir: boolean;
  aujourd_hui: string;
  veille: string;
  lignes: LigneConseil[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}
export interface EleveTrouveConseil { inscription: string; libelle: string; incidents: ChoixConseil[] }

// --- « Notes de conduite » (B18, D-076) ---
export type GroupeConduite = "tous" | "a_noter" | "notes" | "avec_incidents";
export interface CarteConduite { groupe: GroupeConduite; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface LigneConduiteVue {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  valeur: string;
  appreciation: string;
  version: number | null;
  rappel: string | null;
  ton_rappel: string;
}
export interface EcranConduite {
  titre: string;
  resume: string;
  inactive: string | null;
  peut_activer: boolean;
  regle: string;
  classes: ClasseChoix[];
  classe: string | null;
  periodes: { periode: string; libelle: string }[];
  periode: string | null;
  bareme: string;
  note_sur: string;
  aide: string;
  fermee: string | null;
  cartes: CarteConduite[];
  lignes: LigneConduiteVue[];
  compte: string;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  refus: { nom_affiche: string; message: string }[];
  bloque: string | null;
}

// --- « Voir l'emploi du temps » (B19, D-077) ---
export type VoirEdt = "classe" | "enseignant" | "salle" | "moi";
export interface CaseSeance { matiere: string; detail: string; salle: string | null; etat: string | null; ton: string; barree: boolean; note: string | null }
export interface EcranEdt {
  titre: string;
  resume: string;
  voir: VoirEdt;
  choix_voir: { voir: VoirEdt; libelle: string }[];
  classes: { id: string; libelle: string }[];
  enseignants: { id: string; libelle: string }[];
  salles: { id: string; libelle: string }[];
  classe: string | null;
  enseignant: string | null;
  salle: string | null;
  lundi: string;
  precedente: string;
  suivante: string;
  cette_semaine: boolean;
  version: string | null;
  changements: string | null;
  jours: { date: string; libelle: string; aujourd_hui: boolean; sans_cours: string | null }[];
  rangees: { heures: string; cases: CaseSeance[][] }[];
  propositions: { version: string; libelle: string; detail: string }[];
  proposition: string | null;
  avis: { texte: string; etat: string; ton: string; reponse: string | null }[];
  vide: string | null;
  bloque: string | null;
}

// « Changements du jour » (B20, D-078).
export type GroupeChangement = "a_decider" | "changees" | "toutes";
export interface CarteChangement { groupe: GroupeChangement; titre: string; nombre: string; detail: string; ton: string; actif: boolean }
export interface LigneChangement {
  seance: string;
  modification: string | null;
  absence: string | null;
  heures: string;
  classe: string;
  matiere: string;
  enseignant: string;
  salle: string | null;
  alerte: string | null;
  etat: string | null;
  ton: string;
  barree: boolean;
  note: string | null;
  peut_changer: boolean;
  peut_retirer: boolean;
}
export interface EcranChangements {
  titre: string;
  resume: string;
  date: string;
  jour: string;
  veille: string;
  lendemain: string;
  aujourd_hui: boolean;
  cartes: CarteChangement[];
  classes: ClasseFiltre[];
  lignes: LigneChangement[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}
export interface Remplacant { enseignant: string; nom: string; raison: string }
export interface MomentLibre { date: string; creneau_debut: string; creneau_fin: string | null; libelle: string }
export interface SalleLibre { salle: string; libelle: string }
export interface OptionsSeance { titre: string; remplacants: Remplacant[]; moments: MomentLibre[]; salles: SalleLibre[] }

// « Construire l'emploi du temps » (B21, D-079 à D-081).
export type EtapeConstruire = "horaires" | "enseignants" | "semaine" | "publication";
export interface PauseJournee { apres: number; duree: number }
export interface EtapeVue { etape: EtapeConstruire; titre: string; detail: string; faite: boolean; active: boolean }
export interface JourSemaine { jour: number; nom: string; court: string }
export interface LigneHoraire { debut: string; fin: string; heures: string; libelle: string; pause: boolean; jours: (string | null)[] }
export type CibleGrille = { genre: "cycle" | "niveau"; code: string } | { genre: "classe"; classe: string };
export interface GroupeCibles { titre: string; choix: { cible: CibleGrille; libelle: string; suit: string | null }[] }
export interface VueEnseignants {
  modifiable: boolean;
  classes: { classe: string; libelle: string }[];
  classe: string | null;
  numero: number;
  maitre: string | null;
  organisation: string;
  avant_confier: string;
  matieres: { matiere: string; libelle: string; heures: string; enseignant: string | null; role: string; ton: string }[];
  enseignants: { enseignant: string; libelle: string; prevenir: string | null }[];
  manque: string | null;
  vide: string | null;
}
export interface VueHoraires {
  grilles: { grille: string; libelle: string; toute_l_ecole: boolean; pour: string; cibles: CibleGrille[] }[];
  grille: string | null;
  lignes: LigneHoraire[];
  sans_commun: boolean;
  cibles: GroupeCibles[];
  modele: { jours: number[]; debut: string; duree: number; nombre: number; pauses: PauseJournee[] } | null;
  manque: string | null;
  peut_reprendre: boolean;
  vide: string | null;
}
export interface ChoixVersion { version: string; libelle: string }
export interface SeancePlacee {
  seance: string;
  matiere: string;
  enseignant: string;
  salle: string | null;
  salle_choisie: string | null;
  quand: string;
  fixee: boolean;
  suite: boolean;
  conflits: string[];
}
export interface CaseSemaine {
  creneau: string | null;
  quand: string;
  libre: boolean;
  durees: { creneau_fin: string; libelle: string }[];
  seances: SeancePlacee[];
}
export interface MatiereAPlacer { attribution: string; matiere: string; enseignant: string; specialiste: boolean; avancement: string; reste: string; ton: string }
export interface VueSemaine {
  versions: ChoixVersion[];
  version: string | null;
  numero: number;
  statut: string;
  ton: string;
  modifiable: boolean;
  figee: string | null;
  avant_generer: string;
  classes: { classe: string; libelle: string }[];
  classe: string | null;
  horaire: string | null;
  rangees: { heures: string; pause: string | null; cases: CaseSemaine[] }[];
  matieres: MatiereAPlacer[];
  salles: { salle: string; libelle: string }[];
  conflits: string[];
  etat_conflits: string;
  complete: boolean;
  remarques: string[];
  depart: ChoixVersion | null;
  nom_propose: string;
  date_proposee: string;
  vide: string | null;
}
export interface AvisRecu { avis: string; enseignant: string; texte: string; recu: string; etat: string; ton: string; reponse: string | null; a_traiter: boolean }
export interface VuePublication {
  version: string;
  numero: number;
  libelle: string;
  date_debut: string;
  periode: string;
  statut: string;
  ton: string;
  resume: string;
  modifiable: boolean;
  en_consultation: boolean;
  consultation: string;
  sans_compte: string | null;
  avis: AvisRecu[];
  sans_avis: string | null;
  controles: { titre: string; details: string[]; ton: string }[];
  empeche: string | null;
  montrable: boolean;
  avant_publier: string[];
}
export interface EcranConstruire {
  titre: string;
  resume: string;
  etapes: EtapeVue[];
  etape: EtapeConstruire;
  jours: JourSemaine[];
  horaires: VueHoraires;
  enseignants: VueEnseignants;
  semaine: VueSemaine;
  publication: VuePublication | null;
  fait: string | null;
  a_regler: string[];
  bloque: string | null;
}

// « Indisponibilités » (B23, D-082).
export type GroupeIndisponibilite = "a_regler" | "en_cours" | "terminees";
export type MomentDuJour = "journee" | "matin" | "apres_midi" | "heures";
export interface EcranIndisponibilites {
  titre: string;
  resume: string;
  direction: boolean;
  cartes: { groupe: GroupeIndisponibilite; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  enseignants: { valeur: string; libelle: string }[];
  jours: { valeur: number; libelle: string }[];
  moments: { valeur: MomentDuJour; libelle: string }[];
  blocs: {
    nom: string;
    lignes: {
      id: string;
      jour: string;
      heures: string;
      periode: string;
      commentaire: string | null;
      genes: string[];
      a_regler_le: string | null;
      conseil: string | null;
    }[];
  }[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  a_savoir: string | null;
  bloque: string | null;
}
export interface DeclarerIndisponibilite {
  enseignant: string | null;
  jours: number[];
  moment: MomentDuJour;
  heure_debut: string | null;
  heure_fin: string | null;
  date_debut: string | null;
  date_fin: string | null;
  commentaire: string | null;
}

// « Absences des enseignants » (B24, D-083). `absences` : [désignation, version], jamais montré.
export type GroupeAbsenceEnseignant = "aujourd_hui" | "a_examiner" | "a_venir" | "toutes";
export type MomentAbsence = "journee" | "matin" | "apres_midi";
export interface LigneAbsenceEnseignant {
  absences: [string, number][];
  nom: string;
  quoi: string | null;
  quand: string;
  du: string;
  au: string;
  etat: string;
  ton: string;
  motif: string | null;
  motif_code: string | null;
  commentaire: string | null;
  cours: string | null;
  a_regler_le: string | null;
  peut_justifier: boolean;
  peut_refuser: boolean;
}
export interface EcranAbsencesEnseignants {
  titre: string;
  resume: string;
  direction: boolean;
  cartes: { groupe: GroupeAbsenceEnseignant; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  enseignants: { valeur: string; libelle: string }[];
  motifs: { valeur: string; libelle: string }[];
  moments: { valeur: MomentAbsence; libelle: string }[];
  date_proposee: string | null;
  bilan: string | null;
  lignes: LigneAbsenceEnseignant[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  a_savoir: string | null;
  a_savoir_le: string | null;
  bloque: string | null;
}
export interface SignalerAbsence {
  enseignant: string;
  type: "absence" | "retard";
  du: string;
  au: string | null;
  moment: MomentAbsence;
  minutes: number | null;
  motif: string | null;
  commentaire: string | null;
}

// « Dispenses » (B25, D-084). `dispense` et `version` : jamais montrés.
export type GroupeDispense = "en_cours" | "a_noter" | "a_venir" | "terminees";
export interface LigneDispense {
  dispense: string;
  version: number;
  nom: string;
  classe: string;
  matiere: string;
  quand: string;
  reste: string | null;
  date_debut: string;
  date_fin: string;
  motif: string;
  justificatif: string;
  justificatif_code: string;
  etat: string;
  ton: string;
  a_noter: string | null;
  notes: string | null;
}
export interface EcranDispenses {
  titre: string;
  resume: string;
  cartes: { groupe: GroupeDispense; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: { classe: string; libelle: string }[];
  justificatifs: { code: string; libelle: string }[];
  peut_noter: boolean;
  lignes: LigneDispense[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  a_savoir: string | null;
  bloque: string | null;
}
export interface EleveADispenser {
  inscription: string;
  libelle: string;
  matieres: { code: string; libelle: string }[];
  debut: string;
  premier_jour: string;
  dernier_jour: string;
  fins: { libelle: string; date: string }[];
  empeche: string | null;
}

// « Départs et exeats » (B49, D-109). Identifiants : jamais montrés.
export type GroupeDepart = "a_decider" | "exeats" | "arrets" | "tous";
export type RaisonDepart = "autre_ecole" | "arret" | "annee_prochaine";
export interface EcranDeparts {
  titre: string;
  resume: string;
  cartes: { groupe: GroupeDepart; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: { classe: string; libelle: string }[];
  lignes: {
    inscription: string;
    transfert: string | null;
    nom_affiche: string;
    detail: string;
    quand: string;
    etat: string;
    ton: string;
    a_noter: boolean;
  }[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  ouvrir: { inscription: string; transfert: string | null } | null;
  bloque: string | null;
}
export interface EleveDepart {
  inscription: string;
  transfert: string | null;
  parti: boolean;
  libelle: string;
}
export interface FeuilleDepart {
  inscription: string;
  transfert: string | null;
  nom_affiche: string;
  detail: string;
  raisons: { raison: RaisonDepart; titre: string; detail: string }[];
  date: string;
  date_min: string;
  date_max: string;
  date_fixe: boolean;
  aide_date: string | null;
  motif: string;
  contact: string | null;
  signaux: string[];
  empeche: string | null;
}
export interface FicheDepart {
  inscription: string;
  transfert: string | null;
  eleve: string;
  nom_affiche: string;
  detail: string;
  etat: string;
  ton: string;
  lignes: { titre: string; texte: string }[];
  dossier: string[];
  alerte: string | null;
  peut_imprimer: boolean;
  peut_exeat: boolean;
  annulable: { bouton: string; phrase: string; motif: boolean; version: number } | null;
}
export interface PapierExeat {
  ecole: string;
  lieu: string | null;
  annee: string;
  code: string;
  texte: string;
  lignes: { titre: string; texte: string }[];
  dossier: string;
  fait_le: string;
}

// « Recevoir un élève transféré » (B50, D-110). Identifiants : jamais montrés.
export type GroupeArrivee = "a_completer" | "a_verifier" | "toutes";
export type Reception = { exeat: string } | { fin_annee: string };
export interface LigneTitre {
  titre: string;
  texte: string;
}
export interface EcranArrivees {
  titre: string;
  resume: string;
  cartes: { groupe: GroupeArrivee; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: ClasseFiltre[];
  lignes: { reception: Reception; nom_affiche: string; detail: string; quand: string; etat: string; ton: string }[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  peut_recevoir: boolean;
  sans_code: string | null;
  taille_max: number;
  trop_gros: string;
  fait: string | null;
  ouvrir: Reception | null;
  bloque: string | null;
}
export interface FeuilleArrivee {
  dossier: string;
  nom_affiche: string;
  identite: string;
  lignes: LigneTitre[];
  contenu: string[];
  signaux: string[];
  empeche: string | null;
  deja: Reception | null;
  annees: { annee: string; libelle: string; detail: string }[];
  annee: string | null;
  semblables: { eleve: string; nom_affiche: string; detail: string; inscrit: boolean; choisi: string }[];
  rejoint: string | null;
  niveaux: FormulaireInscription["niveaux"];
  niveau: string;
  serie: string;
  date: string;
  date_min: string;
  date_max: string;
  liens: { code: string; libelle: string }[];
}
export interface FicheArrivee {
  reception: Reception;
  eleve: string;
  inscription: string;
  nom_affiche: string;
  detail: string;
  etat: string;
  ton: string;
  lignes: LigneTitre[];
  reste: { texte: string; bouton: string | null; ecran: string | null }[];
  liens: { code: string; libelle: string }[];
  controle: { titre: string; ton: string; lignes: string[]; peut_reprendre: boolean; vu: boolean } | null;
  bulletins: LigneTitre[];
  matieres: { titre: string; texte: string; hors: boolean }[];
  aide_notes: string | null;
  absences: string | null;
  retirer: string | null;
}

// « Moyennes de la classe » (B26, D-085). Identifiants : jamais montrés.
export type GroupeMoyennes = "tous" | "atteinte" | "en_dessous" | "a_completer";
export type OrdreMoyennes = "rang" | "nom";
export interface MatiereDeClasse {
  libelle: string;
  coefficient: string;
  moyenne: string | null;
  part: number | null;
  etat: string | null;
  ton: string;
  saisir: string | null;
}
export interface LigneMoyenne {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  rang: string | null;
  moyenne: string | null;
  mention: string | null;
  ton: string;
  manque: string | null;
  matieres: {
    libelle: string;
    coefficient: string;
    moyenne: string | null;
    rang: string | null;
    classe: string | null;
    manque: string | null;
  }[];
}
export interface EcranMoyennes {
  titre: string;
  resume: string;
  classes: ClasseChoix[];
  classe: string | null;
  periodes: { periode: string; libelle: string }[];
  periode: string | null;
  definitives: boolean;
  nature: string;
  reperes: { moyenne: string; plus_haute: string; plus_basse: string; bareme: string } | null;
  matieres: MatiereDeClasse[];
  cartes: { groupe: GroupeMoyennes; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  ordre: OrdreMoyennes;
  lignes: LigneMoyenne[];
  compte: string;
  vide: string | null;
  filtre: boolean;
  bloque: string | null;
}

// « Clôturer la période » (B27, D-086). Identifiants : jamais montrés.
export type GroupeCloture = "toutes" | "a_completer" | "pretes" | "rouvertes" | "sans_bulletin";
export interface ClasseCloture {
  classe: string;
  libelle: string;
  etat: string;
  ton: string;
  manques: string[];
  infos: string[];
  en_cours: { reouverture: string; phrase: string } | null;
  peut_rouvrir: boolean;
  peut_terminer: boolean;
}
export interface EcranCloture {
  titre: string;
  resume: string;
  periodes: { periode: string; libelle: string }[];
  periode: string | null;
  cloturee: boolean;
  nature: string;
  a_cloturer: { a_savoir: string[]; bouton: string; manquantes_vues: number } | null;
  rouvrir_a_savoir: string[];
  cartes: { groupe: GroupeCloture; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: ClasseCloture[];
  vide: string | null;
  filtre: boolean;
  bloque: string | null;
  fait: string | null;
}

// Une classe à choisir, avec son cycle et son niveau. Identifiant : jamais montré.
export interface ClasseChoix {
  classe: string;
  libelle: string;
  groupe: string;
}

// « Bulletins » (B28, D-087). Identifiants : jamais montrés.
export type GroupeBulletins = "tous" | "a_apprecier" | "distingues" | "retenus";
export interface EcranBulletins {
  titre: string;
  resume: string;
  classes: ClasseChoix[];
  classe: string | null;
  periodes: { periode: string; libelle: string }[];
  periode: string | null;
  cartes: { groupe: GroupeBulletins; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  propositions: { titre: string; phrases: string[]; bouton: string } | null;
  imprimer: string | null;
  lignes: {
    bulletin: string;
    nom_affiche: string;
    rang: string | null;
    moyenne: string | null;
    mention: string | null;
    ton: string;
    appreciation: string | null;
    a_faire: string | null;
    distinction: string | null;
    retenu: boolean;
  }[];
  compte: string;
  vide: string | null;
  suite: { ecran: string; bouton: string } | null;
  filtre: boolean;
  bloque: string | null;
  fait: string | null;
}
export interface Feuille {
  bulletin: string;
  version: number;
  eleve: string;
  ecole: string;
  titre: string;
  annee: string;
  classe: string;
  niveau: string;
  nom_affiche: string;
  matricule: string | null;
  avec_rang: boolean;
  matieres: {
    ligne: string;
    version: number;
    matiere: string;
    coefficient: string | null;
    moyenne: string | null;
    note: string | null;
    rang: string | null;
    moyenne_classe: string | null;
    enseignant: string | null;
    appreciation: string | null;
    modifiable: boolean;
  }[];
  moyenne: string | null;
  bareme: string;
  rang: string | null;
  reperes: string | null;
  mention: string | null;
  distinction: string | null;
  conduite: string | null;
  assiduite: string[];
  sanctions: string[];
  appreciation: string | null;
  fait_le: string;
  retenu: string | null;
  archives: string | null;
  peut_apprecier: boolean;
  proposition: string | null;
  a_revoir: string | null;
  peut_distinguer: boolean;
  distinctions: { code: string; libelle: string }[];
  distinction_choisie: string | null;
  distinction_motif: string | null;
}

// « Décisions de fin d'année » (B29, D-088). Identifiants et codes : jamais montrés.
export type GroupeDecisions = "tous" | "a_decider" | "admis" | "redoublent" | "en_attente" | "a_revoir";
export type DecisionFinAnnee = "admis" | "redouble" | "en_attente_examen";
export interface Ailleurs {
  annee: string;
  classe: string | null;
  phrase: string;
  bouton: string;
}
export interface LigneFinAnnee {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  rang: string | null;
  moyenne: string | null;
  periodes: { libelle: string; moyenne: string }[];
  etat: string | null;
  ton: string;
  signaux: string[];
  infos: string[];
  observation: string | null;
  a_decider: boolean;
  modifiable: boolean;
  decision: DecisionFinAnnee | null;
  niveau: string | null;
  serie: string | null;
  version: number | null;
}
export interface EcranFinAnnee {
  titre: string;
  resume: string;
  annees: { annee: string; libelle: string; choisie: boolean }[];
  annee: string | null;
  classes: ClasseChoix[];
  classe: string | null;
  nature: string;
  suite: { ecran: string; bouton: string } | null;
  ailleurs: Ailleurs[];
  a_confirmer: { appel: string; a_savoir: string[]; bouton: string; vues: { inscription: string; decision: DecisionFinAnnee }[] } | null;
  definitif: string | null;
  choix: { decision: DecisionFinAnnee; libelle: string }[];
  niveaux: { code: string; libelle: string; series: { code: string; libelle: string }[] }[];
  cartes: { groupe: GroupeDecisions; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LigneFinAnnee[];
  compte: string;
  vide: string | null;
  filtre: boolean;
  bloque: string | null;
  fait: string | null;
}

// « Réinscriptions » (B30, D-089). Identifiants et codes : jamais montrés.
export type GroupeReinscription = "tous" | "a_reinscrire" | "reinscrits" | "bloques" | "pas_encore" | "quittent";
export interface ChoixReinscription {
  inscription: string;
  niveau: string | null;
  serie: string | null;
}
export interface LigneReinscription extends ChoixReinscription {
  eleve: string;
  nom_affiche: string;
  detail: string;
  etat: string;
  ton: string;
  signaux: string[];
  cochable: boolean;
  series: { code: string; libelle: string }[];
  encaisser: string | null;
  bloque: boolean;
  annulable: string | null;
}
export interface EcranReinscription {
  titre: string;
  resume: string;
  annees: { annee: string; libelle: string; choisie: boolean }[];
  annee: string | null;
  classes: ClasseChoix[];
  classe: string | null;
  toutes: string;
  nature: string;
  decisions: { phrase: string; suite: { ecran: string; bouton: string } } | null;
  cartes: { groupe: GroupeReinscription; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LigneReinscription[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  bloque: string | null;
  ouvrir_annee: { ecran: string; bouton: string } | null;
  fait: string | null;
  refus: string[];
  repartir: { ecran: string; bouton: string } | null;
}
export interface ApercuReinscription {
  titre: string;
  a_savoir: string[];
  arrivee: { date: string; debut: string; fin: string; aide: string } | null;
  bouton: string;
}

// « Années scolaires » (B31, D-090). Identifiants, codes et versions : jamais montrés.
export interface Passage {
  action: "demarrer" | "cloturer";
  titre: string;
  obstacles: { phrase: string; ecran: string; bouton: string }[];
  a_savoir: string[];
  bouton: string;
}
export interface ReglesAnnee {
  phrases_dates: string[];
  phrases_appel: string[];
  date_debut: string;
  date_fin: string;
  jours_de_repos: number[];
  delai_abandon_jours: number;
  mode_appel: string;
  delai_justification_jours: number;
  seuil_alerte_absences: number | null;
  afficher_absences_bulletin: boolean;
  transmettre_absences_transfert: boolean;
  mode_a_savoir: string | null;
}
export interface PeriodeAPoser {
  periode: string;
  libelle: string;
  date_debut: string;
  date_fin: string;
  poids: string;
  fixe: boolean;
}
export interface CycleAnnee {
  cycle: string;
  libelle: string;
  calendrier: string | null;
  version: number | null;
  resume: string;
  poids: string | null;
  alerte: string | null;
  periodes: { libelle: string; dates: string; etat: string; ton: string; poids: string | null }[];
  decoupages: { type_periode: string; libelle: string; periodes: PeriodeAPoser[] }[];
  type_periode: string;
  base_notation: string;
  afficher_rang: boolean;
  types: { type_evaluation: string; libelle: string; poids: string }[];
  a_savoir: string[];
  decoupage_fixe: boolean;
  base_fixe: boolean;
  poids_fixes: boolean;
  peut_retirer: boolean;
}
export interface AnneeDetail {
  annee: string;
  version: number;
  libelle: string;
  etat: string;
  ton: string;
  phrase: string;
  passage: Passage | null;
  regles: ReglesAnnee;
  cycles: CycleAnnee[];
  sans_cycle: string | null;
  peut_regler: boolean;
  peut_annuler: boolean;
}
export interface EcranAnnees {
  titre: string;
  resume: string;
  annees: { annee: string; libelle: string; etat: string; ton: string; dates: string; actif: boolean }[];
  ouvrir: { bouton: string; choix: { annee: string; date_debut: string; date_fin: string }[]; a_savoir: string[] } | null;
  choisie: AnneeDetail | null;
  vide: string | null;
  jours: { jour: number; libelle: string }[];
  modes: { mode: string; libelle: string; detail: string }[];
  fait: string | null;
}

// --- « Classes et programme » (B32, D-091) ---
export interface Renvoi {
  phrase: string;
  ecran: string;
  bouton: string;
}
export interface ClasseOuverte {
  classe: string;
  version: number;
  nom: string;
  detail: string;
  alerte: string | null;
  salle: string | null;
  titulaire: string | null;
  titulaire_fixe: string | null;
  places: Jauge | null;
  peut_retirer: boolean;
}
export interface NiveauAOuvrir {
  niveau: string;
  serie: string | null;
  libelle: string;
  noms: string[];
}
export interface MatiereFeuille {
  matiere: string;
  libelle: string;
  coefficient: string;
  heures: string;
  type_salle: string | null;
  vu: { ligne: string; version: number } | null;
  commun: string | null;
  enseignee: string | null;
}
export interface FeuilleVue {
  niveau: string;
  serie: string | null;
  titre: string;
  resume: string;
  niveaux: { niveau: string; libelle: string; detail: string; ton: string; actif: boolean }[];
  series: { serie: string | null; libelle: string; actif: boolean }[];
  lignes: MatiereFeuille[];
  a_savoir: string[];
  modeles: { libelle: string; lignes: { matiere: string; coefficient: string; heures: string; type_salle: string | null }[] }[];
  types_salle: { type_salle: string; libelle: string }[];
}
export interface EcranClasses {
  titre: string;
  resume: string;
  annee: string | null;
  annees: { annee: string; libelle: string }[];
  vide: Renvoi | null;
  ferme: string | null;
  onglets: { onglet: "classes" | "programme"; libelle: string; detail: string; ton: string; actif: boolean }[];
  onglet: "classes" | "programme";
  peut_modifier: boolean;
  cycles: { libelle: string; niveaux: { libelle: string; detail: string; classes: ClasseOuverte[] }[] }[];
  ouvrir: NiveauAOuvrir[];
  reprendre: { phrase: string; bouton: string } | null;
  salles: { salle: string; libelle: string }[];
  titulaires: { enseignant: string; libelle: string }[];
  renvois: Renvoi[];
  feuille: FeuilleVue | null;
  fait: string | null;
}

// --- Jours sans cours (B33, D-092) ---
export type MotifJour = "ferie" | "vacances" | "examen" | "evenement" | "empechement_politique" | "empechement_naturel" | "autre";
export interface DemandeJour {
  motif: MotifJour;
  libelle: string;
  date_debut: string;
  date_fin: string;
  demi_journee: "matin" | "apres_midi" | null;
  cycle: string | null;
}
export interface JourLigne extends DemandeJour {
  jour: string;
  version: number;
  dates: string;
  detail: string;
  a_savoir: string[];
}
export interface PropositionJour extends Omit<DemandeJour, "date_debut" | "date_fin"> {
  detail: string;
  date_debut: string | null;
  date_fin: string | null;
}
export interface EcranJours {
  titre: string;
  resume: string;
  annee: string | null;
  annees: { annee: string; libelle: string }[];
  vide: Renvoi | null;
  ferme: string | null;
  peut_modifier: boolean;
  repos: Renvoi | null;
  groupes: { titre: string; passes: boolean; jours: JourLigne[] }[];
  rien: string | null;
  a_ajouter: string | null;
  propositions: PropositionJour[];
  motifs: { motif: MotifJour; libelle: string; exemple: string }[];
  cycles: { cycle: string | null; libelle: string }[];
  date_min: string | null;
  date_max: string | null;
  date_proposee: string | null;
  fait: string | null;
  ensuite: Renvoi | null;
}

// --- L'école (B34, D-093) ---
export type TypeSalle = "ordinaire" | "informatique" | "laboratoire" | "sport" | "bibliotheque" | "autre";
export interface CycleEcole {
  cycle: string;
  libelle: string;
  offert: boolean;
  detail: string;
  a_faire: Renvoi | null;
  retenu: string | null;
}
export interface SalleEcole {
  salle: string;
  version: number;
  nom: string;
  detail: string;
  usage: string;
  a_savoir: string[];
  retenue: string | null;
  type_salle: TypeSalle;
  capacite: number | null;
  partageable: boolean;
}
export interface EcranEcole {
  titre: string;
  resume: string;
  version: number;
  identite: { nom: string; statut: string; enseignement: string; detail: string };
  lieu: string | null;
  localite: string | null;
  peut_situer: boolean;
  statuts: { valeur: string; libelle: string }[];
  enseignements: { valeur: string; libelle: string }[];
  nom_a_savoir: string;
  regions: { libelle: string; communes: { libelle: string; quartiers: { code: string; libelle: string }[] }[] }[];
  cycles: CycleEcole[];
  peut_salles: boolean;
  salles: { titre: string; type_salle: TypeSalle; salles: SalleEcole[] }[];
  rien_salles: string | null;
  types_salle: { type_salle: TypeSalle; libelle: string; partageable: boolean; noms: string[] }[];
  fait: string | null;
  ensuite: Renvoi | null;
}

// --- Personnel (B35, D-094) ---
export type Cible = { Role: string } | { Fonction: string };
export type GroupePersonnel = "tous" | "enseignants" | "autres" | "sans_compte" | "a_activer" | "partis";
export interface RoleAuChoix {
  cible: Cible;
  libelle: string;
  detail: string;
  sans_compte: boolean;
}
export interface LignePersonne {
  compte: string | null;
  enseignant: string | null;
  version_fiche: number | null;
  version_compte: number | null;
  roles: Cible[];
  nom_affiche: string;
  nom: string;
  prenom: string;
  sexe: "M" | "F" | null;
  telephone: string | null;
  matricule: string | null;
  identifiant: string | null;
  fait_quoi: string;
  cours: string | null;
  etat: { texte: string; ton: string } | null;
  parti: boolean;
  a_confier: string | null;
  peut: { corriger: boolean; roles: boolean; ouvrir_compte: boolean; code: boolean; partir: boolean; revenir: boolean };
  bloque: string | null;
}
export interface EcranPersonnel {
  titre: string;
  resume: string;
  cartes: { groupe: GroupePersonnel; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LignePersonne[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  roles: RoleAuChoix[];
  peut_comptes: boolean;
  fait: string | null;
  ensuite: Renvoi | null;
  remise: { nom_affiche: string; identifiant: string; code: string; phrase: string } | null;
}

// --- Droits particuliers (B36, D-095) ---
export interface CarteRole {
  cible: Cible;
  libelle: string;
  detail: string;
  personnes: string | null;
  etat: string;
  ton: string;
}
export interface DroitVu {
  code: string;
  libelle: string;
  accorde: boolean;
  habituel: boolean | null;
  fixe: boolean;
}
export interface FicheRole {
  cible: Cible;
  libelle: string;
  detail: string;
  fonction: boolean;
  groupes: { titre: string; droits: DroitVu[] }[];
  avant: string[];
  bloque: string | null;
  ecart: boolean;
  retirer: string | null;
}
export interface EcranDroits {
  titre: string;
  resume: string;
  roles: CarteRole[];
  fonctions: CarteRole[];
  modeles: { role: string; libelle: string }[];
  fiche: FicheRole | null;
  changements: { quand: string; qui: string; quoi: string[] }[] | null;
  fait: string | null;
  ensuite: Renvoi | null;
}

// --- Synchronisation (B37, D-096) ---
export interface EcranSynchro {
  titre: string;
  resume: string;
  relie: boolean;
  en_cours: boolean;
  etat: { ton: "bon" | "neutre" | "attention" | "alerte"; titre: string; detail: string };
  faits: { libelle: string; valeur: string }[];
  adresse: string | null;
  peut_relier: boolean;
  conflits: {
    id: string;
    titre: string;
    detail: string;
    differences: { quoi: string; ici: string; cloud: string }[];
    a_trancher: boolean;
  }[];
  fait: string | null;
}

// --- Postes et téléphones (B38, D-097) ---
export type GroupeAppareils = "tous" | "postes" | "telephones" | "a_relier" | "retires";
export interface LigneAppareil {
  code: string;
  nom: string;
  genre: "serveur" | "poste" | "telephone";
  sorte: string;
  groupes: GroupeAppareils[];
  usage: string;
  etat: { ton: "doux" | "info" | "attention"; texte: string } | null;
  code_donne: "en_attente" | "servi" | "expire" | null;
  note: string | null;
  peut_renommer: boolean;
  peut_relier: boolean;
  peut_retirer: boolean;
  retirer: string;
}
export interface SaisieEnConflit {
  saisie: string;
  vu: string;
  titre: string;
  detail: string;
  notes: { eleve: string; telephone: string; ici: string; ici_par: string | null }[];
  peut_trancher: boolean;
  pourquoi: string | null;
}
export interface EcranAppareils {
  titre: string;
  resume: string;
  peut_gerer: boolean;
  cartes: { groupe: GroupeAppareils; titre: string; nombre: number; detail: string; vide: string }[];
  lignes: LigneAppareil[];
  vide: string | null;
  conflits: SaisieEnConflit[];
  refusees: { titre: string; raison: string; detail: string }[];
  remise: {
    appareil: string;
    nom: string;
    code: string;
    adresse: string | null;
    dessin: { cote: number; trace: string } | null;
    phrase: string;
    etapes: string[];
    secours: string | null;
    limite: string;
    relie: string;
    trop_tard: string;
  } | null;
  fait: string | null;
}

// --- Frais et tarifs (B39, D-098) ---
export type ConsequenceImpaye = "alerte" | "bloquer_delivrance_bulletin" | "bloquer_reinscription" | "signaler_exclusion";
export interface DateProposee {
  libelle: string;
  date_limite: string;
  montant: number;
}
export interface PourQui {
  cycle: string | null;
  niveau: string | null;
}
export interface TarifDeclare extends PourQui {
  tarif: string;
  version: number;
  pour: string;
  montant: string;
  valeur: number;
  dates: string;
  sans_date: boolean;
  echeances: DateProposee[];
  deja: string | null;
  peut_retirer: boolean;
}
export interface FraisDeclare {
  frais: string;
  version: number;
  libelle: string;
  categorie: string;
  obligatoire: boolean;
  qui: string;
  tarifs: TarifDeclare[];
  alerte: string | null;
  a_savoir: string | null;
  libres: (PourQui & { libelle: string })[];
  retirer: string;
}
export interface ReductionDeclaree {
  reduction: string;
  version: number;
  libelle: string;
  detail: string;
  mode: "pourcentage" | "montant";
  valeur: number | null;
}
export interface RegleImpaye {
  regle: string;
  version: number;
  titre: string;
  detail: string;
  consequence: ConsequenceImpaye;
  jours: number;
  minimum: number | null;
}
/** Le modèle est renvoyé tel quel au moteur ; vide : aucune date. */
export interface ModeleDates {
  libelle: string;
  modele: object | null;
}
export interface EcranTarifs {
  titre: string;
  resume: string;
  annee: string | null;
  annees: { annee: string; libelle: string }[];
  sans_annee: Renvoi | null;
  ferme: string | null;
  onglets: { onglet: "frais" | "reductions" | "modes" | "impayes"; libelle: string; detail: string; ton: string; actif: boolean }[];
  onglet: "frais" | "reductions" | "modes" | "impayes";
  peut_chiffrer: boolean;
  frais: FraisDeclare[];
  retires: { frais: string; version: number; libelle: string }[];
  genres: { categorie: string; libelle: string; nom: string; obligatoire: boolean }[];
  modeles: ModeleDates[];
  manquants: { phrase: string; bouton: string } | null;
  reductions: ReductionDeclaree[];
  modes: { code: string; libelle: string; detail: string; accepte: boolean }[];
  sans_regle: string | null;
  regles: RegleImpaye[];
  consequences: { consequence: ConsequenceImpaye; titre: string; aide: string }[];
  fait: string | null;
}

// --- Règles de conduite (B40, D-099) ---
export type OngletConduite = "fautes" | "sanctions" | "alertes" | "note";
export type ModeNoteConduite = "aucune" | "affichee" | "comptee";
export type PorteeAlerte = "periode" | "annee";
export interface ChoixRegle<T> {
  valeur: T;
  libelle: string;
  aide: string;
}
export interface FauteDeclaree {
  faute: string;
  version: number;
  libelle: string;
  categorie: string;
  genre: string;
  gravite: string;
  gravite_dite: string;
  ton: string;
  notee: string | null;
  a_savoir: string | null;
  retirer: string;
}
export interface SanctionDeclaree {
  sanction: string;
  version: number;
  libelle: string;
  nature: string;
  detail: string;
  niveau: string;
  ton: string;
  visible: boolean;
  visibilite: string;
  duree: number | null;
  nature_figee: string | null;
  a_savoir: string | null;
  retirer: string;
}
export interface TypeRetire {
  id: string;
  version: number;
  libelle: string;
}
export interface AlerteConduite {
  alerte: string;
  version: number;
  fautes: string;
  detail: string;
  nombre: number;
  portee: PorteeAlerte;
  aujourdhui: string | null;
  a_savoir: string | null;
}
export interface EcranReglesConduite {
  titre: string;
  resume: string;
  annee: string | null;
  annees: { annee: string; libelle: string }[];
  sans_annee: Renvoi | null;
  ferme: string | null;
  onglets: { onglet: OngletConduite; libelle: string; detail: string; ton: string; actif: boolean }[];
  onglet: OngletConduite;
  peut_regler: boolean;
  principe: string | null;
  proposes: { phrase: string; bouton: string } | null;
  fautes: FauteDeclaree[];
  fautes_retirees: TypeRetire[];
  categories: ChoixRegle<string>[];
  gravites: ChoixRegle<string>[];
  sanctions: SanctionDeclaree[];
  sanctions_retirees: TypeRetire[];
  natures: { nature: string; libelle: string; aide: string; visible: boolean; duree: boolean }[];
  visibilites: ChoixRegle<boolean>[];
  sans_alerte: string | null;
  alertes: AlerteConduite[];
  cibles: { titre: string; cibles: { libelle: string; cible: object }[] }[];
  portees: ChoixRegle<PorteeAlerte>[];
  note: {
    version: number;
    mode: ModeNoteConduite;
    coefficient: string;
    exclusion: string;
    sanctions_bulletin: boolean;
    modes: ChoixRegle<ModeNoteConduite>[];
    exclusions: ChoixRegle<string>[];
    bulletin: ChoixRegle<boolean>[];
    a_savoir: string | null;
    si_aucune: string | null;
  } | null;
  fait: string | null;
}

// « Messages automatiques » (B41, D-100).
export type OngletMessages = "annonces" | "dehors" | "textes";
export interface AnnonceAuto {
  evenement: string;
  version: number | null;
  libelle: string;
  aide: string;
  actif: boolean;
  detail: string | null;
  manque: Renvoi | null;
  choisir_destinataires: boolean;
  choisir_rythme: boolean;
  destinataires: string;
  resume_a: string | null;
  canaux: CanalExterne[];
  objet: string;
  texte: string;
  texte_sms: string | null;
  champs: { code: string; libelle: string }[];
  propose: { objet: string; texte: string } | null;
}
export interface CanalRegle {
  canal: CanalExterne;
  version: number | null;
  libelle: string;
  aide: string;
  actif: boolean;
  credit: string | null;
  ton: string;
  demande_nom: boolean;
  nom: string;
  eteindre: string | null;
}
export interface TextePret {
  texte: string;
  version: number;
  nom: string;
  objet: string | null;
  contenu: string;
  retirer: string;
}
export interface ApercuAnnonce {
  objet: string;
  contenu: string;
  sms: string | null;
  cout: string | null;
}
export interface EcranMessagesAuto {
  titre: string;
  resume: string;
  annee: string | null;
  annees: { annee: string; libelle: string }[];
  sans_annee: Renvoi | null;
  ferme: string | null;
  hors_ligne: Renvoi | null;
  onglets: { onglet: OngletMessages; libelle: string; detail: string; ton: string; actif: boolean }[];
  onglet: OngletMessages;
  principe: string;
  peut_regler: boolean;
  proposes: { phrase: string; bouton: string } | null;
  groupes: { titre: string; annonces: AnnonceAuto[] }[];
  destinataires: ChoixRegle<string>[];
  rythmes: ChoixRegle<boolean>[];
  heure_proposee: string;
  canaux_offerts: { canal: CanalExterne; libelle: string }[];
  sans_canal: string | null;
  sans_texte: string | null;
  textes: TextePret[];
  textes_retires: TextePret[];
  champs_textes: { code: string; libelle: string }[];
  canaux: CanalRegle[];
  heures: { version: number | null; phrase: string; debut: string; fin: string } | null;
  fait: string | null;
}

// « Suivi des envois » (B42, D-101).
export type GroupeEnvoi = "tous" | "attente" | "non_joints";
export type PeriodeSuivi = "semaine" | "mois" | "annee";
export type OrigineEnvoi = "manuel" | "automatique";
export interface Pastille { texte: string; ton: string }
export interface CreditVu {
  canal: CanalExterne;
  libelle: string;
  reste: string;
  detail: string | null;
  alerte: string | null;
  ton: string;
}
export interface LigneEnvoi {
  message: string;
  version: number;
  titre: string;
  detail: string;
  etats: Pastille[];
  annuler: string | null;
}
export interface EcranSuiviEnvois {
  titre: string;
  resume: string;
  annees: AnneeChoix[];
  annee: string | null;
  hors_ligne: Renvoi | null;
  credits: CreditVu[];
  sans_canal: Renvoi | null;
  periodes: { valeur: PeriodeSuivi; libelle: string }[];
  periode: PeriodeSuivi;
  origines: { valeur: OrigineEnvoi; libelle: string }[];
  cartes: { groupe: GroupeEnvoi; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LigneEnvoi[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}
export interface DetailEnvoi {
  message: string;
  objet: string | null;
  contenu: string;
  canaux: string;
  destinataires: {
    destinataire: string;
    nom: string;
    detail: string;
    etat: Pastille;
    raisons: string[];
    eleve: string | null;
  }[];
  suite: { nombre: number; libelle: string } | null;
}

// « Ma boîte » (B44, D-103).
export type GroupeBoite = "tous" | "a_lire";
export interface LigneBoite {
  message: string;
  titre: string;
  de: string;
  quand: string;
  debut: string;
  contenu: string;
  a_lire: boolean;
  annee: string | null;
}
export interface EcranBoite {
  titre: string;
  resume: string;
  cartes: { groupe: GroupeBoite; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LigneBoite[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
}

// « Demandes des parents » (B43, D-102).
export type GroupeDemande = "a_traiter" | "en_retard" | "terminees";
export type TypeDemande = "justification_absence" | "modification_contact" | "recours_sanction" | "message";
export interface LigneDemande {
  demande: string;
  type_demande: TypeDemande;
  titre: string;
  nom_affiche: string;
  classe: string;
  eleve: string;
  parent: string;
  sujet: string | null;
  contenu: string | null;
  motif: string | null;
  recue: string;
  etat: Pastille;
  attente: Pastille | null;
  a_savoir: string[];
  reponse: string | null;
  prendre: boolean;
  accepter: { bouton: string; aide: string; choisir_motif: boolean; motif: string | null; reponse: string | null } | null;
  refuser: boolean;
  repondre: boolean;
  pourquoi_pas: string | null;
}
export interface EcranDemandes {
  titre: string;
  resume: string;
  annees: AnneeChoix[];
  annee: string | null;
  hors_ligne: Renvoi | null;
  cartes: { groupe: GroupeDemande; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  types: { valeur: TypeDemande; libelle: string }[];
  classes: { classe: string; libelle: string }[];
  motifs: { code: string; libelle: string }[];
  lignes: LigneDemande[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  bloque: string | null;
}

// --- Examens blancs (B45, D-105) -----------------------------------------------------------
export type StatutSessionExamen = "preparation" | "en_cours" | "publiee";
export type OngletExamen = "epreuves" | "notes" | "resultats";
export interface CarteSession {
  session: string;
  version: number;
  titre: string;
  pour: string;
  quand: string;
  periode: string;
  moyennes: string;
  etat: string;
  ton: string;
  statut: StatutSessionExamen;
  jauge: Jauge | null;
  suite: string | null;
}
export interface NiveauExamen {
  groupe: string;
  niveau: string;
  serie: string | null;
  libelle: string;
  classes: string;
  nom_propose: string;
  peut_compter: boolean;
  pourquoi: string | null;
  dates: string;
  du: string | null;
  au: string | null;
}
export interface EpreuveDite {
  epreuve: string;
  version: number;
  matiere: string;
  heures: string;
  detail: string;
  par: string;
  signal: string | null;
  fiche: {
    matiere: string;
    coefficient: string;
    note_sur: string;
    date: string;
    heure_debut: string;
    heure_fin: string;
    correcteur: string | null;
  };
}
export interface GesteExamen {
  bouton: string;
  question: string;
  detail: string | null;
  attention: string | null;
}
export interface Empechement {
  phrase: string;
  details: string[];
  ecran: string;
  bouton: string;
}
export interface LigneResultat {
  inscription: string;
  nom_affiche: string;
  classe: string;
  rang: string | null;
  moyenne: string | null;
  mention: string | null;
  ton: string;
}
export interface ResultatsDeSession {
  publies: string;
  moyenne: string;
  bareme: string;
  reussite: Jauge;
  sans_moyenne: string | null;
  par_classe: { classe: string; moyenne: string; jauge: Jauge }[];
  classes: ClasseChoix[];
  classe: string | null;
  lignes: LigneResultat[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  peut_imprimer: boolean;
}
export interface SessionOuverte {
  carte: CarteSession;
  onglets: { onglet: OngletExamen; libelle: string; detail: string; ton: string; actif: boolean }[];
  onglet: OngletExamen;
  fiche: {
    libelle: string;
    niveau: string;
    serie: string | null;
    date_debut: string;
    date_fin: string;
    compte_dans_moyennes: boolean;
    niveau_fixe: string | null;
  } | null;
  bareme: string;
  jours: { jour: string; ferme: string | null; epreuves: EpreuveDite[] }[];
  matieres: { code: string; libelle: string; coefficient: string; posee: boolean }[];
  correcteurs: { enseignant: string; libelle: string }[];
  completer: string | null;
  empechements: Empechement[];
  suivi: {
    epreuve: string;
    matiere: string;
    quand: string;
    par: string;
    jauge: Jauge;
    feuilles: { evaluation: string; classe: string; compte: string; complete: boolean; ouvrable: boolean; a_noter: boolean }[];
  }[];
  sans_feuille: string | null;
  resultats: ResultatsDeSession | null;
  lancer: GesteExamen | null;
  revenir: GesteExamen | null;
  publier: GesteExamen | null;
  rouvrir: GesteExamen | null;
  retirer: GesteExamen | null;
  corriger: Empechement | null;
}
export interface EcranExamens {
  titre: string;
  resume: string;
  annee: string | null;
  annees: AnneeChoix[];
  groupes: { titre: string; sessions: CarteSession[] }[];
  vide: string | null;
  bloque: string | null;
  ferme: string | null;
  peut_gerer: boolean;
  pour_qui: NiveauExamen[];
  creation_impossible: Empechement | null;
  ouverte: SessionOuverte | null;
  fait: string | null;
}
export interface ListeAAfficher {
  ecole: string;
  annee: string;
  titre: string;
  sous_titre: string;
  bareme: string;
  lignes: LigneResultat[];
  bilan: string;
}

// « Résultats des examens nationaux » (B46, D-106). Identifiants et codes : jamais montrés.
export type GroupeNationaux = "tous" | "sans_resultat" | "a_completer" | "admis" | "non_admis";
export interface GesteNational {
  bouton: string;
  question: string;
  detail: string;
}
export interface LigneNational {
  inscription: string;
  eleve: string;
  nom_affiche: string;
  detail: string;
  etat: string;
  ton: string;
  resultat: string | null;
  signal: string | null;
  cochable: boolean;
  releve: string;
  retirer: GesteNational | null;
  remettre: GesteNational | null;
  renvoi: Renvoi | null;
}
export interface EcranNationaux {
  titre: string;
  resume: string;
  annees: { annee: string; libelle: string; choisie: boolean }[];
  annee: string | null;
  onglets: { onglet: string; libelle: string; detail: string; ton: string; actif: boolean }[];
  examen: string | null;
  classes: ClasseChoix[];
  classe: string | null;
  toutes: string;
  nature: string;
  suite: Renvoi | null;
  ailleurs: { annee: string; phrase: string; bouton: string }[];
  cartes: { groupe: GroupeNationaux; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  lignes: LigneNational[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  bloque: string | null;
  admettre: string;
  refuser: string | null;
  peut_imprimer: boolean;
  fait: string | null;
  a_regarder: string[];
}
export interface DateDesResultats {
  proposee: string;
  min: string;
  max: string;
}
export interface SerieDemandee {
  etiquette: string;
  aide: string;
  obligatoire: boolean;
  choix: { code: string; libelle: string }[];
}
export interface ApercuNationaux {
  titre: string;
  a_savoir: string[];
  date: DateDesResultats;
  serie: SerieDemandee | null;
  bouton: string;
}
export interface EpreuveDuReleve {
  epreuve: string;
  matiere: string | null;
  note: string;
  note_sur: string;
  coefficient: string;
}
export interface FicheReleve {
  inscription: string;
  titre: string;
  sous_titre: string;
  releve: string | null;
  version: number | null;
  effet: string | null;
  date: DateDesResultats | null;
  serie: SerieDemandee | null;
  moyenne: string;
  moyenne_sur: string;
  mention: string;
  numero_candidat: string;
  centre: string;
  reference_releve: string;
  notes: EpreuveDuReleve[];
  mentions: string[];
  centres: string[];
}
export interface ListeAdmis {
  ecole: string;
  annee: string;
  titre: string;
  sous_titre: string;
  mentions: boolean;
  lignes: { inscription: string; nom_affiche: string; classe: string; mention: string | null }[];
  bilan: string;
}

/** « Préparer l'année » (D-107) : une étape, l'écran, l'année et la rubrique où la faire. */
export interface EtapeRentree {
  code: string;
  titre: string;
  etat: "faite" | "a_faire" | "attend";
  facultative: boolean;
  detail: string;
  ouvrable: boolean;
  autre_compte: boolean;
  ecran: string;
  annee: string | null;
  rubrique: string | null;
}
/** L'année à préparer : une année ouverte, ou la suivante, qui reste à ouvrir. */
export type QuelleAnnee = { celle: string } | "a_ouvrir";
export interface DepuisRentree { annee: string | null; rubrique: string | null }
export interface EcranRentree {
  titre: string;
  resume: string;
  annees: { annee: string | null; libelle: string; actif: boolean }[];
  avancement: Jauge;
  suivante: string | null;
  phrase: string | null;
  pret: boolean;
  chapitres: { code: string; titre: string; resume: string; fait: boolean; etapes: EtapeRentree[] }[];
}

// « Importer une liste » (B48, D-108). Identifiants et places : renvoyés tels quels, jamais montrés.
export interface EcranImport {
  titre: string;
  resume: string;
  bloque: string | null;
  ouvrir: { ecran: string; bouton: string } | null;
  a_savoir: string | null;
  formats: string;
  extensions: string;
  taille_max: number;
  trop_gros: string;
  colonnes: { titre: string; exemple: string; obligatoire: boolean }[];
  titres: string;
  listes: { import: string; titre: string; detail: string; etat: string; ton: string; annulable: boolean }[];
  toutes: string | null;
  fait: string | null;
}
export type GroupeImport = "tous" | "a_corriger" | "a_verifier" | "prets" | "de_cote";
export interface LigneImport {
  ligne: number;
  nom_affiche: string;
  detail: string;
  contact: string | null;
  etat: string;
  ton: string;
  signaux: string[];
  cases: { champ: string; libelle: string; genre: "texte" | "sexe" | "date"; valeur: string; faux: boolean }[];
  semblables: { eleve: string; nom_affiche: string; detail: string }[];
  question: boolean;
  laissee: boolean;
  peut_laisser: boolean;
}
export interface ReponseMeme {
  ligne: number;
  eleve: string | null;
}
export interface RepereImport {
  repere: string;
  texte: string;
  nombre: string;
  place: string | null;
  note: string | null;
  ton: string;
}
export interface EcranControle {
  titre: string;
  resume: string;
  feuilles: { nom: string; detail: string; choisie: boolean; utilisable: boolean }[];
  feuille: string | null;
  colonnes: { fichier: string; sens: string }[];
  ignorees: string | null;
  remarques: string[];
  reperes: RepereImport[];
  places: { titre: string; choix: { place: string; libelle: string }[] }[];
  cartes: { groupe: GroupeImport; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  memes: { phrase: string; bouton: string; reponses: ReponseMeme[] } | null;
  lignes: LigneImport[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  bilan: string;
  confirmation: {
    titre: string;
    a_savoir: string[];
    arrivee: { date: string; debut: string; fin: string; aide: string } | null;
    bouton: string;
  } | null;
}
export interface ImportFait {
  titre: string;
  liste: string;
  details: string[];
  refus: string[];
  reste: string | null;
  suites: { ecran: string; bouton: string }[];
  feuille_suivante: string | null;
}
export interface ApercuAnnulationImport {
  titre: string;
  a_savoir: string[];
  bouton: string | null;
}

// Ce que la personne a répondu sur une feuille du fichier : une ligne 7 n'est pas la même partout.
export interface ReponsesFeuille {
  places: Map<string, string>;
  corrections: Map<string, { ligne: number; champ: string; valeur: string }>;
  laissees: Set<number>;
  memes: Map<number, string | null>;
}
// La liste en cours, gardée quand on va voir un autre écran (créer une classe) ; elle s'oublie à
// la déconnexion.
export interface ListeEnCours {
  fichier: {
    nom: string;
    contenu: number[];
    feuille: string | null;
    reponses: Map<string, ReponsesFeuille>;
    travail: boolean;
  } | null;
}

// --- Fiches en double (B51, D-112) --------------------------------------------------------
export type GroupeDoublon = "a_trancher" | "reunies" | "differents";
export interface LigneDoublon {
  eleves: [string, string];
  nom_affiche: string;
  fiches: [string, string];
  raison: string;
  etat: string;
  ton: string;
  /** Réunies : la fiche qui reste, à ouvrir. */
  fiche: string | null;
}
export interface EcranDoublons {
  titre: string;
  resume: string;
  cartes: { groupe: GroupeDoublon; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: ClasseFiltre[];
  lignes: LigneDoublon[];
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  a_faire: string[];
}
export interface FicheComparee {
  nom_affiche: string;
  matricule: string | null;
  creee: string;
  parcours: string[];
  contacts: { qui: string; telephone: string | null }[];
}
export interface ChampCompare {
  code: string;
  libelle: string;
  valeurs: [string | null, string | null];
  brutes: [string | null, string | null];
  etat: "pareil" | "a_choisir" | "complete";
}
export interface FenetreDoublon {
  eleves: [string, string];
  titre: string;
  phrase: string;
  fiches: [FicheComparee, FicheComparee];
  champs: ChampCompare[];
  deja_ecarte: string | null;
  suite: { texte: string; ton: "garde" | "perdu" | "attention" }[];
  refus: string | null;
  a_trancher: boolean;
  definitif: string;
}

// --- Comptes des parents (B52, D-113) ------------------------------------------------------
export type CoteCompte = "parents" | "eleves";
export type GroupeCompte = "tous" | "avec_compte" | "sans_compte" | "en_attente" | "a_recommencer";
/** Renvoyée telle quelle au moteur ; jamais affichée. */
export type FicheCompte = { cible: "tuteur" | "eleve"; id: string };
export interface EnfantDuCompte {
  inscription: string;
  tuteur: string;
  nom_affiche: string;
  detail: string;
  visible: boolean;
}
export interface LigneCompte {
  fiche: FicheCompte;
  nom_affiche: string;
  detail: string;
  enfants_texte: string | null;
  enfants: EnfantDuCompte[];
  etat: Pastille;
  savoir: string[];
  attention: string | null;
  relier: boolean;
  personnel: { compte: string; nom: string; pourquoi: string }[];
  nouveau_code: boolean;
  detacher: { bouton: string; question: string } | null;
  classer: boolean;
}
export interface PapierCompte {
  ecole: string;
  titre: string;
  pour: string | null;
  portail: { adresse: string; dessin: { cote: number; trace: string } | null } | null;
  etapes: string[];
  garde: string;
  remis: string;
}
export interface RemiseCompte {
  nom_affiche: string;
  identifiant: string;
  code: string;
  phrase: string;
  papier: PapierCompte;
}
export interface EcranComptes {
  titre: string;
  resume: string;
  hors_ligne: Renvoi | null;
  onglets: { onglet: CoteCompte; libelle: string; detail: string; ton: string; actif: boolean }[];
  cartes: { groupe: GroupeCompte; titre: string; nombre: string; detail: string; ton: string; actif: boolean }[];
  classes: { classe: string; libelle: string }[];
  lignes: LigneCompte[];
  peut_ouvrir: boolean;
  ouverte: LigneCompte | null;
  compte: string;
  page: number;
  pages: number;
  vide: string | null;
  filtre: boolean;
  fait: string | null;
  remise: RemiseCompte | null;
  bloque: string | null;
}

// --- La première installation (D-117) ---------------------------------------------------------
export interface Installation {
  etat: "a_creer" | "directeur_attendu" | "installe";
  ecole: string | null;
  statuts: { valeur: string; libelle: string }[];
  enseignements: { valeur: string; libelle: string }[];
  cycles: { cycle: string; libelle: string; detail: string }[];
  directeur: { nom_affiche: string; identifiant: string; phrase: string } | null;
}
export interface NouvelleEcole {
  nom_ecole: string;
  statut_juridique: string;
  type_enseignement: string;
  cycles: string[];
  directeur_nom: string;
  directeur_prenom: string;
  directeur_identifiant: string;
  directeur_mot_de_passe: string | null;
}
export interface RemiseDirecteur {
  nom_affiche: string;
  identifiant: string;
  code: string;
  phrase: string;
}
export interface EcoleCreee {
  phrase: string;
  remise: RemiseDirecteur | null;
}
