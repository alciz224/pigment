<script lang="ts">
  // Le cadre : le menu à gauche (donné par le moteur, D-056), une barre fine en haut (où je
  // suis, clair ou sombre, mon profil ; D-104), l'écran dessous.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { DepuisRentree, EcranVisible, EspaceVisible, EtapeRentree, ListeEnCours, Moi, QuelleAnnee } from "../lib/types";
  import Aujourdhui from "./Aujourdhui.svelte";
  import AVenir from "./AVenir.svelte";
  import AppelFaire from "./AppelFaire.svelte";
  import NotesSaisir from "./NotesSaisir.svelte";
  import ExamensBlancs from "./ExamensBlancs.svelte";
  import ExamensNationaux from "./ExamensNationaux.svelte";
  import FinAnnee from "./FinAnnee.svelte";
  import Reinscrire from "./Reinscrire.svelte";
  import Annees from "./Annees.svelte";
  import Classes from "./Classes.svelte";
  import Tarifs from "./Tarifs.svelte";
  import MessagesAutomatiques from "./MessagesAutomatiques.svelte";
  import SuiviEnvois from "./SuiviEnvois.svelte";
  import ComptesParents from "./ComptesParents.svelte";
  import DemandesParents from "./DemandesParents.svelte";
  import MaBoite from "./MaBoite.svelte";
  import ReglesConduite from "./ReglesConduite.svelte";
  import Jours from "./Jours.svelte";
  import Ecole from "./Ecole.svelte";
  import Personnel from "./Personnel.svelte";
  import Droits from "./Droits.svelte";
  import Synchro from "./Synchro.svelte";
  import Appareils from "./Appareils.svelte";
  import Bulletins from "./Bulletins.svelte";
  import Moyennes from "./Moyennes.svelte";
  import Cloture from "./Cloture.svelte";
  import Encaisser from "./Encaisser.svelte";
  import Eleve from "./Eleve.svelte";
  import Importer from "./Importer.svelte";
  import Inscrire from "./Inscrire.svelte";
  import Rentree from "./Rentree.svelte";
  import Repartir from "./Repartir.svelte";
  import MaCaisse from "./MaCaisse.svelte";
  import Arretes from "./Arretes.svelte";
  import Impayes from "./Impayes.svelte";
  import AbsencesSuivi from "./AbsencesSuivi.svelte";
  import Incidents from "./Incidents.svelte";
  import Sanctions from "./Sanctions.svelte";
  import Conseils from "./Conseils.svelte";
  import Conduite from "./Conduite.svelte";
  import Edt from "./Edt.svelte";
  import Construire from "./Construire.svelte";
  import AbsencesEnseignants from "./AbsencesEnseignants.svelte";
  import Departs from "./Departs.svelte";
  import Arrivees from "./Arrivees.svelte";
  import Doublons from "./Doublons.svelte";
  import Dispenses from "./Dispenses.svelte";
  import Changements from "./Changements.svelte";
  import Indisponibilites from "./Indisponibilites.svelte";
  import EcrireParents from "./EcrireParents.svelte";
  import FraisEleve from "./FraisEleve.svelte";
  import Refus from "../composants/Refus.svelte";
  import { iconeEspace } from "../lib/icones";
  import { changer, sombre as estSombre, suivre } from "../lib/theme";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import LogOut from "@lucide/svelte/icons/log-out";
  import Moon from "@lucide/svelte/icons/moon";
  import Sun from "@lucide/svelte/icons/sun";
  import UserRound from "@lucide/svelte/icons/user-round";

  let { sessionFinie, deconnecte }: { sessionFinie: () => void; deconnecte: () => void } =
    $props();

  let moi: Moi | null = $state(null);
  let espaces: EspaceVisible[] = $state([]);
  let courant = $state("aujourdhui");
  let refus = $state("");

  const menu = $derived(espaces.map((e) => ({ ...e, Icone: iconeEspace(e.code) })));
  const ecran = $derived(
    espaces.flatMap((e) => e.ecrans).find((e) => e.code === courant) ?? null,
  );

  async function lire<T>(chemin: string, corps: object = {}): Promise<T | null> {
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (e) {
      if (finie(e)) sessionFinie();
      else refus = phrase(e);
      return null;
    }
  }

  onMount(async () => {
    [moi, espaces] = await Promise.all([
      lire<Moi>("/bureau/moi"),
      lire<EspaceVisible[]>("/bureau/ecrans").then((e) => e ?? []),
    ]);
  });

  // La liste qu'on importe : aller créer une classe ne perd pas les corrections (D-108).
  const listeEnCours: ListeEnCours = { fichier: null };
  // L'élève passé d'un écran à l'autre (de la fiche à la caisse) ; jamais affiché.
  let pour = $state<string | undefined>(undefined);
  // L'élève dont ouvrir la fiche (depuis les impayés) ; jamais affiché.
  let eleve = $state<string | undefined>(undefined);
  // Le jour à montrer (des indisponibilités aux changements du jour).
  let jour = $state<string | undefined>(undefined);
  // Le cours où saisir ce qui manque (des moyennes aux notes) ; jamais affiché.
  let cours = $state<string | undefined>(undefined);
  function ouvrir(code: string, inscription?: string, choisi?: string, date?: string, aNoter?: string) {
    cours = aNoter;
    pour = inscription;
    jour = date;
    eleve = choisi;
    etape = null;
    preparee = null;
    courant = code;
  }
  // L'étape ouverte depuis « Préparer l'année » (D-107) : son année et sa rubrique ; et l'année
  // qu'on préparait, à retrouver au retour. Jamais affichées.
  let etape = $state<DepuisRentree | null>(null);
  let preparee = $state<QuelleAnnee | null>(null);
  function suivreEtape(e: EtapeRentree, annee: QuelleAnnee | null) {
    ouvrir(e.ecran, undefined, e.ecran === "edt.construire" ? (e.rubrique ?? undefined) : undefined);
    etape = { annee: e.annee, rubrique: e.rubrique };
    preparee = annee;
  }
  function revenir() {
    const annee = preparee;
    ouvrir("aujourdhui.rentree");
    preparee = annee;
  }
  const visibles = $derived(espaces.flatMap((e) => e.ecrans.map((x) => x.code)));

  async function sortir() {
    await moteur.deconnecter();
    deconnecte();
  }

  // L'espace ouvert dans le menu : celui de l'écran courant.
  function espaceDe(e: EcranVisible): string | undefined {
    return espaces.find((x) => x.ecrans.some((y) => y.code === e.code))?.code;
  }
  const ouvert = $derived(ecran ? espaceDe(ecran) : "aujourdhui");
  // Un seul élément du menu est allumé : l'écran, ou son espace quand il en porte le nom.
  const espace = $derived(menu.find((e) => e.code === ouvert));
  const dansEspace = $derived(!!espace && !!ecran && ecran.titre !== espace.titre);

  let sombre = $state(estSombre());
  let profil = $state(false);
  onMount(() => suivre((s) => (sombre = s)));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (profil = false)} />

