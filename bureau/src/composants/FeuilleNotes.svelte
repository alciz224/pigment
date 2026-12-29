<script lang="ts">
  // La feuille de notes (ECRANS.md § 5.2), la même pour une évaluation et pour une épreuve
  // d'examen blanc : on tape la note, Entrée passe à l'élève suivant ; a = absent, j = absent
  // justifié, d = dispensé. Le moteur juge chaque note (refus ligne à ligne).
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { BilanSaisie, FeuilleDeNotes, LigneDeNotes, StatutNote } from "../lib/types";
  import Avatar from "./Avatar.svelte";
  import Fait from "./Fait.svelte";
  import Refus from "./Refus.svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Lock from "@lucide/svelte/icons/lock";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import Save from "@lucide/svelte/icons/save";
  import Tag from "@lucide/svelte/icons/tag";

  let {
    evaluation,
    retour,
    fermer,
    lire,
    sessionFinie,
  }: {
    evaluation: string;
    /** « Les évaluations », « L'examen ». */
    retour: string;
    fermer: () => void;
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  const ETIQUETTES: Record<string, string> = {
    absent: "Absent",
    absent_justifie: "Abs. justifiée",
    dispense: "Dispensé",
  };

  type Saisie = { statut: StatutNote; texte: string; change: boolean };

  let feuille = $state<FeuilleDeNotes | null>(null);
  let saisie = $state<Record<string, Saisie>>({});
  let refusLignes = $state<Record<string, string>>({});
  let refus = $state("");
  let fait = $state("");
  let envoi = $state(false);
  const changees = $derived(Object.values(saisie).filter((s) => s.change).length);

  onMount(() => charger());

  function depuis(l: LigneDeNotes): Saisie {
    return {
      statut: l.statut,
      texte: l.statut === "notee" ? (l.valeur ?? "") : (ETIQUETTES[l.statut] ?? ""),
      change: false,
    };
  }

  async function charger(garder: Record<string, Saisie> = {}) {
    const f = await lire<FeuilleDeNotes>("/bureau/feuille_de_notes", { evaluation });
    if (!f) return;
    feuille = f;
    saisie = Object.fromEntries(f.lignes.map((l) => [l.inscription, garder[l.inscription] ?? depuis(l)]));
    await tick();
    // Une note refusée d'abord : au milieu d'une longue classe, on ne la verrait pas (règle 133).
    const ou = document.querySelector<HTMLInputElement>(".eleve.refusee .note input") ?? document.querySelector<HTMLInputElement>(".note input:not([readonly])");
    ou?.focus();
  }

  // Les touches de la feuille : chiffres (la note), a / j / d, Entrée pour descendre.
  function touche(e: KeyboardEvent, l: LigneDeNotes, i: number) {
    const s = saisie[l.inscription];
    const special = (statut: StatutNote) => {
      e.preventDefault();
      saisie[l.inscription] = { statut, texte: ETIQUETTES[statut], change: true };
    };
    if (e.key === "Enter") {
      e.preventDefault();
      document.querySelectorAll<HTMLInputElement>(".note input")[i + 1]?.focus();
    } else if (e.key === "a") special("absent");
    else if (e.key === "j" && l.peut_justifier) special("absent_justifie");
    else if (e.key === "d" && l.peut_dispenser) special("dispense");
    else if (s.statut !== "notee" && s.statut !== "non_saisie") {
      // Une absence affichée : un chiffre la remplace, l'effacement la retire.
      if (/^[0-9]$/.test(e.key)) {
        e.preventDefault();
        saisie[l.inscription] = { statut: "notee", texte: e.key, change: true };
      } else if (e.key === "Backspace" || e.key === "Delete") {
        e.preventDefault();
        saisie[l.inscription] = { statut: "non_saisie", texte: "", change: true };
      } else if (e.key.length === 1) e.preventDefault();
    } else if (e.key.length === 1 && !/[0-9.,]/.test(e.key)) e.preventDefault();
  }

  function tape(l: LigneDeNotes, texte: string) {
    saisie[l.inscription] = { statut: texte.trim() ? "notee" : "non_saisie", texte, change: true };
  }

  function choisir(l: LigneDeNotes, statut: StatutNote) {
    saisie[l.inscription] = { statut, texte: ETIQUETTES[statut] ?? "", change: true };
  }

  async function enregistrer() {
    if (!feuille) return;
    envoi = true;
    refus = "";
    fait = "";
    const lignes = feuille.lignes
      .filter((l) => saisie[l.inscription].change)
      .map((l) => {
        const s = saisie[l.inscription];
        return {
          inscription: l.inscription,
          statut: s.statut,
          valeur: s.statut === "notee" ? s.texte.trim() : null,
          version: l.version,
        };
      });
    try {
      const b = await moteur.appeler<BilanSaisie>("/bureau/evaluation/saisir_notes", {
        evaluation: feuille.evaluation,
        lignes,
      });
      refusLignes = Object.fromEntries(b.refus.map((r) => [r.inscription, r.message]));
      // Les lignes refusées gardent ce qui a été tapé ; les autres se relisent.
      const garder = Object.fromEntries(
        b.refus.map((r) => [r.inscription, saisie[r.inscription]] as const),
      );
      const n = b.enregistrees.length;
      await charger(garder);
      fait =
        n === 0
          ? ""
          : `${n} note${n > 1 ? "s" : ""} enregistrée${n > 1 ? "s" : ""}.`;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#if feuille}
  <header class="bandeau">
    <div>
      <h1>{feuille.titre}</h1>
      <p class="puces">
        <span class="puce"><Tag size={15} />{feuille.type_evaluation}</span>
        <span class="puce"><CalendarRange size={15} />{feuille.periode}</span>
        <span class="puce"><CalendarDays size={15} />{feuille.date}</span>
        <span class="puce">sur {feuille.note_sur}</span>
        {#if feuille.libelle}<span class="puce libre">{feuille.libelle}</span>{/if}
        {#if !feuille.compte_dans_moyenne}<span class="puce libre">ne compte pas dans la moyenne</span>{/if}
      </p>
    </div>
    <button class="retour" onclick={fermer}><ArrowLeft size={17} /><span>{retour}</span></button>
  </header>
  {#if fait}<Fait texte={fait} de={fait} />{/if}
  {#if refus}<Refus message={refus} />{/if}
  {#if feuille.fermee}
    <p class="info"><Lock size={18} /><span>{feuille.fermee}</span></p>
  {/if}
  <section class="feuille">
    <div class="feuille-tete">
      <NotebookPen size={18} />
      <span>{feuille.compte}</span>
      {#if feuille.ouverte}
        <span class="etiquette-douce">Entrée : élève suivant · a : absent · j : justifié · d : dispensé</span>
      {/if}
    </div>
    <ul class="eleves">
      {#each feuille.lignes as l, i (l.inscription)}
        <li
          class={["eleve", refusLignes[l.inscription] && "refusee", saisie[l.inscription]?.change && "changee"]}
          data-eleve={l.nom_affiche}
        >
          <Avatar nom={l.nom_affiche} />
          <span class="nom-eleve">
            {l.nom_affiche}
            {#if refusLignes[l.inscription]}<small class="refus-ligne">{refusLignes[l.inscription]}</small>{/if}
          </span>
          <span class="saisie-note">
            {#if feuille.ouverte}
              <span class="raccourcis">
                <button class={[saisie[l.inscription]?.statut === "absent" && "choisi"]} onclick={() => choisir(l, "absent")}>Abs</button>
                {#if l.peut_justifier}<button class={[saisie[l.inscription]?.statut === "absent_justifie" && "choisi"]} onclick={() => choisir(l, "absent_justifie")}>Just.</button>{/if}
                {#if l.peut_dispenser}<button class={[saisie[l.inscription]?.statut === "dispense" && "choisi"]} onclick={() => choisir(l, "dispense")}>Disp.</button>{/if}
              </span>
            {/if}
            <label class={["note", saisie[l.inscription]?.statut !== "notee" && saisie[l.inscription]?.statut !== "non_saisie" && "speciale"]}>
              <span class="cache">Note de {l.nom_affiche}</span>
              <input
                inputmode="decimal"
                autocomplete="off"
                readonly={!feuille.ouverte}
                value={saisie[l.inscription]?.texte ?? ""}
                oninput={(e) => tape(l, e.currentTarget.value)}
                onkeydown={(e) => touche(e, l, i)}
              />
              <span class="sur">/ {feuille.note_sur}</span>
            </label>
          </span>
        </li>
      {/each}
    </ul>
    {#if feuille.ouverte}
      <div class="barre-envoi">
        <span class="doux">
          {changees === 0 ? "Rien de changé." : `${changees} ligne${changees > 1 ? "s" : ""} à enregistrer.`}
        </span>
        <button class="principal" disabled={envoi || changees === 0} onclick={enregistrer}>
          <Save size={19} /><span>{envoi ? "Un instant…" : `Enregistrer (${changees})`}</span>
        </button>
      </div>
    {/if}
  </section>
{/if}