<div class="cadre">
  <nav class="menu" aria-label="Menu">
    <div class="ecole">
      <span class="logo">P</span>
      <span class="nom-ecole">{moi?.ecole ?? ""}</span>
    </div>
    <ul>
      {#each menu as e (e.code)}
        <li>
          <button
            class={["espace", ouvert === e.code && (dansEspace ? "ouvert" : "actif")]}
            onclick={() => ouvrir(e.ecrans[0].code)}><e.Icone size={20} /><span>{e.titre}</span></button
          >
          {#if ouvert === e.code && e.ecrans.length > 1}
            <ul class="ecrans">
              <!-- L'écran qui porte le nom de l'espace s'ouvre par l'espace lui-même. -->
              {#each e.ecrans.filter((x) => x.titre !== e.titre) as x (x.code)}
                <li>
                  <button class={[courant === x.code && "actif"]} onclick={() => ouvrir(x.code)}
                    >{x.titre}</button
                  >
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  </nav>

  <div>
  <header class="haut-page">
    <div class="ou-suis-je">
      {#if espace}<span>{espace.titre}</span>{/if}
      {#if dansEspace && ecran}<ChevronRight size={15} /><span>{ecran.titre}</span>{/if}
    </div>
    <button
      class="bouton-theme"
      aria-label={sombre ? "Passer au clair" : "Passer au sombre"}
      title={sombre ? "Passer au clair" : "Passer au sombre"}
      onclick={() => (sombre = changer())}>{#if sombre}<Moon size={19} />{:else}<Sun size={19} />{/if}</button
    >
    <div class="profil">
      <button class="profil-bouton" aria-label="Mon profil" aria-expanded={profil} onclick={() => (profil = !profil)}>
        <span class="avatar">{#if moi}{moi.prenom.charAt(0)}{moi.nom.charAt(0)}{:else}<UserRound size={17} />{/if}</span>
        {#if moi}<span>{moi.prenom} {moi.nom}</span>{/if}
        <ChevronDown size={16} />
      </button>
      {#if profil}
        <button class="profil-voile" aria-label="Fermer" tabindex="-1" onclick={() => (profil = false)}></button>
        <div class="profil-menu">
          {#if moi}<div class="profil-qui"><strong>{moi.prenom} {moi.nom}</strong><span>{moi.identifiant}</span></div>{/if}
          <button onclick={sortir}><LogOut size={17} /><span>Se déconnecter</span></button>
        </div>
      {/if}
    </div>
  </header>

  <main class="contenu">
    {#if etape}<button type="button" class="lien rentree-retour" onclick={revenir}><ArrowLeft size={16} /> Préparer l'année</button>{/if}
    {#if refus}<Refus message={refus} />{/if}
    {#if courant === "aujourdhui"}
      <Aujourdhui {lire} {ouvrir} />
    {:else if courant === "aujourdhui.rentree"}
      <Rentree {lire} annee={preparee} suivre={suivreEtape} />
    {:else if courant === "appel.faire"}
      <AppelFaire {lire} {sessionFinie} />
    {:else if courant === "notes.saisir"}
      <NotesSaisir {lire} {sessionFinie} depart={cours} />
    {:else if courant === "notes.examens_blancs"}
      <ExamensBlancs {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "notes.examens_nationaux"}
      <ExamensNationaux {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "notes.moyennes"}
      <Moyennes {lire} {ouvrir} {visibles} />
    {:else if courant === "notes.bulletins"}
      <Bulletins {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "notes.fin_d_annee"}
      <FinAnnee {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "notes.cloturer"}
      <Cloture {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "argent.encaisser"}
      {#key pour}<Encaisser {lire} {sessionFinie} {pour} />{/key}
    {:else if courant === "eleves.trouver" || courant === "eleves.fiche"}
      {#key eleve}<Eleve {lire} {ouvrir} {visibles} {eleve} {sessionFinie} />{/key}
    {:else if courant === "argent.frais_eleve"}
      {#key pour}<FraisEleve {lire} {sessionFinie} {ouvrir} {visibles} {pour} />{/key}
    {:else if courant === "messages.boite"}
      <MaBoite {lire} {sessionFinie} />
    {:else if courant === "messages.ecrire"}
      <EcrireParents {lire} {sessionFinie} />
    {:else if courant === "messages.suivi"}
      <SuiviEnvois {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "eleves.portail"}
      {#key pour}<ComptesParents {lire} {sessionFinie} {ouvrir} {visibles} {pour} />{/key}
    {:else if courant === "messages.demandes"}
      {#key pour}<DemandesParents {lire} {sessionFinie} {ouvrir} {visibles} {pour} />{/key}
    {:else if courant === "conduite.sanctions"}
      {#key pour}<Sanctions {lire} {sessionFinie} {ouvrir} {visibles} {pour} />{/key}
    {:else if courant === "edt.changements"}
      {#key jour}<Changements {lire} {sessionFinie} {jour} />{/key}
    {:else if courant === "appel.dispenses"}
      <Dispenses {lire} {sessionFinie} />
    {:else if courant === "appel.enseignants"}
      <AbsencesEnseignants {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "edt.disponibilites"}
      <Indisponibilites {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "edt.construire"}
      <Construire {lire} {sessionFinie} voulue={eleve} />
    {:else if courant === "edt.voir"}
      <Edt {lire} {sessionFinie} />
    {:else if courant === "conduite.notes"}
      <Conduite {lire} {sessionFinie} />
    {:else if courant === "conduite.conseils"}
      <Conseils {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "conduite.incidents"}
      <Incidents {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "appel.suivi"}
      <AbsencesSuivi {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "argent.impayes"}
      <Impayes {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if courant === "argent.arretes"}
      <Arretes {lire} {sessionFinie} />
    {:else if courant === "argent.caisse"}
      <MaCaisse {lire} {sessionFinie} />
    {:else if courant === "eleves.classes"}
      <Repartir {lire} {sessionFinie} />
    {:else if courant === "reglages.annee"}
      <Annees {lire} {ouvrir} {visibles} {sessionFinie} voulue={etape} />
    {:else if courant === "reglages.jours"}
      <Jours {lire} {ouvrir} {visibles} {sessionFinie} voulue={etape} />
    {:else if courant === "reglages.personnel"}
      <Personnel {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "reglages.droits"}
      <Droits {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "reglages.appareils"}
      <Appareils {lire} {sessionFinie} />
    {:else if courant === "reglages.synchro"}
      <Synchro {lire} {sessionFinie} />
    {:else if courant === "reglages.ecole"}
      <Ecole {lire} {ouvrir} {visibles} {sessionFinie} nomChange={async () => (moi = (await lire<Moi>("/bureau/moi")) ?? moi)} />
    {:else if courant === "reglages.frais"}
      <Tarifs {lire} {ouvrir} {visibles} {sessionFinie} voulue={etape} />
    {:else if courant === "reglages.discipline"}
      <ReglesConduite {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "reglages.messages"}
      <MessagesAutomatiques {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "reglages.classes"}
      <Classes {lire} {ouvrir} {visibles} {sessionFinie} voulue={etape} />
    {:else if courant === "eleves.depart"}
      <Departs {lire} {ouvrir} {visibles} {sessionFinie} {pour} />
    {:else if courant === "eleves.arrivee"}
      <Arrivees {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "eleves.doublons"}
      <Doublons {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "eleves.reinscrire"}
      <Reinscrire {lire} {ouvrir} {visibles} {sessionFinie} />
    {:else if courant === "eleves.importer"}
      <Importer {lire} {ouvrir} {visibles} {sessionFinie} enCours={listeEnCours} />
    {:else if courant === "eleves.inscrire"}
      <Inscrire {lire} {sessionFinie} {ouvrir} {visibles} />
    {:else if ecran}
      <AVenir {ecran} retour={() => ouvrir("aujourdhui")} />
    {/if}
  </main>
  </div>
</div>
